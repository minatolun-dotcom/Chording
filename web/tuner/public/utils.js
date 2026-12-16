/** Small numeric and signal-smoothing helpers shared by the tuner UI. */

export const clamp = (value, min, max) => (value < min ? min : value > max ? max : value);

export const lerp = (a, b, t) => a + (b - a) * t;

/**
 * Rolling median over the last `size` values.
 *
 * This is the cheapest effective defence against the one failure mode that
 * survives YIN: an isolated frame that lands an octave out, usually right at
 * the attack transient of a pluck when the string is still behaving
 * chaotically. A mean would smear that outlier across the following second; a
 * median discards it outright, as long as the outliers stay a minority.
 */
export class MedianFilter {
  constructor(size = 5) {
    this.size = size;
    this.values = [];
    this.sorted = [];
  }

  push(value) {
    this.values.push(value);
    if (this.values.length > this.size) this.values.shift();

    // Copy before sorting — the insertion order is what makes this a *rolling*
    // window, and sorting in place would destroy it.
    this.sorted = this.values.slice().sort((a, b) => a - b);
    return this.sorted[this.sorted.length >> 1];
  }

  get filled() {
    return this.values.length === this.size;
  }

  reset() {
    this.values.length = 0;
    this.sorted.length = 0;
  }
}

/**
 * One-pole low-pass filter whose responsiveness depends on how far the input
 * has moved.
 *
 * A fixed smoothing constant forces a bad trade: smooth enough for a still
 * readout means sluggish when you switch strings, and snappy enough to switch
 * strings means the last digit never stops twitching. Scaling the coefficient
 * with the size of the change gives both — small wobbles are damped hard,
 * genuine jumps pass through almost immediately.
 *
 * Operates on cents, not hertz, so `knee` means the same thing on every string.
 */
export class AdaptiveSmoother {
  /**
   * @param {object} options
   * @param {number} options.slow  Coefficient for small changes (heavy damping).
   * @param {number} options.fast  Coefficient for large changes (fast tracking).
   * @param {number} options.knee  Deviation, in cents, at which `fast` is reached.
   */
  constructor({ slow = 0.08, fast = 0.55, knee = 15 } = {}) {
    this.slow = slow;
    this.fast = fast;
    this.knee = knee;
    this.value = null;
  }

  push(value) {
    if (this.value === null || !Number.isFinite(this.value)) {
      this.value = value;
      return value;
    }

    const deviation = Math.abs(value - this.value);
    const alpha = lerp(this.slow, this.fast, clamp(deviation / this.knee, 0, 1));
    this.value += alpha * (value - this.value);
    return this.value;
  }

  reset() {
    this.value = null;
  }
}

/**
 * Damped spring, integrated with semi-implicit Euler.
 *
 * Drives the needle. Detection results arrive at ~40 Hz but the display runs at
 * the refresh rate, so the needle is animated toward the latest reading rather
 * than snapped to it — that decoupling is what makes the movement look
 * mechanical instead of like a value being reassigned 40 times a second.
 *
 * Slightly underdamped on purpose: a needle that settles with a hint of
 * overshoot reads as a physical object.
 */
export class Spring {
  constructor({ stiffness = 180, damping = 24, value = 0 } = {}) {
    this.stiffness = stiffness;
    this.damping = damping;
    this.value = value;
    this.velocity = 0;
  }

  /** @param {number} dt Seconds since the last step. */
  step(target, dt) {
    // A long frame (backgrounded tab, GC pause) would otherwise integrate to
    // an explosive velocity. Cap it rather than let the needle fly off.
    const h = clamp(dt, 0, 1 / 30);
    const acceleration = this.stiffness * (target - this.value) - this.damping * this.velocity;
    this.velocity += acceleration * h;
    this.value += this.velocity * h;
    return this.value;
  }

  snap(value) {
    this.value = value;
    this.velocity = 0;
  }
}

/**
 * Format a frequency for display, keeping the precision useful rather than
 * merely available — hundredths of a hertz is below what the detector can
 * honestly resolve frame to frame.
 */
export function formatHz(frequency) {
  if (!Number.isFinite(frequency)) return '—';
  return frequency.toFixed(1);
}

/** Format a cents deviation with an explicit sign, e.g. `+7` / `−3`. */
export function formatCents(cents) {
  if (!Number.isFinite(cents)) return '—';
  const rounded = Math.round(cents);
  if (rounded === 0) return '0';
  // U+2212 minus, which aligns with digits; the ASCII hyphen does not.
  return rounded > 0 ? `+${rounded}` : `−${Math.abs(rounded)}`;
}
