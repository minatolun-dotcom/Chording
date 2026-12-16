/**
 * Guitar Tuner — main thread.
 *
 * Owns the microphone, the audio graph, and the display. The actual pitch
 * detection happens in pitch-worklet.js on the audio render thread; everything
 * here is about turning a noisy stream of estimates into a reading a person can
 * act on, and about the several ways iOS Safari will otherwise refuse to
 * cooperate.
 */

import {
  INSTRUMENTS,
  instrumentById,
  tuningById,
  IN_TUNE_CENTS,
  METER_RANGE_CENTS,
  centsBetween,
  nearestString,
  tuningDirection,
} from './notes.js';

import {
  clamp,
  MedianFilter,
  AdaptiveSmoother,
  Spring,
  formatHz,
  formatCents,
} from './utils.js';

/* ── Tuning constants ─────────────────────────────────────────────────── */

/** Estimates below this clarity are discarded rather than displayed. */
const CLARITY_GATE = 0.85;
/** Silence for this long returns the display to its idle state. */
const SIGNAL_TIMEOUT_MS = 400;
/** In pinned mode, being further off than this means you are on another string. */
const WRONG_STRING_CENTS = 150;

/** Meter geometry, in the SVG's own coordinate space. */
const METER = { width: 400, centreX: 200, halfSpan: 180, midY: 35 };
const PX_PER_CENT = METER.halfSpan / METER_RANGE_CENTS;

/** Wire geometry for the string rows. */
const WIRE = { width: 300, midY: 14, cycles: 3, points: 48, maxAmplitude: 5.5 };

/** Saved so the chosen instrument and tuning survive reopening the tuner page. */
const STORAGE_KEY = 'chording-tuner-selection';

const TAU = Math.PI * 2;
const prefersReducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

/* ── DOM ──────────────────────────────────────────────────────────────── */

const $ = (id) => document.getElementById(id);

const dom = {
  app: $('app'),
  status: $('status'),
  noteLetter: $('noteLetter'),
  noteOctave: $('noteOctave'),
  reading: $('reading'),
  meter: $('meter'),
  meterTicks: $('meterTicks'),
  meterZone: $('meterZone'),
  meterMarker: $('meterMarker'),
  guidance: $('guidance'),
  hz: $('hz'),
  cents: $('cents'),
  targetHz: $('targetHz'),
  strings: $('strings'),
  autoBtn: $('autoBtn'),
  powerBtn: $('powerBtn'),
  presetBtn: $('presetBtn'),
  presetLabel: $('presetLabel'),
  sheetBackdrop: $('sheetBackdrop'),
  sheetClose: $('sheetClose'),
  instrumentChoices: $('instrumentChoices'),
  tuningChoices: $('tuningChoices'),
  notice: $('notice'),
  noticeTitle: $('noticeTitle'),
  noticeBody: $('noticeBody'),
  noticeDiagnostics: $('noticeDiagnostics'),
  noticeAction: $('noticeAction'),
};

const SVG_NS = 'http://www.w3.org/2000/svg';

/* ── State ────────────────────────────────────────────────────────────── */

const state = {
  running: false,
  instrument: INSTRUMENTS[0],
  tuning: INSTRUMENTS[0].tunings[0],
  strings: INSTRUMENTS[0].tunings[0].strings,
  /** Last tuning chosen for each instrument, so switching back restores it. */
  tuningsByInstrument: {},
  /** null means auto-detect; otherwise the string the user pinned. */
  pinned: null,
  /** The string currently being displayed. */
  active: INSTRUMENTS[0].tunings[0].strings[0],
  smoothedCents: 0,
  detectedHz: null,
  lastValidAt: 0,
  wavePhase: 0,
};

const audio = {
  context: null,
  stream: null,
  source: null,
  node: null,
  sink: null,
  wakeLock: null,
};

const medianHz = new MedianFilter(5);
const centsSmoother = new AdaptiveSmoother({ slow: 0.08, fast: 0.55, knee: 15 });
const markerSpring = new Spring({ stiffness: 180, damping: 24 });

/** Cache of what is currently on screen, so the render loop only writes changes. */
const painted = {};

/* ── Build the meter scale ────────────────────────────────────────────── */

function buildMeter() {
  const frag = document.createDocumentFragment();

  for (let cents = -METER_RANGE_CENTS; cents <= METER_RANGE_CENTS; cents += 5) {
    const major = cents % 25 === 0;
    const x = METER.centreX + cents * PX_PER_CENT;
    const half = major ? 21 : 11;

    const tick = document.createElementNS(SVG_NS, 'line');
    tick.setAttribute('x1', x);
    tick.setAttribute('x2', x);
    tick.setAttribute('y1', METER.midY - half);
    tick.setAttribute('y2', METER.midY + half);
    if (major) tick.setAttribute('class', 'major');
    frag.appendChild(tick);

    if (major) {
      const label = document.createElementNS(SVG_NS, 'text');
      label.setAttribute('x', x);
      label.setAttribute('y', METER.midY + 35);
      label.textContent = cents > 0 ? `+${cents}` : String(cents);
      frag.appendChild(label);
    }
  }

  dom.meterTicks.appendChild(frag);

  // The ±5 cent target window, sized from the same constant the guidance uses
  // so the drawn zone and the "in tune" verdict can never disagree.
  const zoneWidth = IN_TUNE_CENTS * 2 * PX_PER_CENT;
  dom.meterZone.setAttribute('x', METER.centreX - zoneWidth / 2);
  dom.meterZone.setAttribute('width', zoneWidth);
  dom.meterZone.setAttribute('y', METER.midY - 15);
  dom.meterZone.setAttribute('height', 30);
}

/* ── Build the string rows ────────────────────────────────────────────── */

/**
 * Path for a vibrating string, pinned at both ends like the real thing.
 *
 * `amplitude` of 0 gives a straight line, which is the whole point: the string
 * visibly stops moving when the note is in tune.
 */
function wirePath(amplitude, phase) {
  const { width, midY, cycles, points } = WIRE;
  let d = '';

  for (let i = 0; i <= points; i++) {
    const t = i / points;
    const x = t * width;
    // Fixed at nut and bridge, free in the middle.
    const envelope = Math.sin(Math.PI * t);
    const y = midY + amplitude * envelope * Math.sin(TAU * cycles * t - phase);
    d += `${i === 0 ? 'M' : 'L'}${x.toFixed(1)} ${y.toFixed(2)}`;
  }

  return d;
}

function buildStrings() {
  dom.strings.textContent = '';
  const frag = document.createDocumentFragment();

  // Thinnest string on top, matching how a guitar looks held in playing
  // position — the low E is the one nearest you.
  for (const string of [...state.strings].reverse()) {
    const gauge = string.gauge;
    const strokeWidth = Math.max(1, 1 + (gauge - 0.010) * 62);

    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'string';
    button.dataset.id = string.id;
    button.setAttribute('aria-pressed', 'false');
    button.setAttribute(
      'aria-label',
      `${string.label}, string ${string.string}, ${string.frequency.toFixed(1)} hertz`
    );

    // Note letter plus octave, matching the big readout. The two E strings look
    // alike by name, which is true of the instrument as well — the line weight,
    // the gauge and the row order are what tell them apart.
    const name = document.createElement('span');
    name.className = 'string-name';
    name.textContent = string.note;
    name.setAttribute('aria-hidden', 'true');

    const octave = document.createElement('i');
    octave.textContent = String(string.octave);
    name.appendChild(octave);

    const svg = document.createElementNS(SVG_NS, 'svg');
    svg.setAttribute('class', 'string-wire');
    svg.setAttribute('viewBox', `0 0 ${WIRE.width} 28`);
    // The wire stretches to the row width; non-scaling-stroke keeps the gauge
    // honest in screen pixels rather than letting it stretch with the viewBox.
    svg.setAttribute('preserveAspectRatio', 'none');
    svg.setAttribute('aria-hidden', 'true');

    const wire = document.createElementNS(SVG_NS, 'path');
    wire.setAttribute('d', wirePath(0, 0));
    wire.setAttribute('stroke-width', strokeWidth.toFixed(2));
    wire.setAttribute('vector-effect', 'non-scaling-stroke');
    svg.appendChild(wire);

    if (string.wound) {
      const winding = document.createElementNS(SVG_NS, 'path');
      winding.setAttribute('class', 'winding');
      winding.setAttribute('d', wirePath(0, 0));
      winding.setAttribute('stroke-width', (strokeWidth * 0.85).toFixed(2));
      winding.setAttribute('vector-effect', 'non-scaling-stroke');
      svg.appendChild(winding);
    }

    const gaugeLabel = document.createElement('span');
    gaugeLabel.className = 'string-gauge';
    gaugeLabel.textContent = `.${String(Math.round(gauge * 1000)).padStart(3, '0')}`;
    gaugeLabel.setAttribute('aria-hidden', 'true');

    button.append(name, svg, gaugeLabel);
    button.addEventListener('click', () => selectString(string));
    frag.appendChild(button);
  }

  dom.strings.appendChild(frag);
}

/** All wire paths for one string id, so the winding overlay stays in step. */
function wiresFor(id) {
  const button = dom.strings.querySelector(`[data-id="${id}"]`);
  return button ? button.querySelectorAll('path') : [];
}

/* ── String selection ─────────────────────────────────────────────────── */

function selectString(string) {
  // Tapping the pinned string again releases it back to auto — no need to
  // reach for the Auto button to undo a tap.
  state.pinned = state.pinned && state.pinned.id === string.id ? null : string;

  if (state.pinned) state.active = state.pinned;
  centsSmoother.reset();
  medianHz.reset();
  syncSelectionUi();
}

function syncSelectionUi() {
  const pinnedId = state.pinned ? state.pinned.id : null;

  for (const button of dom.strings.children) {
    button.setAttribute('aria-pressed', String(button.dataset.id === pinnedId));
  }

  dom.autoBtn.setAttribute('aria-pressed', String(state.pinned === null));
}

/* ── Audio ────────────────────────────────────────────────────────────── */

async function start() {
  const AudioCtx = window.AudioContext || window.webkitAudioContext;

  if (!AudioCtx || typeof AudioWorkletNode === 'undefined') {
    showNotice(
      'This browser can’t run this tuner',
      'This tuner needs AudioWorklet to analyse sound without stuttering. Safari 14.1, Chrome 66, or Firefox 76 and later all support it.'
    );
    return;
  }

  // getUserMedia is only exposed in a secure context. Over plain HTTP from
  // another device this is simply undefined, which is by far the most common
  // way this app "doesn't work" during development.
  if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {
    showNotice(
      'Microphone needs a secure connection',
      `Browsers only allow microphone access over HTTPS. This page is on ${location.protocol === 'https:' ? 'HTTPS, but the microphone API is still unavailable' : location.protocol + '//'}. Open the deployed https:// address instead — see the README for testing on a phone.`
    );
    return;
  }

  setStatus('Starting');

  // Both of these must happen inside the user gesture. Awaiting getUserMedia
  // first would end the gesture and leave the context suspended on iOS, so the
  // context is created and resumed synchronously here and checked again below.
  const context = new AudioCtx({ latencyHint: 'interactive' });
  audio.context = context;
  context.resume().catch(() => {});

  if (!context.audioWorklet) {
    await teardown();
    showNotice(
      'This browser can’t run this tuner',
      'AudioWorklet is unavailable, so audio can’t be analysed without dropouts. Try Safari 14.1 or later.'
    );
    return;
  }

  let stream;
  try {
    stream = await openMicrophone();
  } catch (error) {
    await teardown();
    showMicrophoneError(error);
    return;
  }

  audio.stream = stream;

  try {
    await context.audioWorklet.addModule('./pitch-worklet.js');
  } catch (error) {
    await teardown();
    showNotice(
      'Couldn’t load the audio processor',
      `pitch-worklet.js failed to load: ${error.message}. It must be served with a JavaScript content type — see the worker in this project.`
    );
    return;
  }

  // Safari can still hand back a suspended context after the awaits above.
  if (context.state === 'suspended') await context.resume().catch(() => {});

  audio.source = context.createMediaStreamSource(stream);
  audio.node = new AudioWorkletNode(context, 'pitch-processor', {
    numberOfInputs: 1,
    numberOfOutputs: 1,
    outputChannelCount: [1],
    processorOptions: {
      fmin: state.instrument.fmin,
      fmax: state.instrument.fmax,
      highpassHz: state.instrument.highpassHz,
    },
  });

  // The worklet emits silence, but it still has to be connected to the
  // destination. The render graph pulls nodes backwards from the destination,
  // so a processor whose output goes nowhere is not reliably scheduled — on
  // Safari it may simply never run. A zero-gain node keeps it in the graph
  // without putting the microphone through the speaker.
  audio.sink = context.createGain();
  audio.sink.gain.value = 0;

  audio.source.connect(audio.node);
  audio.node.connect(audio.sink);
  audio.sink.connect(context.destination);

  audio.node.port.onmessage = (event) => onDetection(event.data);
  context.addEventListener('statechange', onContextStateChange);

  state.running = true;
  dom.app.dataset.state = 'listening';
  dom.powerBtn.textContent = 'Stop';
  setStatus('Listening');
  requestWakeLock();
}

/**
 * Constraint sets to try, best first.
 *
 * The first set is what the tuner actually wants: echo cancellation, noise
 * suppression and automatic gain all disabled. Those are tuned for speech — a
 * sustained note looks like stationary noise to a suppressor and gets gated,
 * and AGC pumps the level as the note decays, smearing the estimate.
 *
 * But a browser is allowed to reject a constraint set it cannot satisfy, and
 * iOS Safari is markedly stricter than Chrome about audio constraints —
 * `channelCount` in particular. Asking for everything at once and giving up on
 * refusal means no microphone at all, which is far worse than a microphone with
 * processing left on. So each step drops the least essential requirement, and
 * the last one asks for nothing but audio.
 */
const CONSTRAINT_LADDER = [
  {
    label: 'full',
    audio: {
      echoCancellation: false,
      noiseSuppression: false,
      autoGainControl: false,
      channelCount: 1,
    },
  },
  {
    label: 'no channelCount',
    audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false },
  },
  { label: 'bare', audio: true },
];

/**
 * Open the microphone, degrading the constraints until one is accepted.
 *
 * A permission refusal is final and rethrown immediately — retrying it would
 * only re-prompt and confuse. Only constraint-shaped failures fall through to
 * the next rung.
 */
async function openMicrophone() {
  let lastError;

  for (const rung of CONSTRAINT_LADDER) {
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: rung.audio });
      audio.constraintProfile = rung.label;
      reportTrackSettings(stream, rung.label);
      return stream;
    } catch (error) {
      lastError = error;
      // The user said no, or there is no device. No constraint change fixes that.
      if (error.name === 'NotAllowedError' || error.name === 'NotFoundError') throw error;
      console.warn(`Tuner: "${rung.label}" constraints rejected (${error.name}), trying simpler`);
    }
  }

  throw lastError;
}

/**
 * Log what the browser actually granted.
 *
 * Constraints are requests, not guarantees: iOS may accept the call and still
 * leave gain control on. When tuning behaves oddly on a device, this is the
 * first thing worth seeing, so it goes to the console rather than staying
 * invisible.
 */
function reportTrackSettings(stream, label) {
  const track = stream.getAudioTracks()[0];
  if (!track || typeof track.getSettings !== 'function') return;

  const s = track.getSettings();
  audio.appliedSettings = s;
  console.info(
    `Tuner: microphone open (${label}) — ` +
      `sampleRate=${s.sampleRate ?? '?'} channels=${s.channelCount ?? '?'} ` +
      `agc=${s.autoGainControl ?? '?'} ns=${s.noiseSuppression ?? '?'} ` +
      `aec=${s.echoCancellation ?? '?'}`
  );
}

async function stop() {
  await teardown();
  state.running = false;
  state.detectedHz = null;
  medianHz.reset();
  centsSmoother.reset();
  markerSpring.snap(0);
  dom.app.dataset.state = 'idle';
  dom.powerBtn.textContent = 'Start tuning';
  setStatus('Ready');
}

/** Release every audio resource. Safe to call from any partially-started state. */
async function teardown() {
  releaseWakeLock();

  if (audio.node) {
    audio.node.port.postMessage({ type: 'stop' });
    audio.node.port.onmessage = null;
    audio.node.disconnect();
  }
  if (audio.source) audio.source.disconnect();
  if (audio.sink) audio.sink.disconnect();

  // Stopping the tracks is what actually turns off the recording indicator.
  if (audio.stream) for (const track of audio.stream.getTracks()) track.stop();

  if (audio.context) {
    audio.context.removeEventListener('statechange', onContextStateChange);
    if (audio.context.state !== 'closed') await audio.context.close().catch(() => {});
  }

  audio.node = audio.source = audio.sink = audio.stream = audio.context = null;
}

async function showMicrophoneError(error) {
  // Distinguishes the two cases that both surface as NotAllowedError: Safari
  // remembering an earlier refusal ("denied"), versus never having asked at all
  // ("prompt"), which would mean something is blocking the request before the
  // user ever sees it. Without this they are indistinguishable on a phone.
  const permission = await microphonePermissionState();

  const messages = {
    NotAllowedError: permission === 'prompt'
      ? [
          'Safari blocked the microphone without asking',
          'The permission is still set to “ask”, so the request was refused before you saw a prompt. That usually means a restriction outside this page: check Settings → Screen Time → Content & Privacy Restrictions → Microphone, and Settings → Safari → Microphone.',
        ]
      : [
          'Microphone access was blocked',
          'Safari remembers a refusal per site. Tap the page-settings icon at the left of the address bar, choose Website Settings, set Microphone to Ask, then reload and tap Start tuning again. You can also check Settings → Safari → Settings for Websites → Microphone.',
        ],
    NotFoundError: [
      'No microphone found',
      'The browser reported no audio input. Connect a microphone and try again.',
    ],
    NotReadableError: [
      'The microphone is busy',
      'Another app or tab is using it. Close that one, then start tuning again.',
    ],
    OverconstrainedError: [
      'The microphone refused the settings',
      `This device rejected every audio configuration the tuner asked for, down to a plain request (${error.constraint || 'unknown constraint'}). Reload and try again, or open the page in Safari rather than from the Home Screen.`,
    ],
    SecurityError: [
      'The browser blocked microphone access',
      'This usually means the page is not in a secure context, or a permissions policy is denying the microphone. Open the https:// address directly in Safari.',
    ],
  };

  const [title, body] = messages[error.name] ?? [
    'Couldn’t open the microphone',
    // The name and message are the only real diagnostic on a phone with no
    // developer console attached, so they are shown rather than swallowed.
    `${error.name}: ${error.message}`,
  ];

  // Standalone mode is verified working on current iOS, so this is offered as a
  // cheap differential test rather than a diagnosis — older iOS releases did
  // restrict the microphone for Home Screen apps, and if opening the same URL in
  // Safari behaves differently, that narrows the problem in one step.
  const hint = isStandalone()
    ? ' The tuner is running from the Home Screen. If it behaves differently when you open the same address in Safari, tell me — that narrows it down.'
    : '';

  // There is no console on a phone, so the facts that identify the failure are
  // put on screen instead of being lost.
  const diagnostics = [
    error.name,
    `permission: ${permission ?? 'unknown'}`,
    `secure: ${window.isSecureContext}`,
    `standalone: ${isStandalone()}`,
  ].join(' · ');

  showNotice(title, body + hint, 'Try again', () => {
    hideNotice();
    start();
  }, diagnostics);
}

/** True when launched from the iOS Home Screen or as an installed web app. */
function isStandalone() {
  return (
    navigator.standalone === true ||
    window.matchMedia('(display-mode: standalone)').matches
  );
}

/**
 * Current microphone permission, or null where it cannot be determined.
 *
 * Safari has historically not supported the `microphone` descriptor, in which
 * case this throws and the answer is simply unknown — which is still better
 * than presenting a guess as fact.
 */
async function microphonePermissionState() {
  if (!navigator.permissions || !navigator.permissions.query) return null;
  try {
    const status = await navigator.permissions.query({ name: 'microphone' });
    return status.state;
  } catch {
    return null;
  }
}

/** iOS suspends the context on interruptions — a call, a switch away, Siri. */
function onContextStateChange() {
  if (!state.running || !audio.context) return;

  if (audio.context.state === 'suspended') {
    setStatus('Paused');
    showNotice('Tuning paused', 'The browser suspended audio while you were away.', 'Resume', async () => {
      hideNotice();
      await audio.context.resume().catch(() => {});
      setStatus('Listening');
      requestWakeLock();
    });
  } else if (audio.context.state === 'running') {
    hideNotice();
    setStatus('Listening');
  }
}

/* ── Wake lock ────────────────────────────────────────────────────────── */

async function requestWakeLock() {
  if (!('wakeLock' in navigator)) return;
  try {
    audio.wakeLock = await navigator.wakeLock.request('screen');
  } catch {
    // Denied or unsupported. Tuning still works, the screen just dims.
  }
}

function releaseWakeLock() {
  if (audio.wakeLock) {
    audio.wakeLock.release().catch(() => {});
    audio.wakeLock = null;
  }
}

/* ── Detection handling ───────────────────────────────────────────────── */

/**
 * One estimate from the worklet.
 *
 * Rejected frames are dropped rather than displayed as zeroes — the render
 * loop's own timeout decides when the display should go idle, which keeps a
 * single dud frame mid-note from blanking the readout.
 */
function onDetection({ frequency, clarity }) {
  if (frequency === null || clarity < CLARITY_GATE) return;

  // The median runs on frequency, before any note is chosen: it is there to
  // catch the occasional octave-out frame at a pluck's attack transient, and
  // that has to be discarded before it can drag the reading onto another
  // string entirely.
  const hz = medianHz.push(frequency);
  if (!medianHz.filled) return;

  let target;
  let cents;

  if (state.pinned) {
    target = state.pinned;
    cents = centsBetween(hz, target.frequency);
  } else {
    const match = nearestString(hz, state.strings);
    if (!match) return; // Not near any string — another instrument, or noise.
    target = match.string;
    cents = match.cents;
  }

  // Switching strings is a jump, not a drift; carrying the old smoothing state
  // across would make the needle sweep between them.
  if (target.id !== state.active.id) {
    centsSmoother.reset();
    state.active = target;
  }

  state.detectedHz = hz;
  state.smoothedCents = centsSmoother.push(cents);
  state.lastValidAt = performance.now();
}

/* ── Render loop ──────────────────────────────────────────────────────── */

let lastFrameAt = 0;

function render(now) {
  const dt = lastFrameAt ? (now - lastFrameAt) / 1000 : 0;
  lastFrameAt = now;

  const hasSignal = state.running && now - state.lastValidAt < SIGNAL_TIMEOUT_MS;
  const cents = hasSignal ? state.smoothedCents : 0;
  const tuned = hasSignal && Math.abs(cents) <= IN_TUNE_CENTS;

  paintFlags(hasSignal, tuned);
  paintText(hasSignal, cents);
  paintMeter(cents, dt);
  paintStrings(hasSignal, cents, dt);

  requestAnimationFrame(render);
}

function paintFlags(hasSignal, tuned) {
  set('signal', dom.app.dataset, 'signal', String(hasSignal));
  set('tuned', dom.app.dataset, 'tuned', String(tuned));
}

function paintText(hasSignal, cents) {
  const string = state.active;

  // The note is always shown, dimmed when nothing is sounding, so the readout
  // rests on the string it is waiting for and agrees with the Target field
  // instead of contradicting it with a placeholder.
  set('letter', dom.noteLetter, 'textContent', string.note);
  set('octave', dom.noteOctave, 'textContent', String(string.octave));
  set('hz', dom.hz, 'textContent', hasSignal ? formatHz(state.detectedHz) : '—');
  set('cents', dom.cents, 'textContent', hasSignal ? formatCents(cents) : '—');
  set('target', dom.targetHz, 'textContent', formatHz(string.frequency));

  set('guidance', dom.guidance, 'textContent', guidanceFor(hasSignal, cents));

  // The visual meter is aria-hidden, so this is the only reading a screen
  // reader gets. Rounded hard and updated only on change, or it would chatter.
  const announcement = hasSignal
    ? `${string.label}, ${Math.round(Math.abs(cents))} cents ${tuningDirection(cents) === 'in-tune' ? 'in tune' : tuningDirection(cents)}`
    : '';
  set('reading', dom.reading, 'textContent', announcement);
}

function guidanceFor(hasSignal, cents) {
  if (!state.running) return 'Play a string';
  if (!hasSignal) return 'Play a string';

  // In pinned mode a huge deviation means the wrong string is being played,
  // and "tune up 400 cents" is not useful advice.
  if (state.pinned && Math.abs(cents) > WRONG_STRING_CENTS) {
    return `Play the ${state.active.label} string`;
  }

  switch (tuningDirection(cents)) {
    case 'in-tune': return 'In tune';
    case 'flat': return 'Tune up';
    default: return 'Tune down';
  }
}

function paintMeter(cents, dt) {
  // Clamped past the scale ends so the marker parks at the edge instead of
  // flying off when a very wrong note is played.
  const target = clamp(cents, -METER_RANGE_CENTS * 1.15, METER_RANGE_CENTS * 1.15);
  const position = markerSpring.step(target, dt);
  const x = METER.centreX + position * PX_PER_CENT;
  dom.meterMarker.setAttribute('transform', `translate(${x.toFixed(2)} ${METER.midY})`);
}

function paintStrings(hasSignal, cents, dt) {
  const activeId = hasSignal || state.pinned ? state.active.id : null;

  // How far out of tune, as a 0–1 fraction of the meter's range. The power
  // curve keeps small errors visible; linear would make ±5 cents look identical
  // to perfect.
  const error = clamp(Math.abs(cents) / METER_RANGE_CENTS, 0, 1);
  const amplitude = hasSignal ? Math.pow(error, 0.7) * WIRE.maxAmplitude : 0;

  if (!prefersReducedMotion) {
    // Direction of travel encodes sharp versus flat and speed encodes how far
    // off — the same information a strobe tuner's drifting pattern carries.
    // In tune, the wave stops dead and the string draws straight.
    const driftHz = clamp(cents, -METER_RANGE_CENTS, METER_RANGE_CENTS) * 0.09;
    state.wavePhase += driftHz * dt * TAU;
  }

  for (const button of dom.strings.children) {
    const id = button.dataset.id;
    const isActive = id === activeId;
    const wasActive = painted[`active:${id}`];

    if (isActive !== wasActive) {
      button.dataset.active = String(isActive);
      painted[`active:${id}`] = isActive;
      if (!isActive) for (const path of wiresFor(id)) path.setAttribute('d', wirePath(0, 0));
    }

    if (!isActive) continue;

    const tuned = hasSignal && Math.abs(cents) <= IN_TUNE_CENTS;
    set(`tuned:${id}`, button.dataset, 'tuned', String(tuned));

    const d = wirePath(amplitude, state.wavePhase);
    for (const path of wiresFor(id)) path.setAttribute('d', d);
  }
}

/** Write to the DOM only when the value actually changed. */
function set(key, target, property, value) {
  if (painted[key] === value) return;
  painted[key] = value;
  target[property] = value;
}

/* ── Notices ──────────────────────────────────────────────────────────── */

function showNotice(title, body, actionLabel, onAction, diagnostics) {
  dom.noticeTitle.textContent = title;
  dom.noticeBody.textContent = body;

  dom.noticeDiagnostics.textContent = diagnostics ?? '';
  dom.noticeDiagnostics.hidden = !diagnostics;

  if (actionLabel) {
    dom.noticeAction.textContent = actionLabel;
    dom.noticeAction.hidden = false;
    dom.noticeAction.onclick = onAction;
  } else {
    dom.noticeAction.hidden = true;
    dom.noticeAction.onclick = null;
  }

  dom.notice.hidden = false;
  dom.app.dataset.state = 'error';
  setStatus('Stopped');
}

function hideNotice() {
  dom.notice.hidden = true;
  dom.app.dataset.state = state.running ? 'listening' : 'idle';
}

function setStatus(text) {
  set('status', dom.status, 'textContent', text);
}

/* ── Instrument and tuning picker ─────────────────────────────────────── */

function renderPreset() {
  dom.presetLabel.textContent = `${state.instrument.name} · ${state.tuning.name}`;
}

function makeChoice(label, detail, selected, onPick) {
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'choice';
  button.setAttribute('aria-pressed', String(selected));

  const name = document.createElement('span');
  name.textContent = label;
  button.appendChild(name);

  if (detail) {
    const small = document.createElement('small');
    small.textContent = detail;
    button.appendChild(small);
  }

  button.addEventListener('click', onPick);
  return button;
}

function renderChoices() {
  const instruments = document.createDocumentFragment();
  for (const instrument of INSTRUMENTS) {
    instruments.appendChild(
      makeChoice(
        instrument.name,
        `${instrument.tunings.length} tunings`,
        instrument.id === state.instrument.id,
        () => pickInstrument(instrument)
      )
    );
  }
  dom.instrumentChoices.textContent = '';
  dom.instrumentChoices.appendChild(instruments);

  const tunings = document.createDocumentFragment();
  for (const tuning of state.instrument.tunings) {
    tunings.appendChild(
      makeChoice(
        tuning.name,
        tuning.notesText,
        tuning.id === state.tuning.id,
        () => pickTuning(tuning)
      )
    );
  }
  dom.tuningChoices.textContent = '';
  dom.tuningChoices.appendChild(tunings);
}

function applyTuning() {
  state.strings = state.tuning.strings;
  state.pinned = null;
  state.active = state.strings[0];
  medianHz.reset();
  centsSmoother.reset();
  markerSpring.snap(0);
  state.detectedHz = null;
  state.lastValidAt = 0;

  // The rows are rebuilt and every painted value starts over.
  for (const key of Object.keys(painted)) delete painted[key];
  buildStrings();
  syncSelectionUi();
  renderPreset();
}

async function pickInstrument(instrument) {
  if (instrument.id === state.instrument.id) return;
  // A different instrument has a different pitch range, so the worklet is
  // rebuilt; stop first instead of swapping strings under a running detector.
  if (state.running) await stop();
  state.instrument = instrument;
  state.tuning = tuningById(instrument, state.tuningsByInstrument[instrument.id]);
  state.tuningsByInstrument[instrument.id] = state.tuning.id;
  applyTuning();
  saveSelection();
  renderChoices();
}

function pickTuning(tuning) {
  state.tuning = tuning;
  state.tuningsByInstrument[state.instrument.id] = tuning.id;
  applyTuning();
  saveSelection();
  renderChoices();
  closeSheet();
}

function openSheet() {
  renderChoices();
  dom.sheetBackdrop.hidden = false;
  dom.presetBtn.setAttribute('aria-expanded', 'true');
  dom.sheetClose.focus({ preventScroll: true });
}

function closeSheet() {
  if (dom.sheetBackdrop.hidden) return;
  dom.sheetBackdrop.hidden = true;
  dom.presetBtn.setAttribute('aria-expanded', 'false');
  dom.presetBtn.focus({ preventScroll: true });
}

function restoreSelection() {
  let saved;
  try {
    saved = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? 'null');
  } catch {
    return;
  }
  if (!saved || typeof saved !== 'object') return;

  state.tuningsByInstrument =
    saved.tunings && typeof saved.tunings === 'object' ? { ...saved.tunings } : {};
  state.instrument = instrumentById(saved.instrument);
  state.tuning = tuningById(
    state.instrument,
    state.tuningsByInstrument[state.instrument.id] ?? saved.tuning
  );
  state.strings = state.tuning.strings;
  state.active = state.strings[0];
}

function saveSelection() {
  try {
    state.tuningsByInstrument[state.instrument.id] = state.tuning.id;
    localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({
        instrument: state.instrument.id,
        tuning: state.tuning.id,
        tunings: state.tuningsByInstrument,
      })
    );
  } catch {
    // Storage can be blocked; the tuner still works without remembering.
  }
}

/* ── Wiring ───────────────────────────────────────────────────────────── */

dom.presetBtn.addEventListener('click', openSheet);
dom.sheetClose.addEventListener('click', closeSheet);
dom.sheetBackdrop.addEventListener('click', (event) => {
  if (event.target === dom.sheetBackdrop) closeSheet();
});
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && !dom.sheetBackdrop.hidden) closeSheet();
});

dom.powerBtn.addEventListener('click', () => {
  if (state.running) stop();
  else start();
});

dom.autoBtn.addEventListener('click', () => {
  state.pinned = null;
  centsSmoother.reset();
  medianHz.reset();
  syncSelectionUi();
});

// Coming back to the tab after iOS suspended the context needs an explicit
// resume; the wake lock is also dropped on every visibility change.
document.addEventListener('visibilitychange', () => {
  if (document.visibilityState !== 'visible' || !state.running) return;
  requestWakeLock();
  if (audio.context && audio.context.state === 'suspended') onContextStateChange();
});

window.addEventListener('pagehide', () => {
  // Leave nothing holding the microphone open.
  if (state.running) teardown();
});

// Offline support. Registration is deliberately fire-and-forget: a service
// worker is an enhancement, and a failure to register (private browsing, an
// unsupported browser, a blocked scope) must never stop the tuner working.
if ('serviceWorker' in navigator) {
  window.addEventListener('load', () => {
    navigator.serviceWorker.register('./sw.js').catch((error) => {
      console.warn('Tuner: offline support unavailable —', error.message);
    });
  });
}

restoreSelection();
renderPreset();
buildMeter();
buildStrings();
syncSelectionUi();
requestAnimationFrame(render);

// Fail early and specifically rather than at the first tap.
if (typeof AudioWorkletNode === 'undefined') {
  showNotice(
    'This browser can’t run this tuner',
    'This tuner needs AudioWorklet, which this browser doesn’t support. Safari 14.1, Chrome 66, or Firefox 76 and later all work.'
  );
}
