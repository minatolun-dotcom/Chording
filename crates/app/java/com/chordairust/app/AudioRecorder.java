package com.chordairust.app;

import android.Manifest;
import android.app.Activity;
import android.content.pm.PackageManager;
import android.media.AudioFormat;
import android.media.AudioRecord;
import android.media.MediaRecorder;
import android.os.Build;

/**
 * Microphone capture for the guitar tuner.
 *
 * A single background thread reads fixed blocks from AudioRecord and hands them
 * to Rust; the detector itself lives there. Keeping the thread on this side
 * means Rust never has to own a Java audio callback, and stopping is a plain
 * join.
 */
public final class AudioRecorder {
    private static final int REQUEST_CODE = 0x4D49;

    private static AudioRecord record;
    private static Thread worker;
    private static volatile boolean running;

    /** Copies one block of mono 16-bit PCM to Rust. */
    private static native void nativeSamples(short[] data, int count);

    /** Reports the answer to the runtime permission prompt. */
    private static native void nativePermission(boolean granted);

    private AudioRecorder() {
    }

    public static boolean hasPermission(Activity activity) {
        return Build.VERSION.SDK_INT < Build.VERSION_CODES.M
                || activity.checkSelfPermission(Manifest.permission.RECORD_AUDIO)
                        == PackageManager.PERMISSION_GRANTED;
    }

    public static void requestPermission(Activity activity) {
        if (hasPermission(activity)) {
            nativePermission(true);
            return;
        }
        activity.requestPermissions(
                new String[] {Manifest.permission.RECORD_AUDIO}, REQUEST_CODE);
    }

    /** Called by the activity once Android has the user's answer. */
    public static void onPermissionResult(int requestCode, int[] grantResults) {
        if (requestCode != REQUEST_CODE) {
            return;
        }
        boolean granted = grantResults.length > 0
                && grantResults[0] == PackageManager.PERMISSION_GRANTED;
        nativePermission(granted);
    }

    public static synchronized void start(int sampleRate) {
        if (running) {
            return;
        }
        int minimum = AudioRecord.getMinBufferSize(
                sampleRate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT);
        if (minimum <= 0) {
            minimum = sampleRate / 4;
        }
        // A little headroom over the minimum keeps the reader from starving
        // between blocks.
        int buffer = Math.max(minimum, sampleRate / 8);

        AudioRecord created;
        try {
            created = new AudioRecord(
                    MediaRecorder.AudioSource.MIC,
                    sampleRate,
                    AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT,
                    buffer);
        } catch (RuntimeException error) {
            throw new IllegalStateException(error.getMessage(), error);
        }
        if (created.getState() != AudioRecord.STATE_INITIALIZED) {
            created.release();
            throw new IllegalStateException("the microphone is not available");
        }

        record = created;
        running = true;
        try {
            record.startRecording();
        } catch (RuntimeException error) {
            running = false;
            record.release();
            record = null;
            throw new IllegalStateException(error.getMessage(), error);
        }

        Thread reader = new Thread(AudioRecorder::readLoop, "chordai-mic");
        reader.setDaemon(true);
        worker = reader;
        reader.start();
    }

    private static void readLoop() {
        short[] block = new short[1024];
        while (running) {
            int read;
            try {
                read = record.read(block, 0, block.length);
            } catch (RuntimeException error) {
                break;
            }
            if (read > 0) {
                nativeSamples(block, read);
            }
        }
    }

    public static synchronized void stop() {
        if (!running && record == null) {
            return;
        }
        running = false;
        Thread reader = worker;
        worker = null;
        if (reader != null) {
            try {
                reader.join(300);
            } catch (InterruptedException ignored) {
                Thread.currentThread().interrupt();
            }
        }
        AudioRecord captured = record;
        record = null;
        if (captured != null) {
            try {
                captured.stop();
            } catch (RuntimeException ignored) {
                // Already stopped by the platform.
            }
            captured.release();
        }
    }
}
