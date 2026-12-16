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

        record = open(sampleRate, buffer);
        running = true;

        Thread reader = new Thread(AudioRecorder::readLoop, "chordai-mic");
        reader.setDaemon(true);
        worker = reader;
        reader.start();
    }

    /**
     * Open the microphone, preferring a source with no speech processing.
     *
     * Echo cancellation, noise suppression and automatic gain are tuned for
     * speech: they gate a sustained guitar note or pump its level as it decays.
     * UNPROCESSED is the raw source; VOICE_RECOGNITION keeps gain fixed on many
     * devices; MIC is the last resort. A source that fails to open falls
     * through to the next one instead of leaving the tuner without audio.
     */
    private static AudioRecord open(int sampleRate, int buffer) {
        int[] sources = new int[] {
            MediaRecorder.AudioSource.UNPROCESSED,
            MediaRecorder.AudioSource.VOICE_RECOGNITION,
            MediaRecorder.AudioSource.MIC,
        };
        RuntimeException lastError = null;
        for (int source : sources) {
            AudioRecord created;
            try {
                created = new AudioRecord(
                        source,
                        sampleRate,
                        AudioFormat.CHANNEL_IN_MONO,
                        AudioFormat.ENCODING_PCM_16BIT,
                        buffer);
            } catch (RuntimeException error) {
                lastError = error;
                continue;
            }
            if (created.getState() != AudioRecord.STATE_INITIALIZED) {
                created.release();
                continue;
            }
            try {
                created.startRecording();
                return created;
            } catch (RuntimeException error) {
                lastError = error;
                created.release();
            }
        }
        throw new IllegalStateException(
                lastError != null ? lastError.getMessage() : "the microphone is not available",
                lastError);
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
