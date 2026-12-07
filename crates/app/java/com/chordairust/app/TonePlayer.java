package com.chordairust.app;

import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioTrack;

/** Plays the reference pitch for one open string. */
public final class TonePlayer {
    private static final int SAMPLE_RATE = 44100;
    private static final double SECONDS = 2.8;
    private static final double LEVEL = 0.34;

    private static AudioTrack track;

    private TonePlayer() {
    }

    public static synchronized void play(float frequency) {
        stop();

        short[] samples = pluck(frequency);

        int minimum = AudioTrack.getMinBufferSize(
                SAMPLE_RATE, AudioFormat.CHANNEL_OUT_MONO, AudioFormat.ENCODING_PCM_16BIT);
        AudioTrack built = new AudioTrack.Builder()
                .setAudioAttributes(new AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build())
                .setAudioFormat(new AudioFormat.Builder()
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                        .setSampleRate(SAMPLE_RATE)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                        .build())
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setBufferSizeInBytes(Math.max(minimum, 8192))
                .build();
        if (built.getState() != AudioTrack.STATE_INITIALIZED) {
            android.util.Log.w(
                    "Chording", "the reference tone could not open an audio track ("
                            + built.getState() + ")");
            built.release();
            return;
        }
        built.play();
        track = built;
        // Feeding the track blocks as it drains, so the tone is written from
        // its own thread and released once the last sample has sounded.
        new Thread(() -> {
            try {
                built.write(samples, 0, samples.length);
                Thread.sleep(250);
            } catch (Exception ignored) {
            }
            synchronized (TonePlayer.class) {
                if (track != built) {
                    return;
                }
                track = null;
            }
            try {
                built.stop();
            } catch (Exception ignored) {
            }
            built.release();
        }, "ChordingTone").start();
    }

    /**
     * Karplus–Strong: a short burst of filtered noise circulates in a delay
     * line one period long, losing a little energy each pass, which sounds like
     * a clean plucked string instead of a synthetic beep.
     */
    private static short[] pluck(double frequency) {
        int rate = SAMPLE_RATE;
        int length = (int) (rate * SECONDS);
        // The averaging loop runs half a sample short of this delay line.
        int period = (int) Math.round(rate / frequency - 0.5);
        if (period < 2) {
            period = 2;
        }
        double generated = rate / (period - 0.5);
        double ratio = frequency / generated;

        // Plain strings are brighter than the wound bass strings.
        double brightness = frequency < 140.0 ? 0.30 : frequency < 220.0 ? 0.48 : 0.72;
        float[] line = new float[period];
        int noise = 0x2545f491;
        double lowpass = 0.0;
        for (int i = 0; i < period; i++) {
            noise = noise * 1664525 + 1013904223;
            double white = ((noise >>> 8) & 0xFFFFFF) / 8388608.0 - 1.0;
            lowpass += brightness * (white - lowpass);
            line[i] = (float) lowpass;
        }

        double loss = 0.999978;
        float[] raw = new float[length];
        int index = 0;
        for (int i = 0; i < length; i++) {
            float current = line[index];
            float next = line[(index + 1) % period];
            raw[i] = current;
            line[index] = (float) ((current + next) * 0.5 * loss);
            index = (index + 1) % period;
        }

        // Retune by the fraction the integer delay line left over, then take
        // the rumble out and soften the very top.
        int outLength = (int) (length / ratio);
        double highpass = 1.0 - Math.exp(-2.0 * Math.PI * 55.0 / rate);
        double airCoef = 1.0 - Math.exp(-2.0 * Math.PI * 5600.0 / rate);
        float[] shaped = new float[outLength];
        double rumble = 0.0;
        double air = 0.0;
        double peak = 0.0;
        for (int i = 0; i < outLength; i++) {
            double position = i * ratio;
            int floor = (int) position;
            double fraction = position - floor;
            float left = floor < length ? raw[floor] : 0.0f;
            float right = floor + 1 < length ? raw[floor + 1] : left;
            double value = left + (right - left) * fraction;
            rumble += highpass * (value - rumble);
            double high = value - rumble;
            air += airCoef * (high - air);
            shaped[i] = (float) air;
            peak = Math.max(peak, Math.abs(air));
        }

        double gain = peak > 0.0 ? LEVEL / peak : 0.0;
        int fadeIn = (int) (rate * 0.003);
        int fadeOut = (int) (rate * 0.35);
        short[] samples = new short[outLength];
        for (int i = 0; i < outLength; i++) {
            double value = shaped[i] * gain;
            if (i < fadeIn) {
                value *= (double) i / fadeIn;
            }
            if (i + fadeOut > outLength) {
                value *= (double) (outLength - i) / fadeOut;
            }
            value = Math.max(-1.0, Math.min(1.0, value));
            samples[i] = (short) (value * Short.MAX_VALUE);
        }
        return samples;
    }

    /** Stop the previous tone before starting another. */
    public static synchronized void stop() {
        if (track == null) {
            return;
        }
        try {
            track.stop();
        } catch (Exception ignored) {
        }
        try {
            track.release();
        } catch (Exception ignored) {
        }
        track = null;
    }
}
