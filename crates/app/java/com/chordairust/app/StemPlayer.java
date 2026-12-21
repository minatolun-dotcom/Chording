package com.chordairust.app;

import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioTrack;

import java.io.File;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.util.Arrays;

/**
 * Plays the six stem WAV files together with live gains.
 *
 * The Rust player calls the same static methods it uses for {@link AudioPlayer},
 * so the playhead clock works unchanged. A worker thread reads 2048-frame
 * blocks from each stem, applies the latest gains, sums and clamps them, and
 * writes the mixed block to a streaming AudioTrack.
 */
public final class StemPlayer {
    private static final int SAMPLE_RATE = 44100;
    private static final int BLOCK_FRAMES = 2048;
    private static final String[] STEMS = {"drums", "bass", "other", "vocals", "guitar", "piano"};

    private static RandomAccessFile[] files;
    private static long[] dataStart;
    private static long totalFrames;
    private static long baseFrame;
    private static volatile float[] gains = {1f, 1f, 1f, 1f, 1f, 1f};
    private static volatile boolean playing;
    private static volatile boolean paused;
    private static volatile int generation;
    private static AudioTrack track;
    private static Thread worker;

    private StemPlayer() {
    }

    /** Returns null on success, or a short reason the UI can show. */
    public static synchronized String open(String dirPath) {
        stop();
        File dir = new File(dirPath);
        RandomAccessFile[] opened = new RandomAccessFile[STEMS.length];
        long[] starts = new long[STEMS.length];
        long frames = Long.MAX_VALUE;
        try {
            for (int index = 0; index < STEMS.length; index++) {
                File file = new File(dir, STEMS[index] + ".wav");
                if (!file.isFile()) {
                    closeAll(opened);
                    return "missing stem: " + STEMS[index];
                }
                RandomAccessFile raf = new RandomAccessFile(file, "r");
                opened[index] = raf;
                long[] info = parseWav(raf);
                if (info == null) {
                    closeAll(opened);
                    return "not a 16-bit stereo 44.1 kHz stem: " + STEMS[index];
                }
                starts[index] = info[0];
                frames = Math.min(frames, info[1]);
            }
        } catch (IOException error) {
            closeAll(opened);
            return "could not open stems";
        }
        if (frames <= 0 || frames == Long.MAX_VALUE) {
            closeAll(opened);
            return "empty stems";
        }
        files = opened;
        dataStart = starts;
        totalFrames = frames;
        baseFrame = 0;
        return null;
    }

    /** Gains in engine order: drums, bass, other, vocals, guitar, piano. */
    public static synchronized void setGains(float[] next) {
        float[] copy = new float[STEMS.length];
        for (int i = 0; i < STEMS.length && next != null && i < next.length; i++) {
            float value = next[i];
            if (Float.isNaN(value)) {
                value = 0f;
            }
            copy[i] = Math.max(0f, Math.min(1f, value));
        }
        gains = copy;
    }

    public static synchronized void seekTo(int milliseconds) {
        if (files == null) {
            return;
        }
        long frame = (long) Math.max(0, milliseconds) * SAMPLE_RATE / 1000L;
        long target = Math.min(frame, totalFrames);
        if (!playing) {
            baseFrame = target;
            return;
        }
        boolean wasPaused = paused;
        stopWorker();
        baseFrame = target;
        begin();
        if (wasPaused) {
            pause();
        }
    }

    public static synchronized boolean start() {
        if (files == null) {
            return false;
        }
        if (playing) {
            if (paused) {
                resume();
            }
            return true;
        }
        playing = true;
        paused = false;
        begin();
        return true;
    }

    public static synchronized void pause() {
        if (!playing || paused) {
            return;
        }
        paused = true;
        AudioTrack current = track;
        if (current != null) {
            try {
                current.pause();
            } catch (Exception ignored) {
            }
        }
    }

    public static synchronized boolean resume() {
        if (!playing) {
            return false;
        }
        if (!paused) {
            return true;
        }
        paused = false;
        AudioTrack current = track;
        if (current != null) {
            try {
                current.play();
            } catch (Exception ignored) {
            }
        }
        return true;
    }

    public static synchronized void stop() {
        playing = false;
        paused = false;
        stopWorker();
        closeAll(files);
        files = null;
        dataStart = null;
        totalFrames = 0;
        baseFrame = 0;
    }

    public static boolean isPlaying() {
        return playing && !paused;
    }

    public static synchronized int positionMs() {
        if (files == null) {
            return 0;
        }
        long head = 0;
        AudioTrack current = track;
        if (current != null) {
            try {
                head = current.getPlaybackHeadPosition() & 0xffffffffL;
            } catch (Exception ignored) {
            }
        }
        long frame = Math.min(totalFrames, baseFrame + head);
        return (int) (frame * 1000L / SAMPLE_RATE);
    }

    private static void begin() {
        stopWorker();
        AudioTrack created = createTrack();
        if (created == null) {
            playing = false;
            paused = false;
            return;
        }
        track = created;
        final int mine = ++generation;
        try {
            created.play();
        } catch (Exception ignored) {
        }
        Thread thread = new Thread(() -> mixLoop(mine, created), "StemPlayer");
        worker = thread;
        thread.start();
    }

    private static AudioTrack createTrack() {
        try {
            int minBuffer = AudioTrack.getMinBufferSize(
                    SAMPLE_RATE,
                    AudioFormat.CHANNEL_OUT_STEREO,
                    AudioFormat.ENCODING_PCM_16BIT);
            if (minBuffer <= 0) {
                return null;
            }
            int bufferBytes = Math.max(minBuffer, BLOCK_FRAMES * 4 * 4);
            return new AudioTrack.Builder()
                    .setAudioAttributes(new AudioAttributes.Builder()
                            .setUsage(AudioAttributes.USAGE_MEDIA)
                            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                            .build())
                    .setAudioFormat(new AudioFormat.Builder()
                            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                            .setSampleRate(SAMPLE_RATE)
                            .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                            .build())
                    .setBufferSizeInBytes(bufferBytes)
                    .setTransferMode(AudioTrack.MODE_STREAM)
                    .build();
        } catch (Exception error) {
            return null;
        }
    }

    private static void stopWorker() {
        generation++;
        Thread oldWorker = worker;
        worker = null;
        AudioTrack oldTrack = track;
        track = null;
        if (oldTrack != null) {
            try {
                oldTrack.pause();
            } catch (Exception ignored) {
            }
            try {
                oldTrack.stop();
            } catch (Exception ignored) {
            }
        }
        if (oldWorker != null && oldWorker != Thread.currentThread()) {
            try {
                oldWorker.join(1500);
            } catch (InterruptedException ignored) {
                Thread.currentThread().interrupt();
            }
        }
        if (oldTrack != null) {
            try {
                oldTrack.release();
            } catch (Exception ignored) {
            }
        }
    }

    private static void mixLoop(int mine, AudioTrack output) {
        short[] mix = new short[BLOCK_FRAMES * 2];
        float[] sums = new float[BLOCK_FRAMES * 2];
        byte[] buffer = new byte[BLOCK_FRAMES * 4];
        long position = baseFrame;
        boolean failed = false;
        while (true) {
            if (generation != mine) {
                break;
            }
            if (paused) {
                try {
                    Thread.sleep(10);
                } catch (InterruptedException error) {
                    break;
                }
                continue;
            }
            long remaining = totalFrames - position;
            if (remaining <= 0) {
                break;
            }
            int frames = (int) Math.min(BLOCK_FRAMES, remaining);
            int sampleCount = frames * 2;
            int byteCount = frames * 4;
            Arrays.fill(sums, 0, sampleCount, 0f);
            float[] currentGains = gains;
            RandomAccessFile[] currentFiles = files;
            long[] starts = dataStart;
            for (int stem = 0; stem < STEMS.length; stem++) {
                float gain = currentGains[stem];
                if (gain <= 0f || currentFiles == null || currentFiles[stem] == null) {
                    continue;
                }
                try {
                    RandomAccessFile raf = currentFiles[stem];
                    raf.seek(starts[stem] + position * 4L);
                    raf.readFully(buffer, 0, byteCount);
                } catch (IOException error) {
                    failed = true;
                    break;
                }
                for (int i = 0; i < sampleCount; i++) {
                    int low = buffer[i * 2] & 0xff;
                    int high = buffer[i * 2 + 1];
                    short sample = (short) (low | (high << 8));
                    sums[i] += sample * gain;
                }
            }
            if (failed) {
                break;
            }
            for (int i = 0; i < sampleCount; i++) {
                float value = sums[i];
                if (value > 32767f) {
                    value = 32767f;
                }
                if (value < -32768f) {
                    value = -32768f;
                }
                mix[i] = (short) value;
            }
            int written = output.write(mix, 0, sampleCount, AudioTrack.WRITE_BLOCKING);
            if (written < 0) {
                break;
            }
            position += frames;
        }
        if (generation == mine) {
            playing = false;
            paused = false;
        }
    }

    private static void closeAll(RandomAccessFile[] opened) {
        if (opened == null) {
            return;
        }
        for (RandomAccessFile file : opened) {
            if (file != null) {
                try {
                    file.close();
                } catch (IOException ignored) {
                }
            }
        }
    }

    /** Returns {dataOffset, frameCount} for a 16-bit stereo 44.1 kHz PCM WAV. */
    private static long[] parseWav(RandomAccessFile raf) throws IOException {
        long length = raf.length();
        if (length < 44) {
            return null;
        }
        raf.seek(0);
        byte[] head = new byte[12];
        raf.readFully(head);
        if (head[0] != 'R' || head[1] != 'I' || head[2] != 'F' || head[3] != 'F'
                || head[8] != 'W' || head[9] != 'A' || head[10] != 'V' || head[11] != 'E') {
            return null;
        }
        long position = 12;
        int format = 0;
        int channels = 0;
        int bits = 0;
        long rate = 0;
        long dataOffset = -1;
        long dataSize = 0;
        byte[] chunk = new byte[8];
        while (position + 8 <= length) {
            raf.seek(position);
            raf.readFully(chunk);
            long size = (chunk[4] & 0xffL)
                    | ((chunk[5] & 0xffL) << 8)
                    | ((chunk[6] & 0xffL) << 16)
                    | ((chunk[7] & 0xffL) << 24);
            long body = position + 8;
            if (chunk[0] == 'f' && chunk[1] == 'm' && chunk[2] == 't' && chunk[3] == ' ') {
                if (size < 16 || body + 16 > length) {
                    return null;
                }
                byte[] fmt = new byte[16];
                raf.seek(body);
                raf.readFully(fmt);
                format = (fmt[0] & 0xff) | ((fmt[1] & 0xff) << 8);
                channels = (fmt[2] & 0xff) | ((fmt[3] & 0xff) << 8);
                rate = (fmt[4] & 0xffL)
                        | ((fmt[5] & 0xffL) << 8)
                        | ((fmt[6] & 0xffL) << 16)
                        | ((fmt[7] & 0xffL) << 24);
                bits = (fmt[14] & 0xff) | ((fmt[15] & 0xff) << 8);
            } else if (chunk[0] == 'd' && chunk[1] == 'a' && chunk[2] == 't' && chunk[3] == 'a') {
                dataOffset = body;
                dataSize = Math.min(size, length - body);
            }
            position = body + size + (size & 1);
        }
        if (format != 1 || channels != 2 || rate != SAMPLE_RATE || bits != 16
                || dataOffset < 0 || dataSize < 4) {
            return null;
        }
        return new long[]{dataOffset, dataSize / 4};
    }
}
