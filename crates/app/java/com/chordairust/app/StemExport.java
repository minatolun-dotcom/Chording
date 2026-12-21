package com.chordairust.app;

import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.net.Uri;
import android.os.Environment;
import android.provider.MediaStore;

import java.io.File;
import java.io.FileInputStream;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * Saves a mixed stems WAV into the public Downloads folder.
 *
 * On Android 10 and newer, MediaStore lets an app add its own files to
 * Downloads without a storage permission. The file lives in
 * {@code Download/Chording} and stays there until the user deletes it.
 */
public final class StemExport {
    private static final String FOLDER = "Chording";

    private StemExport() {
    }

    /**
     * Copies {@code sourcePath} into Downloads/Chording as {@code displayName}.
     *
     * @return {@code "Downloads/Chording/<name>"} on success, or a message
     *         starting with {@code "ERROR: "} when the copy fails.
     */
    public static String save(Context context, String sourcePath, String displayName) {
        ContentResolver resolver = context.getContentResolver();
        Uri collection = MediaStore.Downloads.EXTERNAL_CONTENT_URI;
        ContentValues values = new ContentValues();
        values.put(MediaStore.Downloads.DISPLAY_NAME, displayName);
        values.put(MediaStore.Downloads.MIME_TYPE, "audio/wav");
        values.put(
                MediaStore.Downloads.RELATIVE_PATH,
                Environment.DIRECTORY_DOWNLOADS + "/" + FOLDER);
        values.put(MediaStore.Downloads.IS_PENDING, 1);
        Uri item = null;
        try {
            item = resolver.insert(collection, values);
            if (item == null) {
                return "ERROR: Could not create the file in Downloads.";
            }
            try (InputStream in = new FileInputStream(new File(sourcePath));
                    OutputStream out = resolver.openOutputStream(item)) {
                if (out == null) {
                    resolver.delete(item, null, null);
                    return "ERROR: Could not open the file in Downloads.";
                }
                byte[] buffer = new byte[64 * 1024];
                int read;
                while ((read = in.read(buffer)) > 0) {
                    out.write(buffer, 0, read);
                }
            }
            values.clear();
            values.put(MediaStore.Downloads.IS_PENDING, 0);
            resolver.update(item, values, null, null);
            return "Downloads/" + FOLDER + "/" + displayName;
        } catch (Exception error) {
            if (item != null) {
                try {
                    resolver.delete(item, null, null);
                } catch (Exception ignored) {
                }
            }
            String message = error.getMessage();
            return "ERROR: " + (message == null ? "could not save the mix" : message);
        }
    }
}
