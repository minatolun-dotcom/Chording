/**
 * Note, instrument and tuning definitions.
 *
 * Frequencies are derived from MIDI note numbers rather than written down as
 * literals, so there is one source of truth and no chance of a typo'd table
 * silently detuning one string.
 *
 * The instrument and tuning list extends the upstream guitar-only app with
 * bass, ukulele and violin tunings. The pitch detector itself is unchanged.
 */

/** Concert pitch. */
export const A4_HZ = 440;

/** MIDI note number of A4, the anchor for the whole scale. */
export const A4_MIDI = 69;

/** Cents within which a string counts as in tune. ±5 is the usual tuner spec. */
export const IN_TUNE_CENTS = 5;

/** The full-scale deflection of the meter, in cents. */
export const METER_RANGE_CENTS = 50;

const SEMITONES = {
  C: 0,
  'C#': 1,
  Db: 1,
  D: 2,
  'D#': 3,
  Eb: 3,
  E: 4,
  F: 5,
  'F#': 6,
  Gb: 6,
  G: 7,
  'G#': 8,
  Ab: 8,
  A: 9,
  'A#': 10,
  Bb: 10,
  B: 11,
};

/**
 * Instruments and their tunings, low string first in playing order.
 *
 * Each string entry is `[note, gaugeInches, optionalLabel]`. Gauges are in
 * inches and set the drawn wire weights; strings at .026 and thicker are drawn
 * with a winding. `fmin` and `fmax` bound the YIN search range for the
 * instrument, and `highpassHz` is the DC-blocking corner passed to the worklet.
 */
const INSTRUMENT_DEFS = [
  {
    id: 'guitar',
    name: 'Guitar',
    fmin: 70,
    fmax: 500,
    highpassHz: 50,
    tunings: [
      {
        id: 'standard',
        name: 'Standard',
        strings: [
          ['E2', 0.046, 'Low E'],
          ['A2', 0.036],
          ['D3', 0.026],
          ['G3', 0.017],
          ['B3', 0.013],
          ['E4', 0.010, 'High E'],
        ],
      },
      {
        id: 'drop-d',
        name: 'Drop D',
        strings: [
          ['D2', 0.046],
          ['A2', 0.036],
          ['D3', 0.026],
          ['G3', 0.017],
          ['B3', 0.013],
          ['E4', 0.010],
        ],
      },
      {
        id: 'half-step-down',
        name: 'Half Step Down',
        strings: [
          ['Eb2', 0.046],
          ['Ab2', 0.036],
          ['Db3', 0.026],
          ['Gb3', 0.017],
          ['Bb3', 0.013],
          ['Eb4', 0.010],
        ],
      },
      {
        id: 'whole-step-down',
        name: 'Whole Step Down',
        strings: [
          ['D2', 0.046],
          ['G2', 0.036],
          ['C3', 0.026],
          ['F3', 0.017],
          ['A3', 0.013],
          ['D4', 0.010],
        ],
      },
      {
        id: 'open-g',
        name: 'Open G',
        strings: [
          ['D2', 0.046],
          ['G2', 0.036],
          ['D3', 0.026],
          ['G3', 0.017],
          ['B3', 0.013],
          ['D4', 0.010],
        ],
      },
      {
        id: 'open-d',
        name: 'Open D',
        strings: [
          ['D2', 0.046],
          ['A2', 0.036],
          ['D3', 0.026],
          ['F#3', 0.017],
          ['A3', 0.013],
          ['D4', 0.010],
        ],
      },
      {
        id: 'dadgad',
        name: 'DADGAD',
        strings: [
          ['D2', 0.046],
          ['A2', 0.036],
          ['D3', 0.026],
          ['G3', 0.017],
          ['A3', 0.013],
          ['D4', 0.010],
        ],
      },
    ],
  },
  {
    id: 'bass',
    name: 'Bass',
    fmin: 30,
    fmax: 300,
    highpassHz: 25,
    tunings: [
      {
        id: 'standard',
        name: 'Standard',
        strings: [
          ['E1', 0.105],
          ['A1', 0.085],
          ['D2', 0.065],
          ['G2', 0.045],
        ],
      },
      {
        id: 'drop-d',
        name: 'Drop D',
        strings: [
          ['D1', 0.105],
          ['A1', 0.085],
          ['D2', 0.065],
          ['G2', 0.045],
        ],
      },
      {
        id: 'half-step-down',
        name: 'Half Step Down',
        strings: [
          ['Eb1', 0.105],
          ['Ab1', 0.085],
          ['Db2', 0.065],
          ['Gb2', 0.045],
        ],
      },
      {
        id: 'five-string',
        name: '5-String Standard',
        strings: [
          ['B0', 0.130],
          ['E1', 0.105],
          ['A1', 0.085],
          ['D2', 0.065],
          ['G2', 0.045],
        ],
      },
    ],
  },
  {
    id: 'ukulele',
    name: 'Ukulele',
    fmin: 120,
    fmax: 700,
    highpassHz: 50,
    tunings: [
      {
        id: 'standard',
        name: 'High G',
        strings: [
          ['G4', 0.024],
          ['C4', 0.030],
          ['E4', 0.020],
          ['A4', 0.016],
        ],
      },
      {
        id: 'low-g',
        name: 'Low G',
        strings: [
          ['G3', 0.035],
          ['C4', 0.030],
          ['E4', 0.020],
          ['A4', 0.016],
        ],
      },
      {
        id: 'd-tuning',
        name: 'D Tuning',
        strings: [
          ['A4', 0.024],
          ['D4', 0.030],
          ['F#4', 0.020],
          ['B4', 0.016],
        ],
      },
      {
        id: 'baritone',
        name: 'Baritone',
        strings: [
          ['D3', 0.030],
          ['G3', 0.024],
          ['B3', 0.018],
          ['E4', 0.014],
        ],
      },
    ],
  },
  {
    id: 'violin',
    name: 'Violin',
    fmin: 150,
    fmax: 750,
    highpassHz: 50,
    tunings: [
      {
        id: 'standard',
        name: 'Standard',
        strings: [
          ['G3', 0.026],
          ['D4', 0.019],
          ['A4', 0.014],
          ['E5', 0.010],
        ],
      },
      {
        id: 'cross',
        name: 'Cross Tuning',
        strings: [
          ['A3', 0.026],
          ['E4', 0.019],
          ['A4', 0.014],
          ['E5', 0.010],
        ],
      },
      {
        id: 'cajun',
        name: 'Cajun',
        strings: [
          ['F3', 0.026],
          ['C4', 0.019],
          ['G4', 0.014],
          ['D5', 0.010],
        ],
      },
    ],
  },
];

/** Parse a note such as `E2`, `F#3` or `Eb4` into name, octave and MIDI. */
function parseNote(note) {
  const split = note.search(/[0-9]/);
  const name = note.slice(0, split);
  const octave = Number(note.slice(split));
  const semitone = SEMITONES[name];
  if (semitone === undefined || !Number.isInteger(octave)) {
    throw new RangeError(`Unknown note: ${note}`);
  }
  return { name, octave, midi: (octave + 1) * 12 + semitone };
}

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

function buildTuning(def) {
  const strings = def.strings.map(([name, gauge, label], index) => {
    const parsed = parseNote(name);
    return {
      id: name,
      note: parsed.name,
      octave: parsed.octave,
      midi: parsed.midi,
      frequency: midiToFreq(parsed.midi),
      string: def.strings.length - index,
      gauge,
      wound: gauge >= 0.026,
      label: label ?? parsed.name,
    };
  });

  // Two strings with the same note letter would make "Play the D string"
  // ambiguous, so those rows carry their octave unless a label was given.
  const counts = new Map();
  for (const string of strings) {
    counts.set(string.note, (counts.get(string.note) ?? 0) + 1);
  }
  def.strings.forEach((entry, index) => {
    if (entry[2] || counts.get(strings[index].note) === 1) return;
    strings[index].label = `${strings[index].note}${strings[index].octave}`;
  });

  return {
    id: def.id,
    name: def.name,
    notesText: strings.map((string) => string.note).join(' '),
    strings: Object.freeze(strings.map((string) => Object.freeze(string))),
  };
}

/** Every instrument with its tunings and resolved string frequencies. */
export const INSTRUMENTS = Object.freeze(
  INSTRUMENT_DEFS.map((def) =>
    Object.freeze({
      id: def.id,
      name: def.name,
      fmin: def.fmin,
      fmax: def.fmax,
      highpassHz: def.highpassHz,
      tunings: Object.freeze(def.tunings.map((tuning) => Object.freeze(buildTuning(tuning)))),
    })
  )
);

/** Standard guitar tuning strings, low to high (kept for upstream callers). */
export const STRINGS = INSTRUMENTS[0].tunings[0].strings;

/** Look up an instrument by its id, falling back to standard guitar. */
export function instrumentById(id) {
  return INSTRUMENTS.find((instrument) => instrument.id === id) ?? INSTRUMENTS[0];
}

/** Look up a tuning of an instrument by its id, falling back to its first. */
export function tuningById(instrument, id) {
  return instrument.tunings.find((tuning) => tuning.id === id) ?? instrument.tunings[0];
}

/** Look up a string by its id, e.g. `'E2'`. */
export function stringById(id, strings = STRINGS) {
  return strings.find((string) => string.id === id) ?? null;
}

/**
 * Find the string a detected frequency is closest to.
 *
 * Used by auto mode. Adjacent strings are several semitones apart, so a genuine
 * note is always within ~250 cents of its own string; anything further out is
 * a harmonic, a neighbouring instrument, or noise.
 *
 * @param {number} frequency
 * @param {Array} [strings] The strings of the current instrument and tuning.
 * @param {number} [maxCents] How far off a string a reading may be and still
 *        be attributed to it.
 * @returns {{string: object, cents: number}|null}
 */
export function nearestString(frequency, strings = STRINGS, maxCents = 250) {
  if (!Number.isFinite(frequency) || frequency <= 0) return null;

  let best = null;
  for (const string of strings) {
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
