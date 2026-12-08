package com.chordairust.app;

import android.app.ActivityOptions;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;
import android.util.Log;

import java.io.File;
import java.io.FileInputStream;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * Starts an Android PackageInstaller session for a downloaded APK.
 *
 * The session API avoids a file:// URI (blocked since Android 7) and needs no
 * ContentProvider: this class reads the app-private file itself and streams it
 * into the install session. Android still shows its own confirmation screen.
 *
 * Writing the APK into a session is the slow part of opening the installer, so
 * the copy is staged as soon as a download finishes. Tapping Install then only
 * commits the ready session and the confirmation opens straight away.
 */
public final class UpdateInstaller {
    private static final String RESULT_ACTION = "com.chordairust.app.INSTALL_RESULT";

    private static final Object LOCK = new Object();
    /** Session already written and waiting for the user to tap Install. */
    private static int stagedSession = -1;
    private static String stagedPath;
    /** True while a staging thread is copying into a new session. */
    private static boolean staging;

    private UpdateInstaller() {
    }

    /**
     * Copies an APK into a session ahead of time. Safe to call repeatedly; an
     * existing staged session for the same file is kept.
     */
    public static void prepare(Context context, String apkPath) {
        if (apkPath == null || apkPath.isEmpty()) {
            return;
        }
        File apk = new File(apkPath);
        if (!apk.isFile() || apk.length() == 0) {
            return;
        }
        synchronized (LOCK) {
            if (staging || apkPath.equals(stagedPath)) {
                return;
            }
            abandon(context, stagedSession);
            stagedSession = -1;
            stagedPath = null;
            staging = true;
        }
        new Thread(() -> stage(context, apk), "chording-update-stage").start();
    }

    /**
     * Returns null when the installer was opened, "permission" when the user
     * must allow installs first, or a short message for the UI.
     */
    public static String install(Context context, String apkPath) {
        if (apkPath == null || apkPath.isEmpty()) {
            return "The update file is missing.";
        }
        File apk = new File(apkPath);
        if (!apk.isFile() || apk.length() == 0) {
            return "The update file is missing.";
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
                && !context.getPackageManager().canRequestPackageInstalls()) {
            try {
                Intent settings = new Intent(
                        Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                        Uri.parse("package:" + context.getPackageName()));
                settings.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                context.startActivity(settings);
                return "permission";
            } catch (Exception error) {
                return "Allow installs from Chording in Android settings.";
            }
        }

        // Never jank the UI: the commit (and, for an unprepared download, the
        // copy) runs on its own thread. Android shows its confirmation as
        // usual once the session is committed.
        new Thread(() -> {
            int sessionId = takeStaged(apkPath);
            if (sessionId == -1) {
                try {
                    sessionId = copyIntoSession(context, apk);
                } catch (Exception error) {
                    Log.e("ChordingUpdate", "could not prepare the update", error);
                }
            }
            if (sessionId != -1 && commit(context, sessionId)) {
                return;
            }
            // A staged session can go stale, for example when Android reclaims
            // it while the app is in the background. Copy once more and commit
            // that session instead of leaving the tap with nothing to show.
            try {
                commit(context, copyIntoSession(context, apk));
            } catch (Exception error) {
                Log.e("ChordingUpdate", "could not install the update", error);
            }
        }, "chording-update").start();
        return null;
    }

    private static void stage(Context context, File apk) {
        int sessionId = -1;
        try {
            sessionId = copyIntoSession(context, apk);
        } catch (Exception error) {
            Log.e("ChordingUpdate", "could not stage the update", error);
        }
        synchronized (LOCK) {
            staging = false;
            if (sessionId != -1) {
                abandon(context, stagedSession);
                stagedSession = sessionId;
                stagedPath = apk.getPath();
            }
            LOCK.notifyAll();
        }
    }

    /** The staged session for this file, waiting for an in-flight copy. */
    private static int takeStaged(String apkPath) {
        synchronized (LOCK) {
            long deadline = System.currentTimeMillis() + 8000;
            while (staging && System.currentTimeMillis() < deadline) {
                long remaining = deadline - System.currentTimeMillis();
                try {
                    LOCK.wait(Math.max(remaining, 1));
                } catch (InterruptedException error) {
                    Thread.currentThread().interrupt();
                    break;
                }
            }
            if (apkPath.equals(stagedPath) && stagedSession != -1) {
                int sessionId = stagedSession;
                stagedSession = -1;
                stagedPath = null;
                return sessionId;
            }
            return -1;
        }
    }

    private static int copyIntoSession(Context context, File apk) throws Exception {
        PackageInstaller installer = context.getPackageManager().getPackageInstaller();
        PackageInstaller.SessionParams params =
                new PackageInstaller.SessionParams(
                        PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        params.setAppPackageName(context.getPackageName());
        // Tells PackageInstaller how much comes next, so it can reserve space
        // up front instead of growing the session as the copy runs.
        params.setSize(apk.length());

        int sessionId = installer.createSession(params);
        try {
            PackageInstaller.Session session = installer.openSession(sessionId);
            try {
                try (InputStream input = new FileInputStream(apk);
                     OutputStream output = session.openWrite("base.apk", 0, apk.length())) {
                    byte[] buffer = new byte[256 * 1024];
                    int read;
                    while ((read = input.read(buffer)) != -1) {
                        output.write(buffer, 0, read);
                    }
                    session.fsync(output);
                }
            } finally {
                session.close();
            }
            return sessionId;
        } catch (Exception error) {
            abandon(context, sessionId);
            throw error;
        }
    }

    /** Returns true when Android accepted the commit (its UI opens next). */
    private static boolean commit(Context context, int sessionId) {
        try {
            PackageInstaller installer = context.getPackageManager().getPackageInstaller();
            PackageInstaller.Session session = installer.openSession(sessionId);
            Intent result = new Intent(context, ImportActivity.class);
            result.setAction(RESULT_ACTION);
            result.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            // Android 12+ rejects an immutable receiver for commit(); the
            // intent is explicit, so mutable is safe here.
            int flags = PendingIntent.FLAG_UPDATE_CURRENT;
            flags |= Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0;
            PendingIntent pending;
            if (Build.VERSION.SDK_INT >= 34) {
                // Android 14+ requires an explicit opt-in before a PendingIntent
                // can start an activity, and the system sends this one with its
                // own background-launch privilege withheld. Without opting in
                // as the creator here, the status never reaches this app: the
                // session commits and no installer window ever appears.
                ActivityOptions options = ActivityOptions.makeBasic();
                options.setPendingIntentCreatorBackgroundActivityStartMode(
                        ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED);
                pending = PendingIntent.getActivity(
                        context, sessionId, result, flags, options.toBundle());
            } else {
                pending = PendingIntent.getActivity(context, sessionId, result, flags);
            }
            session.commit(pending.getIntentSender());
            session.close();
            Log.i("ChordingUpdate", "committed install session " + sessionId);
            return true;
        } catch (Exception error) {
            Log.e("ChordingUpdate", "could not install the update", error);
            abandon(context, sessionId);
            return false;
        }
    }

    private static void abandon(Context context, int sessionId) {
        if (sessionId == -1) {
            return;
        }
        try {
            context.getPackageManager().getPackageInstaller().abandonSession(sessionId);
        } catch (Exception ignored) {
        }
    }
}
