package com.chordairust.app;

import android.media.MediaPlayer;

/**
 * Playback control for the Rust UI. All state is static and synchronised so the
 * JNI calls coming from Rust frames cannot race each other.
 */
public final class AudioPlayer {
    private static MediaPlayer player;

    private AudioPlayer() {
    }

    public static synchronized boolean open(String path) {
        stop();
        try {
            MediaPlayer media = new MediaPlayer();
            media.setDataSource(path);
            media.prepare();
            player = media;
            return true;
        } catch (Exception error) {
            player = null;
            return false;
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
        if (player != null) {
            try {
                if (player.isPlaying()) {
                    player.stop();
                }
                player.release();
            } catch (Exception ignored) {
            }
            player = null;
        }
    }
}
