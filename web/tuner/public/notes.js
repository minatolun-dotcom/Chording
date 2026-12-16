/**
 * Note and string definitions for standard guitar tuning.
 *
 * Frequencies are derived from MIDI note numbers rather than written down as
 * literals, so there is one source of truth and no chance of a typo'd table
 * silently detuning one string.
 */

/** Concert pitch. */
export const A4_HZ = 440;

/** MIDI note number of A4, the anchor for the whole scale. */
export const A4_MIDI = 69;

/** Cents within which a string counts as in tune. ±5 is the usual tuner spec. */
export const IN_TUNE_CENTS = 5;

/** The full-scale deflection of the meter, in cents. */
export const METER_RANGE_CENTS = 50;

/**
 * Standard tuning, thickest string first.
 *
 * `string` is the conventional guitar numbering, where the *thinnest* string is
 * the 1st — the reverse of the order they are listed in, which is why it is
 * stored explicitly rather than inferred from the index.
 */
const STRING_DEFS = [
  { id: 'E2', note: 'E', octave: 2, midi: 40, string: 6, label: 'Low E' },
  { id: 'A2', note: 'A', octave: 2, midi: 45, string: 5, label: 'A' },
  { id: 'D3', note: 'D', octave: 3, midi: 50, string: 4, label: 'D' },
  { id: 'G3', note: 'G', octave: 3, midi: 55, string: 3, label: 'G' },
  { id: 'B3', note: 'B', octave: 3, midi: 59, string: 2, label: 'B' },
  { id: 'E4', note: 'E', octave: 4, midi: 64, string: 1, label: 'High E' },
];

/** Convert a MIDI note number to its frequency in hertz. */
export function midiToFreq(midi) {
  return A4_HZ * Math.pow(2, (midi - A4_MIDI) / 12);
}

/** Convert a frequency to a (fractional) MIDI note number. */
export function freqToMidi(frequency) {
  return A4_MIDI + 12 * Math.log2(frequency / A4_HZ);
}

/**
 * Interval between two frequencies in cents (1/100 of a semitone).
 *
 * Positive means `detected` is sharp of `target`. Cents are used throughout the
 * UI rather than hertz because they are perceptually linear: 5 cents sounds
 * equally out of tune on the low E as on the high E, whereas 5 Hz is a shrug
 * on one string and glaring on the other.
 */
export function centsBetween(detected, target) {
  return 1200 * Math.log2(detected / target);
}

/** The six strings, with frequencies resolved. */
export const STRINGS = Object.freeze(
  STRING_DEFS.map((def) => Object.freeze({ ...def, frequency: midiToFreq(def.midi) }))
);

/** Look up a string by its id, e.g. `'E2'`. */
export function stringById(id) {
  return STRINGS.find((s) => s.id === id) ?? null;
}

/**
 * Find the string a detected frequency is closest to.
 *
 * Used by auto mode. Adjacent strings are 4–5 semitones (400–500 cents) apart,
 * so a genuine note is always within ~250 cents of its own string; anything
 * further out is a harmonic, a neighbouring instrument, or noise.
 *
 * @param {number} frequency
 * @param {number} [maxCents] How far off a string a reading may be and still
 *        be attributed to it.
 * @returns {{string: object, cents: number}|null}
 */
export function nearestString(frequency, maxCents = 250) {
  if (!Number.isFinite(frequency) || frequency <= 0) return null;

  let best = null;
  for (const string of STRINGS) {
    const cents = centsBetween(frequency, string.frequency);
    if (!best || Math.abs(cents) < Math.abs(best.cents)) {
      best = { string, cents };
    }
  }

  return best && Math.abs(best.cents) <= maxCents ? best : null;
}

/**
 * Tuning guidance for a deviation in cents.
 *
 * @returns {'flat'|'sharp'|'in-tune'}
 */
export function tuningDirection(cents, tolerance = IN_TUNE_CENTS) {
  if (Math.abs(cents) <= tolerance) return 'in-tune';
  return cents < 0 ? 'flat' : 'sharp';
}
