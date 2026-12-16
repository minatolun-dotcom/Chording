/**
 * YIN pitch detection — reference implementation and test harness.
 *
 * ┌─────────────────────────────────────────────────────────────────────────┐
 * │ THIS FILE IS NOT DEPLOYED.                                              │
 * │                                                                         │
 * │ Cloudflare Pages ignores the entire /functions directory whenever an    │
 * │ advanced-mode `_worker.js` is present in the output directory — and     │
 * │ this project has one. So this is not a Pages Function and never runs    │
 * │ on the edge.                                                            │
 * │                                                                         │
 * │ What it *is*: the canonical, readable version of the pitch detector,    │
 * │ runnable under Node so the algorithm can actually be tested. An         │
 * │ AudioWorkletProcessor cannot be imported or unit-tested outside a real  │
 * │ audio thread, so `public/pitch-worklet.js` carries a hand-inlined copy  │
 * │ of the same maths. The two must be kept in sync — if you change the     │
 * │ algorithm here, mirror it there, then re-run:                           │
 * │                                                                         │
 * │     node functions/detectPitch.js                                       │
 * └─────────────────────────────────────────────────────────────────────────┘
 *
 * Algorithm: de Cheveigné & Kawahara (2002), "YIN, a fundamental frequency
 * estimator for speech and music", JASA 111(4). Steps 1-5 below map onto the
 * numbered steps in the paper.
 */

/** Guitar-tuned defaults. Standard tuning spans E2 82.41 Hz → E4 329.63 Hz. */
export const DEFAULTS = {
  /** Below drop-D (73.42 Hz), so a slack low string is still tracked. */
  fmin: 70,
  /** Comfortably above E4, without wasting search range on nothing. */
  fmax: 500,
  /** YIN's absolute threshold. Lower = stricter about what counts as pitched. */
  threshold: 0.15,
  /** Integration window, in samples. See the note on cost below. */
  window: 1024,
  /** Below this RMS the frame is treated as silence and skipped entirely. */
  rmsFloor: 0.005,
};

/**
 * Build a detector bound to a sample rate.
 *
 * All scratch memory is allocated once, here. The returned function must not
 * allocate: in the worklet it runs on the audio render thread, where a GC
 * pause is an audible dropout.
 *
 * Cost is the reason the frequency range is bounded so tightly. The difference
 * function is O(window × tauMax); at 48 kHz that is ~1024 × 686 ≈ 700k
 * multiply-accumulates per analysis. Widening `fmin` to, say, 30 Hz would
 * double that for frequencies no guitar produces.
 *
 * @param {object} options
 * @param {number} options.sampleRate  Hardware rate — never assume 44100.
 * @returns {{ detect: Function, frameSize: number, tauMin: number, tauMax: number }}
 */
export function createPitchDetector(options) {
  const {
    sampleRate,
    fmin = DEFAULTS.fmin,
    fmax = DEFAULTS.fmax,
    threshold = DEFAULTS.threshold,
    window: W = DEFAULTS.window,
    rmsFloor = DEFAULTS.rmsFloor,
  } = options;

  if (!Number.isFinite(sampleRate) || sampleRate <= 0) {
    throw new RangeError(`sampleRate must be a positive number, got ${sampleRate}`);
  }

  // A lag of `tau` samples corresponds to a frequency of sampleRate / tau, so
  // the frequency bounds invert into lag bounds.
  const tauMin = Math.max(2, Math.floor(sampleRate / fmax));
  const tauMax = Math.ceil(sampleRate / fmin);

  if (tauMin >= tauMax) {
    throw new RangeError(`fmin (${fmin}) must be below fmax (${fmax})`);
  }

  // The difference function compares a window of W samples against the same
  // window shifted by up to tauMax, so a frame needs both.
  const frameSize = W + tauMax;

  const diff = new Float32Array(tauMax + 1);
  const cmnd = new Float32Array(tauMax + 1);

  /**
   * Estimate the fundamental frequency of one frame.
   *
   * @param {Float32Array} samples  At least `frameSize` samples, oldest first.
   * @param {number} [offset]       Index of the first sample to analyse.
   * @returns {{frequency: number, clarity: number, rms: number, tau: number}|null}
   *          `null` when the frame is below the noise floor. A result is always
   *          returned for audible frames, but `clarity` may be low — the caller
   *          decides what to trust.
   */
  function detect(samples, offset = 0) {
    if (samples.length - offset < frameSize) {
      throw new RangeError(
        `need ${frameSize} samples from offset ${offset}, got ${samples.length - offset}`
      );
    }

    // ---- Noise gate -------------------------------------------------------
    // Cheap, and it runs first on purpose: silence is the common case between
    // plucks, and this makes silence free rather than 700k operations.
    let power = 0;
    for (let j = 0; j < W; j++) {
      const s = samples[offset + j];
      power += s * s;
    }
    const rms = Math.sqrt(power / W);
    if (rms < rmsFloor) return null;

    // ---- Step 1+2: squared difference function -----------------------------
    // d(tau) = sum over the window of (x[j] - x[j+tau])^2.
    // Minimal where the signal best matches itself one period later.
    diff[0] = 0;
    for (let tau = 1; tau <= tauMax; tau++) {
      let sum = 0;
      for (let j = 0; j < W; j++) {
        const delta = samples[offset + j] - samples[offset + j + tau];
        sum += delta * delta;
      }
      diff[tau] = sum;
    }

    // ---- Step 3: cumulative mean normalized difference ---------------------
    // This is the step that makes YIN better than plain autocorrelation on
    // plucked strings. Raw d(tau) is trivially near zero at tau=0 and dips at
    // *every* multiple of the period, so a naive minimum-finder latches onto
    // whichever harmonic happens to be loudest — on a guitar low E, that is
    // usually the 2nd harmonic, giving an answer exactly one octave sharp.
    // Dividing by the running mean of d penalises short lags, so the true
    // fundamental wins even when it is quieter than its own harmonics.
    cmnd[0] = 1;
    let runningSum = 0;
    for (let tau = 1; tau <= tauMax; tau++) {
      runningSum += diff[tau];
      // runningSum is 0 only for pure digital silence, already gated above.
      cmnd[tau] = runningSum > 0 ? (diff[tau] * tau) / runningSum : 1;
    }

    // ---- Step 4: absolute threshold ----------------------------------------
    // Take the *first* dip below the threshold rather than the global minimum.
    // Preferring the earliest qualifying dip is what keeps the estimate on the
    // fundamental instead of sliding down to a sub-harmonic at 2x the period.
    let tau = tauMin;
    let bestTau = -1;
    while (tau <= tauMax) {
      if (cmnd[tau] < threshold) {
        // Walk to the bottom of this dip.
        while (tau + 1 <= tauMax && cmnd[tau + 1] < cmnd[tau]) tau++;
        bestTau = tau;
        break;
      }
      tau++;
    }

    if (bestTau === -1) {
      // Nothing convincing. Fall back to the global minimum and let the low
      // clarity score tell the caller to be sceptical.
      let min = Infinity;
      for (let t = tauMin; t <= tauMax; t++) {
        if (cmnd[t] < min) {
          min = cmnd[t];
          bestTau = t;
        }
      }
    }

    // ---- Step 5: parabolic interpolation -----------------------------------
    // Without this, resolution is quantised to whole samples of lag: at 48 kHz
    // one sample near E2 is ~6 cents, which is worse than the ±5 cent window a
    // tuner needs to resolve. Fitting a parabola through the three points
    // around the minimum recovers sub-sample precision, taking the error well
    // under a cent.
    const refinedTau = parabolicMinimum(cmnd, bestTau, tauMin, tauMax);

    return {
      frequency: sampleRate / refinedTau,
      // cmnd at the minimum is an aperiodicity measure: 0 = perfectly
      // periodic, 1 = noise. Invert it so bigger means more trustworthy.
      clarity: Math.max(0, Math.min(1, 1 - cmnd[bestTau])),
      rms,
      tau: refinedTau,
    };
  }

  return { detect, frameSize, tauMin, tauMax, sampleRate, window: W };
}

/**
 * Refine the position of a minimum by fitting a parabola through the sample
 * at `x` and its two neighbours.
 *
 * For points at t = -1, 0, 1 with values a, b, c the vertex sits at
 * t = (a - c) / (2 * (a + c - 2b)).
 */
function parabolicMinimum(arr, x, lo, hi) {
  if (x <= lo || x >= hi) return x;

  const a = arr[x - 1];
  const b = arr[x];
  const c = arr[x + 1];
  const denom = a + c - 2 * b;

  // denom <= 0 means the three points are not convex, so there is no interior
  // minimum to find and the correction would push the estimate the wrong way.
  if (denom <= 0) return x;

  const shift = (a - c) / (2 * denom);
  // A true minimum lies between the neighbours. Anything further out is a
  // numerical artefact, not a better estimate.
  return Math.abs(shift) < 1 ? x + shift : x;
}

/* ========================================================================== *
 * Self-test — `node functions/detectPitch.js`
 * ========================================================================== */

/** Standard tuning, as {name, frequency} pairs. Mirrors public/notes.js. */
const TARGETS = [
  ['E2', 82.4069],
  ['A2', 110.0],
  ['D3', 146.8324],
  ['G3', 195.9977],
  ['B3', 246.9417],
  ['E4', 329.6276],
];

const centsBetween = (detected, target) => 1200 * Math.log2(detected / target);

/** Deterministic PRNG, so a failure is always reproducible. */
function mulberry32(seed) {
  return function random() {
    seed |= 0;
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/**
 * Synthesize a test tone.
 *
 * @param {number[]} partials  Amplitude of harmonic n at index n-1.
 * @param {number} decay       Exponential decay time constant in seconds; 0 = steady.
 * @param {number} inharmonicity  String stiffness coefficient B. Real guitar
 *        strings are slightly inharmonic — partial n sits at n·f0·sqrt(1+B·n²),
 *        not exactly n·f0 — and a detector that only works on perfect harmonic
 *        stacks would flatter itself.
 */
function synth({ f0, sampleRate, length, partials, decay = 0, inharmonicity = 0, noise = 0, seed = 1 }) {
  const out = new Float32Array(length);
  const random = mulberry32(seed);

  for (let n = 0; n < partials.length; n++) {
    const amp = partials[n];
    if (amp === 0) continue;
    const h = n + 1;
    const freq = f0 * h * Math.sqrt(1 + inharmonicity * h * h);
    // A fixed phase per partial keeps the test deterministic but avoids every
    // partial starting at zero, which would be an unrealistically easy signal.
    const phase = (h * 1.7) % (2 * Math.PI);
    const omega = (2 * Math.PI * freq) / sampleRate;
    for (let i = 0; i < length; i++) {
      out[i] += amp * Math.sin(omega * i + phase);
    }
  }

  if (decay > 0) {
    for (let i = 0; i < length; i++) {
      out[i] *= Math.exp(-i / (decay * sampleRate));
    }
  }

  if (noise > 0) {
    for (let i = 0; i < length; i++) {
      out[i] += noise * (random() * 2 - 1);
    }
  }

  return out;
}

/**
 * Load `public/pitch-worklet.js` and instantiate its processor.
 *
 * The worklet cannot be imported: it has no exports (deliberately — see the
 * header there) and it references AudioWorkletGlobalScope globals that do not
 * exist in Node. So it is evaluated in a `vm` sandbox with those globals
 * stubbed, which has the useful side effect of testing the *real deployed
 * file* rather than a copy of it.
 */
async function loadWorkletProcessor({ sampleRate, processorOptions }) {
  const { readFileSync } = await import('node:fs');
  const { fileURLToPath } = await import('node:url');
  const vm = await import('node:vm');

  const source = readFileSync(
    fileURLToPath(new URL('../public/pitch-worklet.js', import.meta.url)),
    'utf8'
  );

  const posted = [];

  class AudioWorkletProcessorStub {
    constructor() {
      this.port = { postMessage: (message) => posted.push(message), onmessage: null };
    }
  }

  const context = vm.createContext({
    sampleRate,
    AudioWorkletProcessor: AudioWorkletProcessorStub,
    // `registerProcessor` is intentionally left undefined so the guard at the
    // bottom of the worklet skips registration.
  });

  // Same lexical scope as the script body, so the class declaration is visible.
  vm.runInContext(`${source}\n;globalThis.__PitchProcessor = PitchProcessor;`, context);

  const processor = new context.__PitchProcessor({ processorOptions });
  return { processor, posted };
}

/**
 * Drive the worklet with 128-sample blocks, exactly as the audio thread would,
 * and check it lands on the same answer as the reference implementation.
 *
 * This exercises what the reference cannot: the sliced state machine, the
 * sliding buffer, the noise gate, and the hop timing.
 */
async function runWorkletEquivalenceTest() {
  console.log('\nworklet vs reference (public/pitch-worklet.js in a sandbox)');

  const sampleRate = 48000;
  const detector = createPitchDetector({ sampleRate });
  let failures = 0;
  let checks = 0;

  for (const [name, target] of TARGETS) {
    checks++;

    // The highpass is effectively disabled so the two implementations see
    // identical samples; it is a DC blocker, not part of the estimator.
    const { processor, posted } = await loadWorkletProcessor({
      sampleRate,
      processorOptions: { highpassHz: 1e-6 },
    });

    const total = detector.frameSize + 4 * 1024;
    const signal = synth({
      f0: target, sampleRate, length: total,
      partials: [0.1, 1, 0.6, 0.4, 0.25, 0.15], // the octave trap again
      inharmonicity: 1e-4,
    });

    const block = new Float32Array(128);
    for (let offset = 0; offset + 128 <= total; offset += 128) {
      block.set(signal.subarray(offset, offset + 128));
      processor.process([[block]], [[new Float32Array(128)]], {});
    }

    const results = posted.filter((m) => m.frequency !== null);
    if (results.length === 0) {
      failures++;
      console.log(`  ✗ ${name}: worklet produced no estimate`);
      continue;
    }

    const workletHz = results[results.length - 1].frequency;
    const reference = detector.detect(signal, total - detector.frameSize);
    const drift = centsBetween(workletHz, reference.frequency);
    const error = centsBetween(workletHz, target);

    // 1 cent is far tighter than any real divergence: a mismatched algorithm
    // shows up as an octave (1200 cents), not a rounding difference.
    if (Math.abs(drift) > 1) {
      failures++;
      console.log(
        `  ✗ ${name}: worklet ${workletHz.toFixed(2)} Hz vs reference ` +
          `${reference.frequency.toFixed(2)} Hz — ${drift.toFixed(2)} cents apart`
      );
    } else {
      console.log(
        `  ✓ ${name.padEnd(4)} ${workletHz.toFixed(2)} Hz  ` +
          `(${error >= 0 ? '+' : ''}${error.toFixed(2)} cents vs target, ` +
          `${Math.abs(drift).toFixed(3)} from reference, ${results.length} estimates)`
      );
    }
  }

  // The hop timing must actually deliver an update inside the 20–30 ms the
  // brief requires, or the needle lags the string.
  checks++;
  const { processor, posted } = await loadWorkletProcessor({ sampleRate, processorOptions: {} });
  const length = 48000; // one second
  const tone = synth({ f0: 110, sampleRate, length, partials: [1, 0.6, 0.3] });
  const block = new Float32Array(128);
  for (let offset = 0; offset + 128 <= length; offset += 128) {
    block.set(tone.subarray(offset, offset + 128));
    processor.process([[block]], [[new Float32Array(128)]], {});
  }
  const estimates = posted.filter((m) => m.frequency !== null).length;
  const periodMs = 1000 / estimates;
  if (periodMs > 30) {
    failures++;
    console.log(`  ✗ update period ${periodMs.toFixed(1)} ms exceeds the 30 ms budget`);
  } else {
    console.log(`  ✓ ${estimates} estimates/sec — one every ${periodMs.toFixed(1)} ms (budget 30)`);
  }

  return { failures, checks };
}

async function runSelfTest() {
  const cases = [
    {
      name: 'pure sine',
      tolerance: 1,
      build: (f0, sampleRate, length) =>
        synth({ f0, sampleRate, length, partials: [1] }),
    },
    {
      // Perfectly harmonic partials — this isolates detector accuracy from the
      // physical stretch tested in the next case.
      name: 'harmonic-rich, ideal string',
      tolerance: 1,
      build: (f0, sampleRate, length) =>
        synth({
          f0, sampleRate, length,
          partials: [1, 0.7, 0.5, 0.35, 0.25, 0.15],
        }),
    },
    {
      // Stiff steel string, B = 1e-4. Partial n sits at n·f0·sqrt(1+B·n²), so
      // the 4th partial is +1.4 cents sharp and the 6th +3.1. YIN fits one
      // period against all of them, so it lands ~1.2 cents above the nominal
      // f0. That offset is a real property of the string, not detector error —
      // every tuner reads a stiff string slightly sharp, which is why the
      // tolerance here is looser than for the ideal case above.
      name: 'inharmonic steel string (B=1e-4)',
      tolerance: 2.5,
      build: (f0, sampleRate, length) =>
        synth({
          f0, sampleRate, length,
          partials: [1, 0.7, 0.5, 0.35, 0.25, 0.15],
          inharmonicity: 1e-4,
        }),
    },
    {
      // The octave-error trap. A plucked low E heard through a phone mic has
      // almost no energy at the fundamental — the 2nd harmonic dominates — and
      // small speakers reproduce none of it either. A detector without YIN's
      // cumulative-mean normalization reports exactly double the frequency here.
      name: 'weak fundamental + decay (octave trap)',
      tolerance: 2.5,
      build: (f0, sampleRate, length) =>
        synth({
          f0, sampleRate, length,
          partials: [0.1, 1, 0.6, 0.4, 0.25, 0.15],
          decay: 1.5,
          inharmonicity: 1e-4,
          noise: 0.005,
        }),
    },
    {
      name: 'noisy room (SNR ~20 dB)',
      tolerance: 3,
      build: (f0, sampleRate, length) =>
        synth({
          f0, sampleRate, length,
          partials: [0.8, 0.6, 0.4, 0.2],
          noise: 0.08,
          inharmonicity: 1e-4,
        }),
    },
  ];

  let failures = 0;
  let checks = 0;

  for (const sampleRate of [48000, 44100]) {
    const detector = createPitchDetector({ sampleRate });
    console.log(
      `\n${sampleRate} Hz  (frame ${detector.frameSize} samples, ` +
        `lag range ${detector.tauMin}–${detector.tauMax})`
    );

    for (const testCase of cases) {
      const errors = [];
      let worst = null;

      for (const [name, target] of TARGETS) {
        checks++;
        const samples = testCase.build(target, sampleRate, detector.frameSize);
        const result = detector.detect(samples);

        if (!result) {
          failures++;
          console.log(`  ✗ ${testCase.name} @ ${name}: gated as silence`);
          continue;
        }

        const error = centsBetween(result.frequency, target);
        errors.push(Math.abs(error));

        if (Math.abs(error) > testCase.tolerance) {
          failures++;
          const octave = Math.abs(error) > 1150 ? '  ← OCTAVE ERROR' : '';
          console.log(
            `  ✗ ${testCase.name} @ ${name}: ${result.frequency.toFixed(2)} Hz, ` +
              `${error.toFixed(2)} cents off (limit ${testCase.tolerance})${octave}`
          );
        } else if (!worst || Math.abs(error) > Math.abs(worst.error)) {
          worst = { name, error, clarity: result.clarity };
        }
      }

      if (errors.length === TARGETS.length && Math.max(...errors) <= testCase.tolerance) {
        console.log(
          `  ✓ ${testCase.name.padEnd(38)} worst ${Math.max(...errors).toFixed(2)} cents ` +
            `(limit ${testCase.tolerance}), clarity ${worst.clarity.toFixed(3)}`
        );
      }
    }
  }

  // Silence must gate, not hallucinate a pitch.
  const detector = createPitchDetector({ sampleRate: 48000 });
  checks++;
  if (detector.detect(new Float32Array(detector.frameSize)) !== null) {
    failures++;
    console.log('\n  ✗ digital silence: expected null');
  } else {
    console.log('\n  ✓ digital silence gated');
  }

  // Broadband noise is audible, so it will not gate — but it must not be
  // mistaken for a note. Low clarity is how the UI knows to ignore it.
  checks++;
  const noiseOnly = synth({
    f0: 0, sampleRate: 48000, length: detector.frameSize,
    partials: [], noise: 0.3, seed: 7,
  });
  const noiseResult = detector.detect(noiseOnly);
  if (noiseResult && noiseResult.clarity > 0.85) {
    failures++;
    console.log(`  ✗ white noise: clarity ${noiseResult.clarity.toFixed(3)} would pass the UI gate`);
  } else {
    const reported = noiseResult ? noiseResult.clarity.toFixed(3) : 'gated';
    console.log(`  ✓ white noise rejected (clarity ${reported} < 0.85 gate)`);
  }

  const worklet = await runWorkletEquivalenceTest();
  failures += worklet.failures;
  checks += worklet.checks;

  console.log(
    `\n${failures === 0 ? 'PASS' : 'FAIL'} — ${checks - failures}/${checks} checks\n`
  );
  return failures === 0;
}

// Run the self-test only when executed directly, so importing stays side-effect free.
if (typeof process !== 'undefined' && process.argv[1]) {
  const { pathToFileURL } = await import('node:url');
  if (import.meta.url === pathToFileURL(process.argv[1]).href) {
    process.exit((await runSelfTest()) ? 0 : 1);
  }
}
