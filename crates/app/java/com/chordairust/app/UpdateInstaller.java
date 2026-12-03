package com.chordairust.app;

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
 */
public final class UpdateInstaller {
    private static final String RESULT_ACTION = "com.chordairust.app.INSTALL_RESULT";

    private UpdateInstaller() {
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

        // Copying a full APK into the install session takes long enough to
        // jank or ANR the UI, so the JNI call returns after the permission
        // check and the transfer runs on its own thread. Android then shows
        // its confirmation screen as usual.
        new Thread(() -> installSession(context, apk), "chording-update").start();
        return null;
    }

    private static void installSession(Context context, File apk) {
        PackageInstaller installer = context.getPackageManager().getPackageInstaller();
        PackageInstaller.SessionParams params =
                new PackageInstaller.SessionParams(
                        PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        params.setAppPackageName(context.getPackageName());

        int sessionId = -1;
        try {
            sessionId = installer.createSession(params);
            PackageInstaller.Session session = installer.openSession(sessionId);
            try (InputStream input = new FileInputStream(apk);
                 OutputStream output = session.openWrite("base.apk", 0, apk.length())) {
                byte[] buffer = new byte[64 * 1024];
                int read;
                while ((read = input.read(buffer)) != -1) {
                    output.write(buffer, 0, read);
                }
                session.fsync(output);
            } finally {
                session.close();
            }

            Intent result = new Intent(context, ImportActivity.class);
            result.setAction(RESULT_ACTION);
            result.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            // Android 12+ rejects an immutable receiver for commit(); the
            // intent is explicit, so mutable is safe here.
            int flags = PendingIntent.FLAG_UPDATE_CURRENT;
            flags |= Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0;
            PendingIntent pending =
                    PendingIntent.getActivity(context, sessionId, result, flags);
            session.commit(pending.getIntentSender());
        } catch (Exception error) {
            Log.e("ChordingUpdate", "could not install the update", error);
            if (sessionId != -1) {
                try {
                    installer.abandonSession(sessionId);
                } catch (Exception ignored) {
                }
            }
        }
    }
}
