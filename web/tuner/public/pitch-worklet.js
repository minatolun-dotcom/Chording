/**
 * PitchProcessor — YIN fundamental-frequency detection on the audio render thread.
 *
 * ── This file must stay self-contained ──────────────────────────────────────
 * `AudioWorklet.addModule()` loads this as a module script into a bare
 * AudioWorkletGlobalScope: no `window`, no `document`, and — critically — no
 * dependable support for importing sibling modules across browsers. So the YIN
 * maths is inlined here rather than imported from a shared file. The readable
 * copy lives in `functions/detectPitch.js`, and the self-test there re-executes
 * *this* file in a sandbox and asserts both produce identical results, so the
 * duplication cannot silently drift.
 *
 * ── Why the analysis is sliced ──────────────────────────────────────────────
 * The difference function is O(window × tauMax) — around 700k multiply-adds per
 * analysis. Measured at ~2.4 ms on a desktop, against a render quantum budget
 * of 128/48000 ≈ 2.67 ms. Doing it in one burst would consume essentially the
 * entire callback and drop audio on a phone.
 *
 * The total work is unavoidable, but its *distribution* is not: the lag loop is
 * split across SLICES successive `process()` calls, each doing a fixed slab of
 * lags. Average load is unchanged; peak load per callback drops by 8×. One
 * complete estimate lands every SLICES+1 quanta ≈ 24 ms, inside the 20–30 ms
 * the tuner needs.
 */

/** Below drop-D, so a slack low string is still tracked. */
const FMIN = 70;
/** Comfortably above E4 (329.6 Hz). */
const FMAX = 500;
/** YIN's absolute threshold — a lag must dip below this to count as pitched. */
const THRESHOLD = 0.15;
/** Integration window, in samples. */
const WINDOW = 1024;
/** New samples required before another analysis starts. */
const HOP = 1024;
/** RMS below which a frame is silence and is not analysed at all. */
const RMS_FLOOR = 0.005;
/** Render quanta to spread one difference function over. */
const SLICES = 8;
/** Highpass corner, in Hz — removes DC offset and handling rumble. */
const HIGHPASS_HZ = 50;

class PitchProcessor extends AudioWorkletProcessor {
  constructor(options = {}) {
    super();

    const opts = (options && options.processorOptions) || {};
    this.threshold = opts.threshold ?? THRESHOLD;
    this.rmsFloor = opts.rmsFloor ?? RMS_FLOOR;
    this.window = opts.window ?? WINDOW;
    this.hop = opts.hop ?? HOP;

    // `sampleRate` is a global in AudioWorkletGlobalScope and reflects the
    // actual hardware rate — 48 kHz on most iPhones, 44.1 kHz on some. Never
    // assume; every lag bound below depends on it.
    this.tauMin = Math.max(2, Math.floor(sampleRate / (opts.fmax ?? FMAX)));
    this.tauMax = Math.ceil(sampleRate / (opts.fmin ?? FMIN));
    this.frameSize = this.window + this.tauMax;

    // Sliding history, oldest sample first, newest at the end.
    this.buffer = new Float32Array(this.frameSize);
    // Frozen copy the sliced analysis runs against. Without this, `buffer`
    // would keep shifting underneath a computation spanning several quanta and
    // each slice would be measuring a different signal.
    this.frame = new Float32Array(this.frameSize);

    this.diff = new Float32Array(this.tauMax + 1);
    this.cmnd = new Float32Array(this.tauMax + 1);

    this.tausPerSlice = Math.ceil(this.tauMax / (opts.slices ?? SLICES));
    this.analysing = false;
    this.tauCursor = 1;
    this.pendingRms = 0;
    this.samplesSinceAnalysis = 0;

    // One-pole DC blocker: y[n] = a·(y[n−1] + x[n] − x[n−1]).
    this.hpCoeff = Math.exp((-2 * Math.PI * (opts.highpassHz ?? HIGHPASS_HZ)) / sampleRate);
    this.hpLastIn = 0;
    this.hpLastOut = 0;

    this.alive = true;
    this.port.onmessage = (event) => {
      if (event.data && event.data.type === 'stop') this.alive = false;
    };
  }

  /**
   * @returns {boolean} `false` tears the processor down; anything else keeps it
   *          resident. It must stay alive across silence, so this returns true
   *          unconditionally until the main thread says otherwise.
   */
  process(inputs) {
    if (!this.alive) return false;

    const channel = inputs[0] && inputs[0][0];
    // The graph can call us before the mic stream is flowing. Not an error.
    if (!channel || channel.length === 0) return true;

    this.ingest(channel);

    if (this.analysing) {
      this.advance();
    } else if (this.samplesSinceAnalysis >= this.hop) {
      this.begin();
    }

    // The output is left untouched, i.e. silence. See tuner.js for why this
    // node is connected to the destination at all.
    return true;
  }

  /** Highpass a block of input and append it to the sliding buffer. */
  ingest(block) {
    const n = block.length;
    const buffer = this.buffer;

    // Shift the history left to make room. ~8 KB per 128 samples, which is
    // trivial next to the analysis and much simpler to reason about than a
    // ring buffer whose wrap point has to be unwound before every analysis.
    buffer.copyWithin(0, n);
    const start = buffer.length - n;

    const a = this.hpCoeff;
    let lastIn = this.hpLastIn;
    let lastOut = this.hpLastOut;

    for (let i = 0; i < n; i++) {
      const x = block[i];
      const y = a * (lastOut + x - lastIn);
      buffer[start + i] = y;
      lastIn = x;
      lastOut = y;
    }

    this.hpLastIn = lastIn;
    this.hpLastOut = lastOut;
    this.samplesSinceAnalysis += n;
  }

  /** Snapshot the current frame and either gate it or start the sliced analysis. */
  begin() {
    this.samplesSinceAnalysis = 0;
    this.frame.set(this.buffer);

    // Noise gate first, so silence between plucks costs nothing.
    const frame = this.frame;
    const W = this.window;
    let power = 0;
    for (let j = 0; j < W; j++) {
      const s = frame[j];
      power += s * s;
    }
    const rms = Math.sqrt(power / W);

    if (rms < this.rmsFloor) {
      this.port.postMessage({ frequency: null, clarity: 0, rms });
      return;
    }

    this.pendingRms = rms;
    this.tauCursor = 1;
    this.diff[0] = 0;
    this.analysing = true;
  }

  /** Compute one slab of the difference function; finish when the range is done. */
  advance() {
    const frame = this.frame;
    const diff = this.diff;
    const W = this.window;
    const tauMax = this.tauMax;

    let tau = this.tauCursor;
    const end = Math.min(tauMax, tau + this.tausPerSlice - 1);

    // Step 1 of YIN: squared difference between the window and itself, lagged.
    for (; tau <= end; tau++) {
      let sum = 0;
      for (let j = 0; j < W; j++) {
        const delta = frame[j] - frame[j + tau];
        sum += delta * delta;
      }
      diff[tau] = sum;
    }

    this.tauCursor = tau;
    if (tau > tauMax) this.finish();
  }

  /** Normalize, pick the winning lag, refine it, and report. */
  finish() {
    this.analysing = false;

    const diff = this.diff;
    const cmnd = this.cmnd;
    const tauMin = this.tauMin;
    const tauMax = this.tauMax;

    // Step 3: cumulative mean normalized difference. This is what stops the
    // detector reporting an octave sharp on a plucked low E, where the 2nd
    // harmonic carries more energy than the fundamental. Raw difference dips
    // at every multiple of the period; dividing by the running mean penalises
    // short lags so the true fundamental wins regardless of harmonic balance.
    cmnd[0] = 1;
    let runningSum = 0;
    for (let tau = 1; tau <= tauMax; tau++) {
      runningSum += diff[tau];
      cmnd[tau] = runningSum > 0 ? (diff[tau] * tau) / runningSum : 1;
    }

    // Step 4: first dip below the absolute threshold, not the global minimum —
    // preferring the earliest qualifying lag keeps the estimate on the
    // fundamental rather than sliding to a sub-harmonic at twice the period.
    let tau = tauMin;
    let bestTau = -1;
    while (tau <= tauMax) {
      if (cmnd[tau] < this.threshold) {
        while (tau + 1 <= tauMax && cmnd[tau + 1] < cmnd[tau]) tau++;
        bestTau = tau;
        break;
      }
      tau++;
    }

    if (bestTau === -1) {
      let min = Infinity;
      for (let t = tauMin; t <= tauMax; t++) {
        if (cmnd[t] < min) {
          min = cmnd[t];
          bestTau = t;
        }
      }
    }

    // Step 5: parabolic interpolation. Whole-sample lag resolution is about
    // 6 cents near E2 — coarser than the ±5 cent window a tuner must resolve —
    // so this step is what makes the reading usable, not merely nicer.
    let refined = bestTau;
    if (bestTau > tauMin && bestTau < tauMax) {
      const a = cmnd[bestTau - 1];
      const b = cmnd[bestTau];
      const c = cmnd[bestTau + 1];
      const denom = a + c - 2 * b;
      if (denom > 0) {
        const shift = (a - c) / (2 * denom);
        if (Math.abs(shift) < 1) refined = bestTau + shift;
      }
    }

    const clarity = Math.max(0, Math.min(1, 1 - cmnd[bestTau]));

    this.port.postMessage({
      frequency: sampleRate / refined,
      clarity,
      rms: this.pendingRms,
    });
  }
}

// Guarded so the Node self-test can evaluate this file in a sandbox without a
// real AudioWorkletGlobalScope.
if (typeof registerProcessor === 'function') {
  registerProcessor('pitch-processor', PitchProcessor);
}
