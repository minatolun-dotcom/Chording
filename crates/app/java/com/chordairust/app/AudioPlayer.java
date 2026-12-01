package com.chordairust.app;

import android.media.MediaPlayer;

import java.io.File;

/**
 * Playback control for the Rust UI. All state is static and synchronised so the
 * JNI calls coming from Rust frames cannot race each other.
 */
public final class AudioPlayer {
    private static MediaPlayer player;

    private AudioPlayer() {
    }

    /** Returns null on success, or a short reason the UI can show to the user. */
    public static synchronized String open(String path) {
        stop();
        File file = new File(path);
        if (!file.exists()) {
            return "the file no longer exists";
        }
        if (!file.canRead()) {
            return "the file cannot be read";
        }
        if (file.length() == 0) {
            return "the file is empty";
        }

        MediaPlayer media = new MediaPlayer();
        try {
            media.setDataSource(file.getAbsolutePath());
            media.prepare();
            player = media;
            return null;
        } catch (Exception error) {
            try {
                media.release();
            } catch (Exception ignored) {
            }
            player = null;
            String detail = error.getMessage();
            return detail == null || detail.isEmpty()
                    ? error.getClass().getSimpleName()
                    : detail;
        }
    }

    public static synchronized boolean start() {
        try {
            if (player == null) {
                return false;
            }
            player.start();
            return true;
        } catch (Exception error) {
            return false;
        }
    }

    public static synchronized void pause() {
        try {
            if (player != null && player.isPlaying()) {
                player.pause();
            }
        } catch (Exception ignored) {
        }
    }

    public static synchronized boolean resume() {
        try {
            if (player == null) {
                return false;
            }
            player.start();
            return true;
        } catch (Exception error) {
            return false;
        }
    }

    public static synchronized void seekTo(int milliseconds) {
        try {
            if (player != null) {
                player.seekTo(milliseconds);
            }
        } catch (Exception ignored) {
        }
    }

    public static synchronized int positionMs() {
        try {
            return player == null ? 0 : player.getCurrentPosition();
        } catch (Exception error) {
            return 0;
        }
    }

    public static synchronized boolean isPlaying() {
        try {
            return player != null && player.isPlaying();
        } catch (Exception error) {
            return false;
        }
    }

    public static synchronized void stop() {
        if (player == null) {
            return;
        }
        try {
            player.reset();
        } catch (Exception ignored) {
        }
        try {
            player.release();
        } catch (Exception ignored) {
        }
        player = null;
    }
}
