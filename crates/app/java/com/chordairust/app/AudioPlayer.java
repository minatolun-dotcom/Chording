package com.chordairust.app;

import android.media.AudioAttributes;
import android.media.MediaPlayer;
import android.media.PlaybackParams;

import java.io.File;

/**
 * Playback control for the Rust UI. All state is static and synchronised so the
 * JNI calls coming from Rust frames cannot race each other.
 */
public final class AudioPlayer {
    private static MediaPlayer player;
    private static boolean player_prepared;
    private static boolean pending_start;
    private static int pending_seek_ms;

    private AudioPlayer() {
    }

    /**
     * Returns null on success, or a short reason the UI can show to the user.
     *
     * `prepare()` is asynchronous, so the player is started and seeked from the
     * `OnPreparedListener`: calling `start()` before preparation finished used to
     * leave the player stuck and made playback feel slow to begin with.
     */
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
        // Mark this as music so the phone uses the media path without voice
        // processing or call effects, which can add noise to the sound.
        media.setAudioAttributes(new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                .build());
        player = media;
        player_prepared = false;
        pending_start = false;
        pending_seek_ms = 0;
        media.setOnPreparedListener(mp -> {
            player = mp;
            player_prepared = true;
            // Seek before starting: starting first plays a moment at 0:00 and
            // then jumps to the requested position, which is audible as a
            // stutter when a song is opened away from its beginning.
            if (pending_seek_ms > 0) {
                int milliseconds = pending_seek_ms;
                pending_seek_ms = 0;
                mp.seekTo(milliseconds);
            }
            if (pending_start) {
                pending_start = false;
                mp.start();
            }
        });
        try {
            media.setDataSource(file.getAbsolutePath());
            media.prepareAsync();
            return null;
        } catch (Exception error) {
            try {
                media.release();
            } catch (Exception ignored) {
            }
            player = null;
            player_prepared = false;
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
            if (player.isPlaying()) {
                return true;
            }
            if (player_prepared) {
                player.start();
                return true;
            }
            // Not prepared yet: the listener starts the player once ready.
            pending_start = true;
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
            if (player_prepared && !player.isPlaying()) {
                player.start();
            } else if (!player_prepared) {
                pending_start = true;
            }
            return true;
        } catch (Exception error) {
            return false;
        }
    }

    /**
     * Playback rate used while the user jogs the waveform with a finger. A
     * speed of 1.0 is normal; MediaPlayer rejects zero and negative rates.
     */
    public static synchronized void setSpeed(float speed) {
        try {
            if (player == null || !player_prepared) {
                return;
            }
            PlaybackParams params = player.getPlaybackParams();
            params.setSpeed(speed <= 0.0f ? 1.0f : speed);
            player.setPlaybackParams(params);
        } catch (Exception ignored) {
        }
    }

    public static synchronized void seekTo(int milliseconds) {
        try {
            if (player == null) {
                return;
            }
            if (player_prepared) {
                player.seekTo(milliseconds);
            } else {
                pending_seek_ms = milliseconds;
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
        pending_start = false;
        pending_seek_ms = 0;
        try {
            player.reset();
        } catch (Exception ignored) {
        }
        try {
            player.release();
        } catch (Exception ignored) {
        }
        player = null;
        player_prepared = false;
    }
}
