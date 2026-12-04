package com.chordairust.app;

import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.util.Log;
import android.webkit.MimeTypeMap;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.UUID;

/**
 * Launches the Storage Access Framework picker and copies the result into the
 * inbox directory passed by the Rust side (or files/library/inbox as a fallback).
 */
public class ImportActivity extends Activity {
    private static final int PICK_AUDIO = 1001;
    private static final String EXTRA_INBOX_PATH = "inbox_path";
    private static final String INSTALL_RESULT = "com.chordairust.app.INSTALL_RESULT";

    private String inboxPath;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        setTheme(android.R.style.Theme_Translucent_NoTitleBar);
        super.onCreate(savedInstanceState);
        Intent launch = getIntent();
        // PackageInstaller delivers its status to this activity. When Android
        // wants the user to confirm, the status carries the intent that shows
        // the system's install screen; without starting it nothing happens.
        if (launch != null && INSTALL_RESULT.equals(launch.getAction())) {
            int status = launch.getIntExtra(
                    PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
            Log.i("ChordingUpdate", "install status " + status);
            if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                Intent confirm = launch.getParcelableExtra(Intent.EXTRA_INTENT);
                if (confirm != null) {
                    confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    try {
                        startActivity(confirm);
                    } catch (Exception error) {
                        Log.e("ChordingUpdate", "could not show the installer", error);
                    }
                } else {
                    Log.e("ChordingUpdate", "installer confirmation intent was missing");
                }
            } else if (status == PackageInstaller.STATUS_FAILURE) {
                Log.e("ChordingUpdate", "install failed: "
                        + launch.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE));
            }
            finish();
            return;
        }
        inboxPath = launch == null ? null : launch.getStringExtra(EXTRA_INBOX_PATH);

        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("audio/*");
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION
                | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
        try {
            startActivityForResult(intent, PICK_AUDIO);
        } catch (Exception error) {
            finish();
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != PICK_AUDIO || resultCode != RESULT_OK || data == null) {
            finish();
            return;
        }
        Uri uri = data.getData();
        if (uri == null) {
            finish();
            return;
        }

        File inbox = inboxDirectory();
        if (inbox == null || (!inbox.exists() && !inbox.mkdirs())) {
            finish();
            return;
        }

        String extension = extensionFor(uri);
        String displayName = displayNameFor(uri);
        String base = sanitize(displayName);
        // Unique storage name, human title preserved: Rust strips "__<uuid>".
        String fileName = base + "__" + UUID.randomUUID().toString() + extension;
        File destination = new File(inbox, fileName);
        File partial = new File(inbox, fileName + ".part");

        boolean copied = false;
        try (InputStream input = getContentResolver().openInputStream(uri);
             OutputStream output = new FileOutputStream(partial)) {
            if (input == null) {
                finish();
                return;
            }
            byte[] buffer = new byte[8192];
            int read;
            while ((read = input.read(buffer)) != -1) {
                output.write(buffer, 0, read);
            }
            copied = true;
        } catch (Exception error) {
            partial.delete();
        } finally {
            if (copied) {
                if (!partial.renameTo(destination)) {
                    partial.delete();
                }
            }
            finish();
        }
    }

    private File inboxDirectory() {
        if (inboxPath != null && !inboxPath.isEmpty()) {
            return new File(inboxPath);
        }
        return new File(getFilesDir(), "library/inbox");
    }

    private String sanitize(String name) {
        if (name == null || name.isEmpty()) {
            return "import";
        }
        StringBuilder builder = new StringBuilder();
        for (int i = 0; i < name.length() && builder.length() < 80; i++) {
            char c = name.charAt(i);
            if (Character.isLetterOrDigit(c) || c == ' ' || c == '-' || c == '_'
                    || c == '(' || c == ')' || c == '[' || c == ']') {
                builder.append(c);
            } else {
                builder.append('_');
            }
        }
        String cleaned = builder.toString().trim();
        while (cleaned.startsWith(".")) {
            cleaned = cleaned.substring(1).trim();
        }
        return cleaned.isEmpty() ? "import" : cleaned;
    }

    private String extensionFor(Uri uri) {
        String mime = getContentResolver().getType(uri);
        if (mime != null) {
            String extension = MimeTypeMap.getSingleton().getExtensionFromMimeType(mime);
            if (extension != null && extension.matches("[A-Za-z0-9]{1,8}")) {
                return "." + extension.toLowerCase();
            }
        }

        String displayName = displayNameFor(uri);
        int dot = displayName.lastIndexOf('.');
        if (dot >= 0 && dot < displayName.length() - 1) {
            String candidate = displayName.substring(dot + 1);
            if (candidate.matches("[A-Za-z0-9]{1,8}")) {
                return "." + candidate.toLowerCase();
            }
        }
        return ".audio";
    }

    private String displayNameFor(Uri uri) {
        try (Cursor cursor = getContentResolver().query(
                uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                int index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (index >= 0) {
                    String name = cursor.getString(index);
                    if (name != null) {
                        return name;
                    }
                }
            }
        } catch (Exception ignored) {
        }
        return "import";
    }
}
