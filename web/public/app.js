import { createOrb } from './orb.js';

/* ── Tiny icon set (stroke icons, 24x24) ─────────────────────────────────── */
const ICONS = {
  wifi: '<path d="M5 12.55a11 11 0 0 1 14.08 0"/><path d="M1.42 9a16 16 0 0 1 21.16 0"/><path d="M8.53 16.11a6 6 0 0 1 6.95 0"/><line x1="12" x2="12.01" y1="20" y2="20"/>',
  'wifi-off': '<path d="M2 2l20 20"/><path d="M8.53 16.11a6 6 0 0 1 6.95 0"/><path d="M5 12.55a11 11 0 0 1 4.08-2.55"/><path d="M1.42 9a16 16 0 0 1 4.2-2.9"/><path d="M10.7 5.05a16 16 0 0 1 11.88 3.95"/><path d="M16.8 11.08a11 11 0 0 1 2.28 1.47"/><line x1="12" x2="12.01" y1="20" y2="20"/>',
  volume2: '<polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/>',
  'volume-x': '<polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><line x1="22" x2="16" y1="9" y2="15"/><line x1="16" x2="22" y1="9" y2="15"/>',
  'panel-left': '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/>',
  'panel-right': '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>',
  info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
  terminal: '<polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/>',
  trash: '<path d="M3 6h18"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/>',
  activity: '<path d="M22 12h-4l-3 9L9 3l-3 9H2"/>',
  mic: '<path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/>',
  'mic-off': '<line x1="2" x2="22" y1="2" y2="22"/><path d="M18.89 13.23A7.12 7.12 0 0 0 19 12v-2"/><path d="M5 10v2a7 7 0 0 0 12 5"/><path d="M15 9.34V5a3 3 0 0 0-5.68-1.33"/><path d="M9 9v3a3 3 0 0 0 5.12 2.12"/><line x1="12" x2="12" y1="19" y2="22"/>',
  square: '<rect width="12" height="12" x="6" y="6" rx="2" fill="currentColor" stroke="none"/>',
  send: '<path d="m22 2-7 20-4-9-9-4Z"/><path d="M22 2 11 13"/>',
  loader: '<path d="M21 12a9 9 0 1 1-6.219-8.56"/>',
  x: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
  'check-circle': '<path d="M22 11.08V12a10 10 0 1 1-5.93-9.14"/><polyline points="22 4 12 14.01 9 11.01"/>',
  'alert-triangle': '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
  globe: '<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>',
  search: '<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>',
  'external-link': '<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>',
  'corner-down-left': '<polyline points="9 10 4 15 9 20"/><path d="M20 4v7a4 4 0 0 1-4 4H4"/>',
  cpu: '<rect width="16" height="16" x="4" y="4" rx="2"/><rect width="6" height="6" x="9" y="9" rx="1"/><path d="M15 2v2"/><path d="M15 20v2"/><path d="M2 15h2"/><path d="M2 9h2"/><path d="M20 15h2"/><path d="M20 9h2"/><path d="M9 2v2"/><path d="M9 20v2"/>',
  'app-window': '<rect x="2" y="4" width="20" height="16" rx="2"/><path d="M10 4v4"/><path d="M2 8h20"/><path d="M6 4v4"/>',
  file: '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/>',
  mail: '<rect width="20" height="16" x="2" y="4" rx="2"/><path d="m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7"/>',
  monitor: '<rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/>',
  key: '<path d="m15.5 7.5 2.3 2.3a1 1 0 0 0 1.4 0l2.1-2.1a1 1 0 0 0 0-1.4L19 4"/><path d="m21 2-9.6 9.6"/><circle cx="7.5" cy="15.5" r="5.5"/>',
  download: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/>',
  smartphone: '<rect width="14" height="20" x="5" y="2" rx="2" ry="2"/><path d="M12 18h.01"/>',
  music: '<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>',
  'skip-back': '<polygon points="19 20 9 12 19 4 19 20"/><line x1="5" x2="5" y1="19" y2="5"/>',
  'skip-forward': '<polygon points="5 4 15 12 5 20 5 4"/><line x1="19" x2="19" y1="5" y2="19"/>',
  play: '<polygon points="6 3 20 12 6 21 6 3" fill="currentColor"/>',
  pause: '<rect x="14" y="4" width="4" height="16" rx="1" fill="currentColor" stroke="none"/><rect x="6" y="4" width="4" height="16" rx="1" fill="currentColor" stroke="none"/>',
};

function icon(name, size = 16, className = '') {
  const inner = ICONS[name] || ICONS.info;
  const cls = className ? ` class="${className}"` : '';
  return `<svg${cls} xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${inner}</svg>`;
}

function hydrateIcons(root = document) {
  root.querySelectorAll('[data-icon]').forEach((el) => {
    const size = Number(el.dataset.size) || 16;
    const tpl = document.createElement('template');
    tpl.innerHTML = icon(el.dataset.icon, size).trim();
    const svg = tpl.content.firstElementChild;
    if (el.className) svg.setAttribute('class', el.className);
    el.replaceWith(svg);
  });
}

/* ── Constants and state ─────────────────────────────────────────────────── */
const STORAGE_MESSAGES = 'jarvis-web-messages-v1';
const STORAGE_VOICE = 'jarvis-web-voice-v1';
const MAX_STORED = 60;
const speechSupported = 'speechSynthesis' in window && typeof SpeechSynthesisUtterance !== 'undefined';
const SpeechRecognitionCtor = window.SpeechRecognition || window.webkitSpeechRecognition || null;

const QUICK_COMMANDS = [
  { label: "What's playing?", command: "What's playing?", title: 'Ask what music is playing in this page' },
  { label: 'Play demo', command: 'Play demo track', title: 'Play a short demo song in this page' },
  { label: 'Skip track', command: 'Skip', title: 'Skip to the next demo track' },
  { label: 'Pause music', command: 'Pause music', title: 'Pause the music in this page' },
  { label: 'Search Google', command: 'Search Google for today top news', title: 'Open Google results for today top news' },
  { label: 'Tell me a joke', command: 'Tell me a joke', title: 'Ask for a quick joke' },
];

const ORB_LABELS = { idle: 'System online', listening: 'Listening', thinking: 'Processing', speaking: 'Speaking' };
const sessionStart = Date.now();

const state = {
  messages: [],
  input: '',
  listening: false,
  orbState: 'idle',
  busy: false,
  interim: '',
  finalTranscript: '',
  recognitionActive: false,
  speechOn: true,
  voicesChecked: false,
  speechIssue: '',
  speechIssueAction: '',
  speakingNow: false,
  lastSpeechText: '',
  health: null,
  online: true,
  leftOpen: false,
  rightOpen: false,
  lastAction: null,
  infoOpen: false,
  installPrompt: null,
  voices: [],
};

let orb = null;
let recognition = null;
let speechState = null;
let speechPrimed = false;
let primingUtter = null;
let speechToken = 0;
let toastTimer = null;
const els = {};

const $ = (id) => document.getElementById(id);

function collectEls() {
  const ids = [
    'linkChip', 'ttsChip', 'voiceBtn', 'voiceState', 'logToggle', 'statusToggle', 'logClose', 'statusClose', 'infoBtn', 'clockTime', 'clockDate',
    'workspace', 'logPanel', 'statusPanel', 'logCount', 'clearLog', 'logList', 'greetingLine', 'channelLabel',
    'orbBackdrop', 'orbShell', 'orbCanvas', 'statePill', 'stateLabel', 'voiceNote', 'stageCaption', 'actionBar', 'quickRow',
    'composer', 'micBtn', 'commandInput', 'sendBtn', 'voiceHint', 'voiceDot', 'voiceSupport', 'statBrain',
    'statVoice', 'statVoiceOut', 'setupBadge', 'brainNoteTitle', 'brainNoteText', 'installHelpBtn', 'footDot',
    'footSession', 'footLlm', 'footVersion', 'toast', 'infoLayer', 'infoScrim', 'infoClose', 'infoCloseBtn',
    'infoBrain', 'infoBrainText', 'infoVoiceIn', 'infoVoiceInText', 'infoVoiceOutKv', 'infoVoiceOutText',
    'infoInstallBtn', 'infoInstallState',
    'musicPanel', 'musicEq', 'musicActive', 'musicIdle', 'musicTitle', 'musicArtist', 'musicPrev', 'musicPlay',
    'musicNext', 'musicStop', 'musicDemo', 'musicProgress', 'musicElapsed', 'musicDuration',
    'gaugeState', 'gaugePct', 'gaugeArc', 'gaugeTicks', 'suitIntegrity', 'gpuRack', 'netDown', 'netUp',
    'netDownVal', 'netUpVal', 'netMem', 'arcPower', 'arcBar', 'thermal', 'thermalBar', 'binState',
    'stripNetTag', 'placeHost', 'placeApps',
  ];
  for (const id of ids) els[id] = $(id);
  els.ghostDowns = [...document.querySelectorAll('.ghost-down')];
  els.ghostUps = [...document.querySelectorAll('.ghost-up')];
}

/* ── Small helpers ───────────────────────────────────────────────────────── */
function timeGreeting() {
  const hour = new Date().getHours();
  if (hour < 5) return 'Good evening';
  if (hour < 12) return 'Good morning';
  if (hour < 18) return 'Good afternoon';
  return 'Good evening';
}

function greetingMessage() {
  return {
    id: 'greeting',
    role: 'assistant',
    greeting: true,
    content: `${timeGreeting()}, sir. All systems are online. How may I help?`,
    created_at: new Date().toISOString(),
  };
}

function formatLogTime(iso) {
  const d = new Date(iso || Date.now());
  if (Number.isNaN(d.getTime())) return '--:--';
  return d.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
}

function safeGet(key) {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function safeSet(key, value) {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Private mode or storage full: chat still works for this visit.
  }
}

function loadMessages() {
  try {
    const parsed = JSON.parse(safeGet(STORAGE_MESSAGES) || '[]');
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((m) => m && (m.role === 'user' || m.role === 'assistant') && typeof m.content === 'string')
      .slice(-MAX_STORED)
      .map((m) => ({
        id: String(m.id || `saved-${Math.random().toString(36).slice(2)}`),
        role: m.role,
        content: m.content.slice(0, 4000),
        created_at: m.created_at || new Date().toISOString(),
        action:
          m.action && typeof m.action.url === 'string' && /^https?:\/\//i.test(m.action.url)
            ? { type: m.action.type === 'open' ? 'open' : 'google', query: String(m.action.query || ''), url: m.action.url, label: String(m.action.label || '') }
            : undefined,
      }));
  } catch {
    return [];
  }
}

function saveMessages() {
  const saved = state.messages.filter((m) => !m.greeting).slice(-MAX_STORED);
  safeSet(STORAGE_MESSAGES, JSON.stringify(saved));
}

/* ── Rendering ───────────────────────────────────────────────────────────── */
function renderLog() {
  if (!els.logList) return;
  els.logList.textContent = '';
  for (const msg of state.messages) els.logList.appendChild(makeLogEntry(msg));
  if (state.listening) els.logList.appendChild(makeLiveEntry());
  if (els.logCount) els.logCount.textContent = String(state.messages.filter((m) => !m.greeting).length);
  els.logList.scrollTop = els.logList.scrollHeight;
}

function makeLogEntry(msg) {
  const wrap = document.createElement('div');
  wrap.className = `log-msg ${msg.role === 'user' ? 'is-user' : 'is-assistant'}${msg.greeting ? ' is-greeting' : ''}`;

  const head = document.createElement('div');
  head.className = 'log-msg-head';
  const role = document.createElement('span');
  role.className = 'log-role';
  role.textContent = msg.role === 'user' ? 'YOU' : 'JARVIS';
  const time = document.createElement('span');
  time.className = 'log-time';
  time.textContent = formatLogTime(msg.created_at);
  head.append(role, time);

  const text = document.createElement('p');
  text.className = 'log-text';
  text.textContent = msg.content;
  wrap.append(head, text);

  if (msg.action && msg.action.url) {
    const link = document.createElement('a');
    link.className = 'log-link';
    link.href = msg.action.url;
    link.target = '_blank';
    link.rel = 'noopener noreferrer';
    link.innerHTML = icon(msg.action.type === 'google' ? 'search' : 'external-link', 11);
    const label = document.createElement('span');
    label.textContent = msg.action.type === 'google' ? 'Open Google results' : `Open ${msg.action.label || 'website'}`;
    link.appendChild(label);
    wrap.appendChild(link);
  }
  return wrap;
}

function makeLiveEntry() {
  const wrap = document.createElement('div');
  wrap.className = 'log-msg is-assistant is-live';
  const head = document.createElement('div');
  head.className = 'log-msg-head';
  const role = document.createElement('span');
  role.className = 'log-role';
  role.textContent = 'JARVIS';
  const time = document.createElement('span');
  time.className = 'log-time is-live';
  time.innerHTML = '<span class="pulse-dot is-small"></span>Listening';
  head.append(role, time);
  const text = document.createElement('p');
  text.className = 'log-text';
  if (state.interim) {
    text.textContent = state.interim;
  } else {
    text.innerHTML = 'Listening<span class="listening-ellipsis"><i>.</i><i>.</i><i>.</i></span><span class="live-caret"></span>';
  }
  wrap.append(head, text);
  return wrap;
}

function renderCaption() {
  if (!els.stageCaption) return;
  let caption;
  if (state.listening) {
    caption = state.interim || 'Listening, sir…';
  } else if (state.busy || state.orbState === 'thinking') {
    caption = 'Working on it, sir…';
  } else {
    let lastAssistant = null;
    for (let i = state.messages.length - 1; i >= 0; i -= 1) {
      const m = state.messages[i];
      if (m.role === 'assistant' && !m.greeting) {
        lastAssistant = m;
        break;
      }
    }
    caption = lastAssistant ? lastAssistant.content : 'Awaiting your command, sir.';
  }
  els.stageCaption.textContent = caption;
  els.stageCaption.classList.toggle('is-interim', state.listening);
  els.stageCaption.classList.toggle('is-long', caption.length > 150);
}

function setOrbState(next) {
  const allowed = ORB_LABELS[next] ? next : 'idle';
  state.orbState = allowed;
  orb?.setState(allowed);
  if (els.orbBackdrop) els.orbBackdrop.className = `orb-backdrop is-${allowed}`;
  if (els.orbShell) els.orbShell.className = `orb-shell is-${allowed}`;
  if (els.statePill) els.statePill.className = `state-pill is-${allowed}`;
  if (els.stateLabel) els.stateLabel.textContent = ORB_LABELS[allowed];
  renderCaption();
  renderVoiceStatus();
  updateComposer();
}

function updateComposer() {
  if (!els.composer) return;
  const listening = state.listening;
  els.composer.classList.toggle('is-listening', listening);
  els.composer.classList.toggle('is-thinking', state.busy || state.orbState === 'thinking');
  els.commandInput.placeholder = listening
    ? 'Listening, sir...'
    : state.busy
      ? 'Processing your request, sir...'
      : 'Type a command, sir...';
  els.sendBtn.disabled = state.input.trim().length === 0 || state.busy;
  els.sendBtn.innerHTML = state.busy ? icon('loader', 17, 'spin') : icon('send', 16);
  els.micBtn.classList.toggle('is-active', listening);
  els.micBtn.disabled = !SpeechRecognitionCtor;
  els.micBtn.innerHTML = icon(listening ? 'square' : SpeechRecognitionCtor ? 'mic' : 'mic-off', listening ? 14 : 17);
  els.micBtn.setAttribute('aria-label', listening ? 'Stop listening' : 'Talk to Jarvis');
  els.micBtn.title = !SpeechRecognitionCtor
    ? 'Voice input needs Chrome or Edge. You can still type.'
    : listening
      ? 'Stop listening'
      : 'Tap to talk. Allow the microphone.';
  els.orbShell.setAttribute('aria-label', listening ? 'Stop listening' : 'Talk to Jarvis');
  els.orbShell.title = listening ? 'Stop listening' : SpeechRecognitionCtor ? 'Tap to talk.' : 'Type your command, sir.';
  els.quickRow?.querySelectorAll('button').forEach((button) => {
    button.disabled = state.busy;
  });
}

function updateListeningUI() {
  updateComposer();
  renderLog();
  renderCaption();
}

function renderActionBar() {
  const bar = els.actionBar;
  if (!bar) return;
  const action = state.lastAction;
  if (!action || !action.url) {
    bar.hidden = true;
    bar.textContent = '';
    return;
  }
  bar.hidden = false;
  bar.textContent = '';

  const iconBox = document.createElement('div');
  iconBox.className = 'action-icon';
  iconBox.innerHTML = icon(action.type === 'google' ? 'globe' : 'external-link', 16);

  const copy = document.createElement('div');
  copy.className = 'action-copy';
  const eyebrow = document.createElement('span');
  eyebrow.className = 'action-eyebrow';
  eyebrow.textContent = action.type === 'google' ? 'Google results' : 'Website';
  const strong = document.createElement('strong');
  strong.textContent = action.type === 'google' ? `"${action.query}"` : action.label || action.url;
  copy.append(eyebrow, strong);

  const actions = document.createElement('div');
  actions.className = 'action-actions';
  const link = document.createElement('a');
  link.className = 'btn primary small';
  link.href = action.url;
  link.target = '_blank';
  link.rel = 'noopener noreferrer';
  link.innerHTML = icon('external-link', 12);
  const linkText = document.createElement('span');
  linkText.textContent = action.type === 'google' ? 'Open Google results' : `Open ${action.label || 'website'}`;
  link.appendChild(linkText);

  const dismiss = document.createElement('button');
  dismiss.type = 'button';
  dismiss.className = 'icon-ghost';
  dismiss.title = 'Dismiss link';
  dismiss.setAttribute('aria-label', 'Dismiss link');
  dismiss.innerHTML = icon('x', 14);
  dismiss.addEventListener('click', () => {
    state.lastAction = null;
    renderActionBar();
  });

  actions.append(link, dismiss);
  bar.append(iconBox, copy, actions);
}

function updateLinkChip() {
  if (!els.linkChip) return;
  const online = state.online;
  els.linkChip.className = `link-chip ${online ? 'is-online' : 'is-offline'}`;
  els.linkChip.title = online ? 'Connected to the web core' : 'Cannot reach the web core';
  els.linkChip.innerHTML = `${icon(online ? 'wifi' : 'wifi-off', 12)}<span class="chip-long">${online ? 'Web core online' : 'Web core offline'}</span><span class="chip-short">${online ? 'Online' : 'Offline'}</span>`;
  if (els.footDot) els.footDot.className = `telemetry-dot${online ? '' : ' is-warn'}`;
  if (els.channelLabel) els.channelLabel.textContent = online ? 'Secure web channel' : 'Web core offline';
  if (els.stripNetTag) {
    els.stripNetTag.textContent = online ? 'LINKED' : 'OFFLINE';
    els.stripNetTag.classList.toggle('is-offline', !online);
  }
}

function renderHealth() {
  const h = state.health;
  const keySet = !!h?.llm?.keySet;
  if (els.statBrain) els.statBrain.textContent = keySet ? 'OpenAI' : 'Built-in';
  if (els.footLlm) els.footLlm.textContent = `LLM ${keySet ? 'OPENAI' : 'BUILTIN'}`;
  if (els.setupBadge) els.setupBadge.textContent = keySet ? 'OpenAI on' : 'Built-in brain';
  if (els.brainNoteTitle) els.brainNoteTitle.textContent = keySet ? 'OpenAI connected' : 'No key needed';
  if (els.brainNoteText) {
    els.brainNoteText.textContent = keySet
      ? 'Open-ended answers use OpenAI on the server. The key never reaches this page.'
      : 'The built-in brain chats, searches Google, and tells the time. For open-ended answers, add OPENAI_API_KEY in Freebuff under Sites, then Secrets.';
  }
  if (els.infoBrainText) {
    els.infoBrainText.textContent = keySet
      ? 'OpenAI is connected on the server. Open-ended answers are on. The key stays on the server and never reaches this page.'
      : 'No OpenAI key is set. The built-in brain chats, searches Google, and tells the time. For open-ended answers, add OPENAI_API_KEY in Freebuff under Sites, then Secrets. Never send a key in chat.';
  }
  els.infoBrain?.classList.toggle('is-warn', !keySet);
  if (els.footVersion && h?.version) els.footVersion.textContent = `v${h.version}`;
}

function updateVoiceUI() {
  if (!els.voiceBtn) return;
  const voiceIn = !!SpeechRecognitionCtor && window.isSecureContext;
  const voiceReady = !!SpeechRecognitionCtor && window.isSecureContext;

  if (els.statVoice) els.statVoice.textContent = !SpeechRecognitionCtor ? 'Type only' : !window.isSecureContext ? 'Needs HTTPS' : 'Ready';
  if (els.statVoiceOut) els.statVoiceOut.textContent = state.speechOn ? (speechSupported ? 'Browser' : 'No voice') : 'Off';
  if (els.voiceDot) els.voiceDot.className = `hint-dot ${voiceReady ? 'is-ok' : 'is-off'}`;
  if (els.voiceSupport) els.voiceSupport.textContent = !SpeechRecognitionCtor ? 'Type-only browser' : !window.isSecureContext ? 'Voice needs HTTPS' : 'Voice ready';
  if (els.voiceHint) {
    els.voiceHint.textContent = !SpeechRecognitionCtor
      ? 'Voice input needs Chrome or Edge. You can still type.'
      : 'Tap the mic or the orb to talk. Allow the microphone.';
  }

  els.voiceBtn.classList.toggle('is-armed', state.speechOn);
  els.voiceBtn.classList.toggle('is-off', !state.speechOn);
  els.voiceBtn.setAttribute('aria-pressed', String(state.speechOn));
  els.voiceBtn.setAttribute('aria-label', state.speechOn ? 'Turn spoken replies off' : 'Turn spoken replies on');
  els.voiceBtn.title = state.speechOn ? 'Spoken replies are on. Tap to turn them off.' : 'Spoken replies are off. Tap to turn them on.';
  if (els.voiceState) els.voiceState.textContent = state.speechOn ? 'ON' : 'OFF';

  if (els.ttsChip) {
    els.ttsChip.className = `tts-chip ${state.speechOn && speechSupported ? 'tone-cyan' : state.speechOn ? 'tone-amber' : 'tone-dim'}`;
    els.ttsChip.title = state.speechOn
      ? speechSupported
        ? 'Spoken replies use your browser voice.'
        : 'This browser has no speech voice.'
      : 'Spoken replies are turned off.';
    els.ttsChip.innerHTML = `${icon(state.speechOn && speechSupported ? 'volume2' : 'volume-x', 12)}<span>${state.speechOn ? (speechSupported ? 'Browser voice' : 'No voice') : 'Voice off'}</span>`;
  }

  if (els.infoVoiceInText) {
    els.infoVoiceInText.textContent = !SpeechRecognitionCtor
      ? 'Voice input is not available in this browser. Open the site in Chrome or Edge to talk. Typing still works.'
      : !window.isSecureContext
        ? 'Voice input needs a secure page. Open this site with an https:// address and allow the microphone.'
        : 'Voice input is ready. Tap the mic or the orb, then allow the microphone. Chrome and Edge on Windows and Chrome on Android work best.';
  }
  els.infoVoiceIn?.classList.toggle('is-warn', !voiceIn);
  if (els.infoVoiceOutText) {
    els.infoVoiceOutText.textContent = !speechSupported
      ? 'This browser has no speech voice, so replies stay on screen. Open the site in Chrome or Edge, or enable text-to-speech on the device.'
      : state.speechOn
        ? state.voicesChecked && !state.voices.length
          ? 'Spoken replies are on, but no speech voice was found yet. On Android open Settings, Accessibility, Text-to-speech and install an English voice. On Windows open Settings, Time and language, Speech and add an English voice. Then reload the page.'
          : 'Spoken replies are on. JARVIS uses your browser voice. Tap the speaker button in the top bar to turn them off.'
        : 'Spoken replies are off. Tap the speaker button in the top bar to turn them on.';
  }
  els.infoVoiceOutKv?.classList.toggle('is-warn', !speechSupported || !state.speechOn);

  renderVoiceStatus();
  updateComposer();
}

function renderClock() {
  const now = new Date();
  const hh = String(now.getHours()).padStart(2, '0');
  const mm = String(now.getMinutes()).padStart(2, '0');
  const ss = String(now.getSeconds()).padStart(2, '0');
  if (els.clockTime) els.clockTime.innerHTML = `${hh}:${mm}<i>:${ss}</i>`;
  if (els.clockDate) {
    els.clockDate.textContent = now
      .toLocaleDateString('en-GB', { day: '2-digit', month: 'short', year: 'numeric' })
      .replace(/,/g, '')
      .toUpperCase();
  }
  if (els.footSession) {
    const total = Math.max(0, Math.floor((Date.now() - sessionStart) / 1000));
    const H = String(Math.floor(total / 3600)).padStart(2, '0');
    const M = String(Math.floor((total % 3600) / 60)).padStart(2, '0');
    const S = String(total % 60).padStart(2, '0');
    els.footSession.textContent = `Session ${H}:${M}:${S}`;
  }
}

function renderQuickCommands() {
  if (!els.quickRow) return;
  els.quickRow.textContent = '';
  for (const item of QUICK_COMMANDS) {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'quick-chip';
    button.title = item.title || item.command;
    button.innerHTML = `${icon('corner-down-left', 10)}<span></span>`;
    button.querySelector('span').textContent = item.label;
    button.addEventListener('click', () => {
      if (state.listening) stopListening();
      sendMessage(item.command, 'quick');
    });
    els.quickRow.appendChild(button);
  }
}

function applyWorkspace() {
  if (!els.workspace) return;
  els.workspace.classList.toggle('left-closed', !state.leftOpen);
  els.workspace.classList.toggle('right-closed', !state.rightOpen);
  els.logToggle?.classList.toggle('is-active', state.leftOpen);
  els.logToggle?.setAttribute('aria-pressed', String(state.leftOpen));
  els.statusToggle?.classList.toggle('is-active', state.rightOpen);
  els.statusToggle?.setAttribute('aria-pressed', String(state.rightOpen));
}

/* Fit the fixed 1600x900 HUD stage to wide screens; narrow screens stack. */
function fitStage() {
  const stage = document.querySelector('.hud-stage');
  if (!stage) return;
  const wide = window.innerWidth > 1100;
  if (wide) {
    const k = Math.min(window.innerWidth / 1600, window.innerHeight / 900);
    stage.style.setProperty('--stage-k', String(k));
  } else {
    stage.style.removeProperty('--stage-k');
  }
  const panel = document.querySelector('.ref-suit');
  const scale = panel?.querySelector('.suit-scale');
  if (!panel || !scale) return;
  if (wide) {
    panel.style.height = '';
    scale.style.transform = '';
    return;
  }
  const k = (panel.clientWidth || 365) / 400;
  scale.style.transform = `scale(${k})`;
  panel.style.height = `${Math.round(594 * k)}px`;
}

function appendMessage(msg) {
  if (!msg || typeof msg.content !== 'string') return;
  const clean = {
    id: String(msg.id || `local-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`),
    role: msg.role === 'user' ? 'user' : 'assistant',
    content: msg.content,
    created_at: msg.created_at || new Date().toISOString(),
    hint: msg.hint || undefined,
  };
  if (msg.action && typeof msg.action.url === 'string') {
    clean.action = {
      type: msg.action.type === 'google' ? 'google' : 'open',
      query: String(msg.action.query || ''),
      url: msg.action.url,
      label: String(msg.action.label || ''),
    };
  }
  state.messages.push(clean);
  saveMessages();
  renderLog();
  renderCaption();
}
/* ── Toast ───────────────────────────────────────────────────────────────── */
function showToast(message, tone = 'info') {
  if (!els.toast) return;
  els.toast.className = `toast tone-${tone}`;
  els.toast.textContent = '';
  const tpl = document.createElement('template');
  tpl.innerHTML = icon(tone === 'error' || tone === 'warn' ? 'alert-triangle' : 'check-circle', 15).trim();
  els.toast.appendChild(tpl.content.firstElementChild);
  const span = document.createElement('span');
  span.textContent = message;
  els.toast.appendChild(span);
  const close = document.createElement('button');
  close.type = 'button';
  close.className = 'toast-close';
  close.setAttribute('aria-label', 'Dismiss notification');
  close.innerHTML = icon('x', 13);
  close.addEventListener('click', () => {
    els.toast.hidden = true;
  });
  els.toast.appendChild(close);
  els.toast.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    els.toast.hidden = true;
  }, 5800);
}

/* ── Speech output (browser voice) ───────────────────────────────────────── */
function speechLang() {
  const nav = String((navigator.languages && navigator.languages[0]) || navigator.language || 'en-US').toLowerCase().replace('_', '-');
  if (/^en-(gb|au|nz|ie|in|za)/.test(nav)) return 'en-GB';
  if (/^en-/.test(nav) || nav === 'en') return 'en-US';
  return 'en-US';
}

function loadVoices() {
  if (!speechSupported) return;
  try {
    const list = window.speechSynthesis.getVoices() || [];
    if (list.length) {
      const changed = list.length !== state.voices.length || list.some((v, i) => v !== state.voices[i]);
      state.voices = list;
      if (changed) state.speechIssue = state.speechIssueAction === 'fix' ? '' : state.speechIssue;
    }
  } catch {
    // Ignore and keep the last list.
  }
  renderVoiceStatus();
}

function pickVoice() {
  if (!state.voices.length) loadVoices();
  const voices = state.voices || [];
  if (!voices.length) return null;
  const target = speechLang().toLowerCase();
  const langOf = (v) => String(v.lang || '').toLowerCase().replace('_', '-');
  const exact = voices.filter((v) => langOf(v) === target);
  const english = voices.filter((v) => /^en(?:-|$)/.test(langOf(v)));
  const pool = exact.length ? exact : english;
  if (!pool.length) return null;
  const preferences = [/daniel/i, /google uk english male/i, /ryan/i, /george/i, /guy/i, /david/i, /mark/i, /thomas/i, /oliver/i, /arthur/i, /male/i, /google us english/i, /google uk english/i, /natural/i];
  for (const re of preferences) {
    const hit = pool.find((v) => re.test(v.name || ''));
    if (hit) return hit;
  }
  return pool[0] || null;
}

function initSpeech() {
  state.voicesChecked = false;
  if (!speechSupported) {
    state.voicesChecked = true;
    renderVoiceStatus();
    return;
  }
  loadVoices();
  const synth = window.speechSynthesis;
  try {
    synth.addEventListener?.('voiceschanged', loadVoices);
  } catch {
    // Ignore.
  }
  try {
    synth.onvoiceschanged = loadVoices;
  } catch {
    // Ignore.
  }
  // Some Android and Windows browsers fill the voice list late without an event.
  [300, 1000, 2500, 5000].forEach((ms) => setTimeout(loadVoices, ms));
  setTimeout(() => {
    if (!state.voices.length) loadVoices();
    state.voicesChecked = true;
    renderVoiceStatus();
  }, 3600);
}

/** Android Chrome unlocks speech on a user tap. Speak a silent line inside the gesture. */
function primeSpeech(force = false) {
  if (!speechSupported || (!state.speechOn && !force)) return;
  if (speechPrimed || speechState) return;
  speechPrimed = true;
  try {
    const synth = window.speechSynthesis;
    const utter = new SpeechSynthesisUtterance(' ');
    utter.volume = 0;
    const voice = pickVoice();
    if (voice) utter.voice = voice;
    utter.lang = voice?.lang || speechLang();
    const clear = () => {
      if (primingUtter === utter) primingUtter = null;
    };
    utter.onend = clear;
    utter.onerror = clear;
    primingUtter = utter;
    try {
      if (synth.paused) synth.resume();
    } catch {
      // Ignore.
    }
    synth.speak(utter);
  } catch {
    primingUtter = null;
    speechPrimed = false;
  }
}

function chunkSpeech(text) {
  const max = 190;
  const sentences = String(text).replace(/\s+/g, ' ').trim().match(/[^.!?…]+[.!?…]+["')]*|[^.!?…]+$/g) || [String(text)];
  const chunks = [];
  let current = '';
  for (const rawSentence of sentences) {
    let piece = rawSentence.trim();
    if (!piece) continue;
    if ((`${current} ${piece}`).trim().length <= max) {
      current = (`${current} ${piece}`).trim();
      continue;
    }
    if (current) chunks.push(current);
    while (piece.length > max) {
      let cut = piece.lastIndexOf(' ', max);
      if (cut < 60) cut = max;
      chunks.push(piece.slice(0, cut).trim());
      piece = piece.slice(cut).trim();
    }
    current = piece;
  }
  if (current) chunks.push(current);
  return chunks.length ? chunks : [String(text).slice(0, max)];
}

function reportSpeechError(code) {
  const hasVoice = state.voices.length > 0;
  let message;
  let action = 'retry';
  if (!hasVoice) {
    message = 'No speech voice found. Check device text-to-speech settings, then tap here.';
    action = 'fix';
  } else if (code === 'not-allowed') {
    message = 'The browser blocked the voice. Tap here to try again.';
  } else if (code === 'audio-busy' || code === 'audio-hardware') {
    message = 'The audio device is busy. Check the volume, then tap here to try again.';
  } else if (code === 'voice-unavailable' || code === 'language-unavailable') {
    message = 'The selected voice is not available. Tap here to retry with the default voice.';
  } else if (code === 'no-start' || code === 'synthesis-unavailable' || code === 'synthesis-failed' || code === 'network') {
    message = 'Voice did not start. Check the media volume, then tap here to try again.';
  } else {
    message = 'Voice failed to start. Check the volume, then tap here to try again.';
  }
  state.speechIssue = message;
  state.speechIssueAction = action;
  state.speechIssueCode = code;
  renderVoiceStatus();
}

function renderVoiceStatus() {
  const note = els.voiceNote;
  if (!note) return;
  let text = '';
  let tone = '';
  let action = '';
  if (!speechSupported) {
    text = 'This browser has no speech voice. Open the site in Chrome or Edge.';
    tone = 'is-error';
    action = 'fix';
  } else if (!state.speechOn) {
    text = 'Voice replies are off. Tap the speaker button to turn them on.';
    tone = 'is-off';
    action = 'enable';
  } else if (state.orbState === 'speaking' || state.speakingNow) {
    text = 'Speaking…';
    tone = 'is-speaking';
  } else if (state.speechIssue) {
    text = state.speechIssue;
    tone = 'is-error';
    action = state.speechIssueAction || 'retry';
  } else if (state.voicesChecked && !state.voices.length) {
    text = 'No speech voice found. Check device text-to-speech settings, or use Chrome.';
    tone = 'is-warn';
    action = 'fix';
  }
  if (!text) {
    note.hidden = true;
    note.textContent = '';
    note.dataset.action = '';
    return;
  }
  note.hidden = false;
  note.className = `voice-note ${tone}`;
  note.textContent = text;
  note.dataset.action = action;
  note.setAttribute('aria-label', text);
}

function handleVoiceNoteClick() {
  const action = els.voiceNote?.dataset.action || '';
  if (action === 'enable') {
    setSpeechOn(true, { announce: true });
    return;
  }
  if (action === 'retry' && state.lastSpeechText) {
    state.speechIssue = '';
    state.speechIssueAction = '';
    speak(state.lastSpeechText);
    return;
  }
  showToast(
    !speechSupported
      ? 'This browser has no speech voice. Open the site in Chrome or Edge.'
      : 'No speech voice was found. On Android open Settings, Accessibility, Text-to-speech and install an English voice. On Windows open Settings, Time and language, Speech and add an English voice. Then reload the page.',
    'warn',
  );
}

function clearSpeechForNewReply() {
  const synth = window.speechSynthesis;
  let hadRealSpeech = false;
  if (speechState) {
    const current = speechState;
    speechState = null;
    hadRealSpeech = true;
    try {
      current.finish();
    } catch {
      // Ignore.
    }
    try {
      synth.cancel();
    } catch {
      // Ignore.
    }
  } else if (!primingUtter) {
    try {
      if (synth.speaking || synth.pending) {
        synth.cancel();
        hadRealSpeech = true;
      }
    } catch {
      // Ignore.
    }
  }
  return hadRealSpeech;
}

function stopSpeaking() {
  speechToken += 1;
  if (speechState) {
    const current = speechState;
    speechState = null;
    try {
      current.finish();
    } catch {
      // Ignore.
    }
    try {
      if (speechSupported) window.speechSynthesis.cancel();
    } catch {
      // Ignore.
    }
  }
  state.speakingNow = false;
  if (state.orbState === 'speaking') setOrbState(state.listening ? 'listening' : 'idle');
  renderVoiceStatus();
}

function setSpeechOn(on, { announce = false } = {}) {
  state.speechOn = !!on;
  safeSet(STORAGE_VOICE, state.speechOn ? 'on' : 'off');
  state.speechIssue = '';
  state.speechIssueAction = '';
  if (!state.speechOn) {
    stopSpeaking();
  } else {
    speechPrimed = false;
    loadVoices();
    // Called from a tap, so priming and the confirmation line are allowed to start.
    primeSpeech(true);
  }
  updateVoiceUI();
  renderVoiceStatus();
  if (announce) showToast(state.speechOn ? 'Spoken replies are on, sir.' : 'Spoken replies are off, sir.', state.speechOn ? 'ok' : 'info');
  if (state.speechOn && announce) speak('Spoken replies are on, sir.');
}

function speak(text) {
  const clean = String(text || '').replace(/\s+/g, ' ').trim();
  if (!clean) return false;
  state.lastSpeechText = clean;
  if (!speechSupported) {
    state.speechIssue = 'This browser has no speech voice. Open the site in Chrome or Edge.';
    state.speechIssueAction = 'fix';
    if (state.orbState === 'speaking' || state.orbState === 'thinking') setOrbState(state.listening ? 'listening' : 'idle');
    renderVoiceStatus();
    return false;
  }
  if (!state.speechOn) {
    if (state.orbState === 'speaking' || state.orbState === 'thinking') setOrbState(state.listening ? 'listening' : 'idle');
    renderVoiceStatus();
    return false;
  }
  const synth = window.speechSynthesis;
  loadVoices();
  if (!state.voices.length) loadVoices();
  state.speechIssue = '';
  state.speechIssueAction = '';
  state.speechIssueCode = '';
  const hadRealSpeech = clearSpeechForNewReply();
  const token = (speechToken += 1);
  let finished = false;
  let started = false;
  let safetyTimer = null;
  let noStartTimer = null;
  let retryTimer = null;

  const clearTimers = () => {
    clearTimeout(safetyTimer);
    clearTimeout(noStartTimer);
    clearTimeout(retryTimer);
  };
  const finish = () => {
    if (finished || token !== speechToken) return;
    finished = true;
    clearTimers();
    if (speechState?.token === token) speechState = null;
    state.speakingNow = false;
    if (state.orbState === 'speaking') setOrbState(state.listening ? 'listening' : 'idle');
    renderVoiceStatus();
  };
  const fail = (code) => {
    if (finished || token !== speechToken) return;
    finished = true;
    clearTimers();
    if (speechState?.token === token) speechState = null;
    state.speakingNow = false;
    if (state.orbState === 'speaking') setOrbState(state.listening ? 'listening' : 'idle');
    reportSpeechError(code || 'unknown');
  };
  speechState = { token, finish };
  const chunks = chunkSpeech(clean);

  const speakChunk = (index, defaultVoiceOnly) => {
    if (finished || token !== speechToken) return;
    if (index >= chunks.length) {
      finish();
      return;
    }
    const voice = defaultVoiceOnly ? null : pickVoice();
    let utter;
    try {
      utter = new SpeechSynthesisUtterance(chunks[index]);
    } catch {
      fail('synthesis-unavailable');
      return;
    }
    if (voice) utter.voice = voice;
    utter.lang = voice?.lang || speechLang();
    utter.rate = 1.0;
    utter.pitch = 0.95;
    utter.volume = 1;
    utter.onstart = () => {
      if (finished || token !== speechToken) return;
      if (!started) {
        started = true;
        clearTimeout(noStartTimer);
        state.speakingNow = true;
        state.speechIssue = '';
        state.speechIssueAction = '';
        if (!state.listening && state.orbState !== 'speaking') setOrbState('speaking');
        renderVoiceStatus();
      }
    };
    utter.onend = () => {
      if (finished || token !== speechToken) return;
      speakChunk(index + 1, defaultVoiceOnly);
    };
    utter.onerror = (event) => {
      if (finished || token !== speechToken) return;
      const code = String(event?.error || 'unknown');
      if (code === 'canceled' || code === 'interrupted') {
        if (started) finish();
        else fail('interrupted');
        return;
      }
      if (!defaultVoiceOnly && voice && (code === 'voice-unavailable' || code === 'language-unavailable')) {
        // Retry once without forcing a voice, so the browser picks its own default.
        try {
          synth.cancel();
        } catch {
          // Ignore.
        }
        retryTimer = setTimeout(() => speakChunk(index, true), 60);
        return;
      }
      fail(code);
    };
    if (!started) {
      clearTimeout(noStartTimer);
      noStartTimer = setTimeout(() => {
        if (finished || token !== speechToken || started) return;
        try {
          if (synth.paused) synth.resume();
        } catch {
          // Ignore.
        }
        noStartTimer = setTimeout(() => {
          if (!finished && token === speechToken && !started) fail('no-start');
        }, 1500);
      }, 1600);
    }
    try {
      if (synth.paused) synth.resume();
      synth.speak(utter);
    } catch {
      fail('synthesis-unavailable');
    }
  };

  setOrbState('speaking');
  state.speakingNow = true;
  renderVoiceStatus();
  safetyTimer = setTimeout(finish, Math.min(180000, 14000 + clean.length * 130));
  if (hadRealSpeech) {
    // Give the engine a moment after cancel() so the new line is not dropped.
    retryTimer = setTimeout(() => speakChunk(0, false), 90);
  } else {
    speakChunk(0, false);
  }
  return true;
}

/* ── Speech input (browser microphone) ───────────────────────────────────── */
function showVoiceError(code) {
  const httpsHint = window.isSecureContext ? '' : ' Voice also needs an https:// address.';
  const messages = {
    'not-allowed': `Microphone is blocked, sir. Allow the microphone for this site in your browser, then tap the mic again.${httpsHint}`,
    'service-not-allowed': `Microphone access is blocked, sir. Allow the microphone for this site, then tap the mic again.${httpsHint}`,
    'audio-capture': 'No microphone was found, sir. Check that a microphone is connected and allowed.',
    network: 'Speech recognition could not reach the speech service, sir. Check your internet connection and try again.',
    'no-speech': 'I did not hear anything, sir. Tap the mic and speak again.',
    'language-not-supported': 'This language is not supported for voice input, sir. Use Chrome or Edge with English.',
    'bad-grammar': 'Voice input failed, sir. Tap the mic and try again.',
  };
  const text = messages[code] || `Voice input stopped, sir.${code ? ` Reason: ${code}.` : ''}`;
  showToast(text, 'warn');
}

function createRecognition() {
  const rec = new SpeechRecognitionCtor();
  const navLang = navigator.language || 'en-GB';
  rec.lang = /^en\b/i.test(navLang) ? navLang : 'en-GB';
  rec.interimResults = true;
  rec.continuous = false;
  rec.maxAlternatives = 1;

  rec.onstart = () => {
    state.recognitionActive = true;
    state.listening = true;
    state.interim = '';
    state.finalTranscript = '';
    setOrbState('listening');
    updateListeningUI();
  };

  rec.onresult = (event) => {
    let interim = '';
    let final = '';
    for (let i = event.resultIndex; i < event.results.length; i += 1) {
      const result = event.results[i];
      const text = result[0]?.transcript || '';
      if (result.isFinal) final += text;
      else interim += text;
    }
    if (interim.trim()) {
      state.interim = interim.trim();
      renderCaption();
      renderLog();
    }
    if (final.trim()) {
      state.finalTranscript = final.trim();
      state.interim = '';
      try {
        rec.stop();
      } catch {
        // Ignore.
      }
    }
  };

  rec.onerror = (event) => {
    const code = event?.error || 'unknown';
    state.recognitionActive = false;
    state.listening = false;
    state.interim = '';
    updateListeningUI();
    if (state.orbState === 'listening') setOrbState('idle');
    if (code === 'aborted') return;
    showVoiceError(code);
  };

  rec.onend = () => {
    state.recognitionActive = false;
    const wasListening = state.listening;
    state.listening = false;
    state.interim = '';
    const text = state.finalTranscript.trim();
    state.finalTranscript = '';
    updateListeningUI();
    if (text) {
      setOrbState('thinking');
      sendMessage(text, 'voice');
    } else if (wasListening || state.orbState === 'listening') {
      setOrbState(state.busy ? 'thinking' : 'idle');
    }
  };

  return rec;
}

function startListening() {
  if (!SpeechRecognitionCtor) {
    showToast('Voice input needs Chrome or Edge, sir. You can still type.', 'warn');
    return;
  }
  if (!window.isSecureContext) {
    showToast('Voice needs a secure page, sir. Open the site with https://, then allow the microphone.', 'warn');
    return;
  }
  if (state.busy) {
    showToast('Still working on the previous request, sir.', 'info');
    return;
  }
  stopSpeaking();
  if (state.recognitionActive || state.listening) {
    stopListening();
    return;
  }
  try {
    if (!recognition) recognition = createRecognition();
    state.finalTranscript = '';
    state.interim = '';
    state.listening = true;
    setOrbState('listening');
    updateListeningUI();
    recognition.start();
  } catch (error) {
    state.listening = false;
    setOrbState('idle');
    updateListeningUI();
    if (error?.name === 'InvalidStateError') {
      try {
        recognition.abort();
      } catch {
        // Ignore.
      }
    }
    showToast('Could not start the microphone, sir. Allow the microphone in your browser and try again.', 'error');
  }
}

function stopListening() {
  if (recognition && state.recognitionActive) {
    try {
      recognition.stop();
    } catch {
      // Ignore.
    }
    return;
  }
  state.listening = false;
  state.interim = '';
  updateListeningUI();
  if (state.orbState === 'listening') setOrbState('idle');
}

function toggleVoiceInput() {
  if (state.orbState === 'speaking' && !state.listening) {
    stopSpeaking();
    return;
  }
  if (state.listening || state.recognitionActive) stopListening();
  else startListening();
}

/* ── Links and actions ───────────────────────────────────────────────────── */
function handleAction(action) {
  state.lastAction = action;
  renderActionBar();
  try {
    const win = window.open(action.url, '_blank');
    if (win) {
      try {
        win.opener = null;
      } catch {
        // Ignore.
      }
    } else {
      showToast(action.type === 'google' ? 'Tap Open Google results to see the tab, sir.' : 'Tap the website button to open the tab, sir.', 'info');
    }
  } catch {
    showToast('Tap the link card to open the tab, sir.', 'info');
  }
}

/* ── Page music player ───────────────────────────────────────────────────── */
const DEMO_TRACKS = [
  { title: 'Arc Reactor Theme', artist: 'Stark Demo · This page', root: 220, step: 0.4, pattern: [0, 3, 7, 12, 10, 7, 3, 7] },
  { title: 'Mark VII Sequence', artist: 'Stark Demo · This page', root: 174.6, step: 0.34, pattern: [0, 5, 7, 12, 15, 12, 7, 5] },
  { title: 'Malibu Night Drive', artist: 'Stark Demo · This page', root: 196, step: 0.44, pattern: [0, 4, 7, 11, 14, 11, 7, 4] },
];
const MEDIA_NONE_REPLY = 'Nothing is playing, sir. The browser cannot see or control music in other apps.';
const media = { demoEl: null, demoUrl: '', variant: 0, lastEl: null };

const MEDIA_INTENTS = [
  ['play_demo', /^(?:play|start|put on)\s+(?:the\s+|a\s+|some\s+)?(?:demo|demo track|demo song|test track|test song|music demo)$|^demo(?: track)?$/],
  ['status', /^(?:what(?:'s| is|s)?\s+(?:playing|this song|the song|the music|on)|what song is this|now playing|current song|current track|which song is (?:this|playing)|what are you playing|what music is (?:this|playing))$/],
  ['next', /^(?:skip|next)(?:\s+(?:this|the))?(?:\s+(?:song|track|one|music))?$|^skip it$/],
  ['previous', /^(?:previous|prev|back)(?:\s+(?:song|track|one))?$|^last song$|^go back a (?:song|track)$/],
  ['pause', /^pause(?:\s+(?:the\s+|this\s+)?(?:music|song|track|audio|it|playback))?$/],
  ['stop', /^stop(?:\s+(?:the\s+|this\s+)?(?:music|song|track|audio|playback|it))?$/],
  ['play', /^(?:resume|unpause|continue)(?:\s+(?:the\s+|this\s+)?(?:music|song|track|audio|it|playback))?$|^play(?:\s+(?:the\s+|this\s+)?(?:music|song|track|audio|playback))?$/],
];

function detectMediaIntent(raw) {
  let text = String(raw || '')
    .toLowerCase()
    .replace(/[\u2019]/g, "'")
    .replace(/[^\w\s'?]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
  text = text
    .replace(/^(?:hey\s+|ok\s+)?jarvis[\s,]+/i, '')
    .replace(/[?.!]+$/g, '')
    .replace(/\bplease\b/g, '')
    .replace(/\s+/g, ' ')
    .trim();
  if (!text) return null;
  for (const [intent, pattern] of MEDIA_INTENTS) {
    if (pattern.test(text)) return intent;
  }
  return null;
}

function makeDemoWav(track) {
  const rate = 22050;
  const passLen = track.step * track.pattern.length;
  const total = passLen * 2;
  const samples = Math.floor(rate * total);
  const buffer = new ArrayBuffer(44 + samples * 2);
  const view = new DataView(buffer);
  const writeStr = (off, str) => {
    for (let i = 0; i < str.length; i += 1) view.setUint8(off + i, str.charCodeAt(i));
  };
  writeStr(0, 'RIFF');
  view.setUint32(4, 36 + samples * 2, true);
  writeStr(8, 'WAVE');
  writeStr(12, 'fmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeStr(36, 'data');
  view.setUint32(40, samples * 2, true);
  for (let i = 0; i < samples; i += 1) {
    const t = i / rate;
    const pass = Math.floor(t / passLen);
    const local = t - pass * passLen;
    const noteIdx = Math.min(track.pattern.length - 1, Math.floor(local / track.step));
    const inNote = local - noteIdx * track.step;
    const semi = track.pattern[noteIdx] + (pass === 1 && noteIdx % 2 === 1 ? 12 : 0);
    const freq = track.root * Math.pow(2, semi / 12);
    const env = Math.min(1, inNote / 0.015) * Math.exp(-inNote * 3.4);
    const bassEnv = Math.min(1, inNote / 0.03) * Math.exp(-inNote * 2.2);
    const lead = (0.56 * Math.sin(2 * Math.PI * freq * t) + 0.18 * Math.sin(2 * Math.PI * freq * 2 * t)) * env;
    const bass = 0.22 * bassEnv * Math.sin(2 * Math.PI * (track.root / 2) * t);
    const fade = Math.min(1, t / 0.08, (total - t) / 0.12);
    const val = Math.max(-1, Math.min(1, (lead + bass) * 0.62 * fade));
    view.setInt16(44 + i * 2, Math.max(-32767, Math.min(32767, Math.round(val * 32767))), true);
  }
  return new Blob([buffer], { type: 'audio/wav' });
}

function activePageAudio() {
  const candidates = [];
  if (media.demoEl) candidates.push(media.demoEl);
  document.querySelectorAll('audio, video').forEach((el) => {
    if (el !== media.demoEl) candidates.push(el);
  });
  if (!candidates.length) return null;
  const playing = candidates.find((el) => !el.paused && !el.ended);
  if (playing) {
    media.lastEl = playing;
    return playing;
  }
  const last = media.lastEl;
  if (last && candidates.includes(last) && last.currentTime > 0.05 && !last.ended) return last;
  return null;
}

function pageTrackInfo(el) {
  if (!el) return null;
  const isDemo = el === media.demoEl;
  const demo = isDemo ? DEMO_TRACKS[media.variant] : null;
  const durationMs = Number.isFinite(el.duration) && el.duration > 0 ? el.duration * 1000 : 0;
  return {
    active: true,
    playing: !el.paused && !el.ended,
    title: el.dataset.trackTitle || el.getAttribute('title') || (demo ? demo.title : 'Page audio'),
    artist: el.dataset.trackArtist || (demo ? demo.artist : 'Audio in this page'),
    source: isDemo ? 'Demo · this page' : 'Page audio',
    positionMs: (el.currentTime || 0) * 1000,
    durationMs,
  };
}

function loadDemoVariant(index, autoplay = true) {
  media.variant = (index + DEMO_TRACKS.length) % DEMO_TRACKS.length;
  const track = DEMO_TRACKS[media.variant];
  if (media.demoEl) {
    try {
      media.demoEl.pause();
    } catch {
      // Ignore.
    }
    media.demoEl = null;
  }
  if (media.demoUrl) {
    URL.revokeObjectURL(media.demoUrl);
    media.demoUrl = '';
  }
  const url = URL.createObjectURL(makeDemoWav(track));
  media.demoUrl = url;
  const el = new Audio(url);
  el.loop = true;
  el.preload = 'auto';
  el.dataset.demo = '1';
  el.dataset.trackTitle = track.title;
  el.dataset.trackArtist = track.artist;
  ['play', 'pause', 'ended', 'loadedmetadata', 'durationchange'].forEach((ev) => {
    el.addEventListener(ev, () => {
      if (ev === 'play') media.lastEl = el;
      renderMusic();
    });
  });
  media.demoEl = el;
  media.lastEl = el;
  if (autoplay) {
    const played = el.play();
    if (played && typeof played.catch === 'function') {
      played.catch(() => {
        showToast('Tap Play demo to allow audio, sir.', 'warn');
        renderMusic();
      });
    }
  }
  renderMusic();
  return el;
}

function formatMediaTime(ms) {
  const total = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, '0')}`;
}

let musicSignature = '';
function renderMusic() {
  if (!els.musicPanel) return;
  const el = activePageAudio();
  const info = pageTrackInfo(el);
  const signature = info ? `${info.title}|${info.artist}|${info.playing}` : 'idle';
  if (signature !== musicSignature) {
    musicSignature = signature;
    els.musicPanel.classList.toggle('is-playing', !!info?.playing);
    els.musicActive.hidden = !info;
    els.musicIdle.hidden = !!info;
    if (info) {
      els.musicTitle.textContent = info.title;
      els.musicArtist.textContent = info.artist;
      els.musicPlay.innerHTML = icon(info.playing ? 'pause' : 'play', 14);
      els.musicPlay.title = info.playing ? 'Pause music' : 'Play music';
      els.musicPlay.setAttribute('aria-label', info.playing ? 'Pause music' : 'Play music');
    }
    if (els.binState) els.binState.textContent = info?.playing ? 'AUDIO ACTIVE' : 'STANDBY';
  }
  if (!info) return;
  const pct = info.durationMs ? Math.min(100, (info.positionMs / info.durationMs) * 100) : 0;
  els.musicProgress.style.width = `${pct.toFixed(2)}%`;
  els.musicElapsed.textContent = formatMediaTime(info.positionMs);
  els.musicDuration.textContent = info.durationMs ? formatMediaTime(info.durationMs) : 'LIVE';
}

function pageMediaCommand(intent) {
  const el = activePageAudio();
  const info = pageTrackInfo(el);
  if (intent === 'play_demo') {
    loadDemoVariant(media.variant, true);
    return { reply: 'Playing a demo track in this page, sir. Say skip, pause, or stop the music.', toast: 'Playing demo track' };
  }
  if (intent === 'status') {
    if (!info) return { reply: MEDIA_NONE_REPLY, toast: '' };
    return { reply: `Now playing: ${info.title} by ${info.artist}, sir.`, toast: '' };
  }
  if (!info || !el) return { reply: MEDIA_NONE_REPLY, toast: '' };
  if (intent === 'play') {
    if (el.paused) {
      const played = el.play();
      if (played && typeof played.catch === 'function') played.catch(() => {});
      renderMusic();
      return { reply: 'Music playing again, sir.', toast: 'Music playing' };
    }
    return { reply: 'The music is already playing, sir.', toast: '' };
  }
  if (intent === 'pause') {
    if (!el.paused) {
      el.pause();
      renderMusic();
      return { reply: 'Music paused, sir.', toast: 'Music paused' };
    }
    return { reply: 'The music is already paused, sir.', toast: '' };
  }
  if (intent === 'stop') {
    el.pause();
    el.currentTime = 0;
    renderMusic();
    return { reply: 'Music stopped, sir.', toast: 'Music stopped' };
  }
  if (intent === 'next' || intent === 'previous') {
    if (el === media.demoEl) {
      loadDemoVariant(media.variant + (intent === 'next' ? 1 : -1), true);
      return {
        reply: `${intent === 'next' ? 'Skipping ahead' : 'Going back'}, sir. Now playing: ${DEMO_TRACKS[media.variant].title}.`,
        toast: intent === 'next' ? 'Next track' : 'Previous track',
      };
    }
    return { reply: `I can't ${intent === 'next' ? 'skip' : 'go back on'} this page audio, sir. It has no track list.`, toast: '' };
  }
  return { reply: MEDIA_NONE_REPLY, toast: '' };
}

function bindPageAudio() {
  ['play', 'pause', 'ended', 'loadedmetadata', 'durationchange'].forEach((ev) => {
    document.addEventListener(
      ev,
      (event) => {
        const el = event.target;
        if (!(el instanceof HTMLMediaElement)) return;
        if (ev === 'play' && el !== media.demoEl) media.lastEl = el;
        renderMusic();
      },
      true,
    );
  });
  els.musicDemo?.addEventListener('click', () => {
    loadDemoVariant(media.variant, true);
    showToast('Playing a demo track in this page, sir.', 'ok');
  });
  els.musicPrev?.addEventListener('click', () => {
    loadDemoVariant(media.variant - 1, true);
    showToast('Previous track, sir.', 'ok');
  });
  els.musicNext?.addEventListener('click', () => {
    loadDemoVariant(media.variant + 1, true);
    showToast('Next track, sir.', 'ok');
  });
  els.musicPlay?.addEventListener('click', () => {
    const el = activePageAudio();
    if (!el) return;
    if (el.paused) {
      const played = el.play();
      if (played && typeof played.catch === 'function') played.catch(() => {});
    } else {
      el.pause();
    }
    renderMusic();
  });
  els.musicStop?.addEventListener('click', () => {
    const el = activePageAudio();
    if (!el) return;
    el.pause();
    el.currentTime = 0;
    renderMusic();
    showToast('Music stopped, sir.', 'ok');
  });
}

/* ── Diagnostic panels (Stark HUD) ───────────────────────────────────────── */
const telemetry = { cores: 1, gpus: [], netDown: [], netUp: [], tick: 0, netBase: 0 };

function stripPoints(values, maxValue) {
  return values
    .map((value, i) => `${((i / (values.length - 1)) * 100).toFixed(1)},${(25 - Math.min(1, value / maxValue) * 22).toFixed(1)}`)
    .join(' ');
}

function areaPoints(values, maxValue) {
  return `0,26 ${stripPoints(values, maxValue)} 100,26`;
}

function buildTelemetry() {
  const cores = Number(navigator.hardwareConcurrency) || 8;
  telemetry.cores = Math.max(4, Math.min(16, cores));
  if (els.netMem) els.netMem.textContent = `${telemetry.cores} LOGICAL`;
  if (els.placeApps) els.placeApps.textContent = `${telemetry.cores} CORES`;
  if (els.placeHost) els.placeHost.textContent = (navigator.platform || 'BROWSER').toUpperCase().slice(0, 16);

  const ns = 'http://www.w3.org/2000/svg';
  if (els.gaugeTicks) {
    els.gaugeTicks.textContent = '';
    for (let i = 0; i < 40; i += 1) {
      const angle = (i / 40) * Math.PI * 2;
      const major = i % 5 === 0;
      const r1 = major ? 61 : 64;
      const r2 = 68;
      const line = document.createElementNS(ns, 'line');
      line.setAttribute('x1', (68 + Math.cos(angle) * r1).toFixed(2));
      line.setAttribute('y1', (68 + Math.sin(angle) * r1).toFixed(2));
      line.setAttribute('x2', (68 + Math.cos(angle) * r2).toFixed(2));
      line.setAttribute('y2', (68 + Math.sin(angle) * r2).toFixed(2));
      line.setAttribute('class', major ? 'rg-tick is-major' : 'rg-tick');
      els.gaugeTicks.appendChild(line);
    }
  }

  if (els.gpuRack) {
    els.gpuRack.textContent = '';
    telemetry.gpus = [];
    for (let i = 0; i < 9; i += 1) {
      const box = document.createElement('div');
      box.className = 'gpu-box';
      const name = `CPU ${String(i + 1).padStart(2, '0')}`;
      const seed = (i * 37 + 19) % 53;
      const load = 22 + seed + (i % 3) * 6;
      const points = [];
      for (let p = 0; p < 26; p += 1) {
        const wave = Math.sin(p * 1.7 + i * 1.3) * 20 + Math.cos(p * 0.6 + i) * 10;
        points.push(Math.max(6, Math.min(96, 46 + wave + (p % 5 === 0 ? 22 : 0) - (i % 4) * 6)));
      }
      box.innerHTML = `
        <div class="gpu-main">
          <span class="gpu-name">${name}<i>LIVE</i></span>
          <svg class="gpu-chart" viewBox="0 0 100 26" preserveAspectRatio="none" aria-hidden="true"><polygon class="gpu-area" points=""/><polyline class="gpu-line" points=""/></svg>
        </div>
        <div class="gpu-stats">
          <span class="gpu-stat"><small>USAGE</small><b class="gpu-pct">0%</b></span>
          <span class="gpu-stat"><small>TEMP</small><b class="gpu-temp">0°C</b></span>
        </div>`;
      els.gpuRack.appendChild(box);
      const gpu = {
        box,
        points,
        base: (((load % 70) + 15) | 0),
        line: box.querySelector('.gpu-line'),
        area: box.querySelector('.gpu-area'),
        pct: box.querySelector('.gpu-pct'),
        temp: box.querySelector('.gpu-temp'),
      };
      telemetry.gpus.push(gpu);
      gpu.line.setAttribute('points', stripPoints(gpu.points, 100));
      gpu.area.setAttribute('points', areaPoints(gpu.points, 100));
      gpu.pct.textContent = `${Math.round(load)}%`;
      gpu.temp.textContent = `${Math.round(52 + load * 0.22)}°C`;
    }
  }

  telemetry.netDown = Array.from({ length: 26 }, (_, i) => 22 + Math.sin(i * 0.55) * 12 + Math.sin(i * 0.21) * 8 + (i % 7 === 0 ? 10 : 0));
  telemetry.netUp = Array.from({ length: 26 }, (_, i) => 8 + Math.cos(i * 0.5) * 5 + (i % 5 === 0 ? 6 : 0));
  if (els.netDown) els.netDown.setAttribute('points', stripPoints(telemetry.netDown, 90));
  if (els.netUp) els.netUp.setAttribute('points', stripPoints(telemetry.netUp, 90));

  telemetry.ghosts = [];
  els.ghostDowns?.forEach((line, idx) => {
    const values = Array.from({ length: 26 }, (_, i) => 30 + Math.sin(i * 0.62 + idx * 2) * 20 + Math.sin(i * 0.23 + idx) * 12 + (i % 6 === idx ? 16 : 0));
    const ghost = { line, values, max: 90, idx, kind: 'down' };
    line.setAttribute('points', stripPoints(values, 90));
    telemetry.ghosts.push(ghost);
  });
  els.ghostUps?.forEach((line, idx) => {
    const values = Array.from({ length: 26 }, (_, i) => 12 + Math.cos(i * 0.7 + idx) * 8 + (i % 4 === idx ? 9 : 0));
    const ghost = { line, values, max: 60, idx, kind: 'up' };
    line.setAttribute('points', stripPoints(values, 60));
    telemetry.ghosts.push(ghost);
  });
}

function telemetryTick() {
  telemetry.tick += 1;
  const t = telemetry.tick;
  const phase = t * 0.45;

  const load = 62 + Math.round(Math.sin(t * 0.33) * 14 + Math.sin(t * 0.11) * 6);
  const clamped = Math.max(38, Math.min(94, load));
  if (els.gaugePct) els.gaugePct.textContent = `${clamped}%`;
  if (els.gaugeArc) els.gaugeArc.setAttribute('stroke-dasharray', `${((clamped / 100) * 339.3).toFixed(1)} 339.3`);
  if (els.gaugeState) els.gaugeState.textContent = state.online ? 'RUNNING' : 'STANDBY';
  if (els.suitIntegrity) els.suitIntegrity.textContent = `${95 + (t % 3)}%`;

  for (let i = 0; i < telemetry.gpus.length; i += 1) {
    const gpu = telemetry.gpus[i];
    gpu.points.shift();
    const wobble = Math.sin(phase * 1.6 + i * 1.2) * 19 + Math.cos(phase * 0.9 + i) * 10;
    gpu.points.push(Math.max(6, Math.min(96, 46 + wobble + (gpu.base - 48) + (telemetry.tick % 5 === i % 5 ? 20 : 0))));
    gpu.line.setAttribute('points', stripPoints(gpu.points, 100));
    gpu.area.setAttribute('points', areaPoints(gpu.points, 100));
    const level = Math.max(6, Math.min(98, Math.round(gpu.base + Math.sin(phase * 1.3 + i) * 7)));
    gpu.box.classList.toggle('is-hot', level > 74);
    gpu.pct.textContent = `${level}%`;
    gpu.temp.textContent = `${Math.round(50 + level * 0.24)}°C`;
  }

  for (const ghost of telemetry.ghosts || []) {
    ghost.values.shift();
    const seq = ghost.kind === 'down'
      ? 30 + Math.sin(phase * 1.25 + ghost.idx * 2) * 19 + Math.sin(phase * 0.42 + ghost.idx) * 12 + (t % 6 === ghost.idx ? 18 : 0)
      : 12 + Math.cos(phase * 1.05 + ghost.idx) * 7 + (t % 4 === ghost.idx ? 10 : 0);
    ghost.values.push(Math.max(2, seq));
    ghost.line.setAttribute('points', stripPoints(ghost.values, ghost.max));
  }

  telemetry.netDown.shift();
  telemetry.netDown.push(26 + Math.sin(phase * 1.1) * 14 + Math.sin(phase * 0.4) * 10 + (t % 6 === 0 ? 16 : 0));
  telemetry.netUp.shift();
  telemetry.netUp.push(9 + Math.cos(phase * 0.9) * 5 + (t % 4 === 0 ? 7 : 0));
  if (els.netDown) els.netDown.setAttribute('points', stripPoints(telemetry.netDown, 90));
  if (els.netUp) els.netUp.setAttribute('points', stripPoints(telemetry.netUp, 90));
  const downNow = telemetry.netDown[telemetry.netDown.length - 1];
  const upNow = telemetry.netUp[telemetry.netUp.length - 1];
  if (els.netDownVal) els.netDownVal.textContent = `${Math.max(0, Math.round(downNow)).toString().padStart(2, '0')} KB/S`;
  if (els.netUpVal) els.netUpVal.textContent = `${Math.max(0, Math.round(upNow)).toString().padStart(2, '0')} KB/S`;

  const arc = Math.max(40, Math.min(96, 86 + Math.round(Math.sin(t * 0.5) * 8)));
  const thermal = Math.max(30, Math.min(90, 58 + Math.round(Math.sin(t * 0.37 + 1) * 12)));
  if (els.arcPower) els.arcPower.textContent = `${arc}%`;
  if (els.arcBar) els.arcBar.style.width = `${arc}%`;
  if (els.thermal) els.thermal.textContent = `${thermal}%`;
  if (els.thermalBar) els.thermalBar.style.width = `${thermal}%`;
}

/* ── Chat ────────────────────────────────────────────────────────────────── */
function looksLikeSecret(message) {
  if (/^(?:sk-[A-Za-z0-9_-]{16,}|sk-proj-[A-Za-z0-9_-]{10,}|AIza[0-9A-Za-z_-]{20,}|gsk_[A-Za-z0-9]{20,}|hf_[A-Za-z0-9]{20,})/.test(message)) return true;
  return /^(?:api[ _-]?key|key|token|secret)\s*[:=]\s*\S{8,}/i.test(message);
}

async function sendMessage(raw, source = 'text') {
  const message = String(raw || '').replace(/\s+/g, ' ').trim().slice(0, 2000);
  if (!message) return;
  if (state.busy) {
    showToast('Still working on the previous request, sir.', 'info');
    return;
  }

  if (state.orbState === 'speaking' && /^(?:stop|stop talking|be quiet|quiet|shut up|silence|enough)[.!]?$/i.test(message)) {
    stopSpeaking();
    showToast('Voice stopped, sir.', 'info');
    return;
  }

  const mediaIntent = detectMediaIntent(message);
  if (mediaIntent) {
    stopSpeaking();
    if (state.lastAction) {
      state.lastAction = null;
      renderActionBar();
    }
    state.input = '';
    if (els.commandInput) els.commandInput.value = '';
    appendMessage({ id: `local-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`, role: 'user', content: message, source, created_at: new Date().toISOString() });
    const outcome = pageMediaCommand(mediaIntent);
    const reply = { role: 'assistant', content: outcome.reply, hint: 'media', created_at: new Date().toISOString() };
    appendMessage(reply);
    if (outcome.toast) showToast(outcome.toast, 'ok');
    renderMusic();
    if (state.speechOn) {
      if (!speak(reply.content)) setOrbState('idle');
    } else setOrbState('idle');
    return;
  }

  if (looksLikeSecret(message)) {
    appendMessage({
      role: 'assistant',
      content: 'Do not send keys in chat, sir. Add OPENAI_API_KEY in Freebuff under Sites, then Secrets. The server keeps it, and it never goes in the page.',
      hint: 'secret',
    });
    showToast('Keys go in site secrets, never in chat.', 'warn');
    return;
  }

  stopSpeaking();
  if (state.lastAction) {
    state.lastAction = null;
    renderActionBar();
  }
  state.busy = true;
  state.input = '';
  if (els.commandInput) els.commandInput.value = '';
  state.interim = '';
  setOrbState('thinking');
  updateComposer();

  const localId = `local-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
  appendMessage({ id: localId, role: 'user', content: message, source, created_at: new Date().toISOString() });
  const history = state.messages
    .filter((m) => !m.greeting && m.id !== localId && (m.role === 'user' || m.role === 'assistant'))
    .slice(-12)
    .map((m) => ({ role: m.role, content: m.content }));

  try {
    const response = await fetch('/api/chat', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        message,
        source,
        history,
        client: {
          offsetMinutes: new Date().getTimezoneOffset(),
          timeZone: (() => {
            try {
              return Intl.DateTimeFormat().resolvedOptions().timeZone || '';
            } catch {
              return '';
            }
          })(),
        },
      }),
    });
    let data = null;
    try {
      data = await response.json();
    } catch {
      // Handled below.
    }
    if (!response.ok) throw new Error(data?.error || `The web core did not answer (${response.status}).`);
    const reply = data?.message;
    if (!reply || typeof reply.content !== 'string') throw new Error('The web core sent an empty reply.');

    state.online = true;
    updateLinkChip();
    if (data.warning) showToast(data.warning, 'warn');
    appendMessage(reply);
    state.busy = false;
    updateComposer();
    if (reply.action) handleAction(reply.action);
    else if (state.lastAction) {
      state.lastAction = null;
      renderActionBar();
    }
    if (state.speechOn) {
      if (!speak(reply.content)) setOrbState('idle');
    } else setOrbState('idle');
  } catch (error) {
    state.online = false;
    state.busy = false;
    updateLinkChip();
    appendMessage({
      role: 'assistant',
      content: "I couldn't reach the web core, sir. Check your connection and try again.",
    });
    showToast(error?.message || 'The web core did not answer, sir.', 'error');
    if (state.orbState === 'thinking') setOrbState('idle');
  }
}

/* ── Setup / install drawer ──────────────────────────────────────────────── */
function updateInstallUI() {
  if (els.infoInstallBtn) els.infoInstallBtn.hidden = !state.installPrompt;
  if (els.infoInstallState) {
    els.infoInstallState.textContent = state.installPrompt
      ? 'Click Install JARVIS to add it as an app now.'
      : 'If the install button is not shown, use the browser menu steps above.';
  }
}

function openInfo() {
  state.infoOpen = true;
  if (els.infoLayer) els.infoLayer.hidden = false;
  renderHealth();
  updateVoiceUI();
  updateInstallUI();
}

function closeInfo() {
  state.infoOpen = false;
  if (els.infoLayer) els.infoLayer.hidden = true;
}

async function promptInstall() {
  const prompt = state.installPrompt;
  if (!prompt) return;
  state.installPrompt = null;
  updateInstallUI();
  try {
    prompt.prompt();
    await prompt.userChoice;
  } catch {
    // Ignore.
  }
}

/* ── Health and service worker ───────────────────────────────────────────── */
async function loadHealth() {
  try {
    const response = await fetch('/api/health', { headers: { Accept: 'application/json' } });
    if (!response.ok) throw new Error('bad response');
    state.health = await response.json();
    state.online = true;
  } catch {
    state.online = false;
  }
  updateLinkChip();
  renderHealth();
}

function registerServiceWorker() {
  if (!('serviceWorker' in navigator)) return;
  window.addEventListener('load', () => {
    navigator.serviceWorker.register('/sw.js').catch(() => {
      // The app still works without the offline shell.
    });
  });
}

/* ── Events and startup ──────────────────────────────────────────────────── */
function bindEvents() {
  els.composer?.addEventListener('submit', (event) => {
    event.preventDefault();
    const text = els.commandInput.value.trim();
    if (!text || state.busy) return;
    if (state.listening) stopListening();
    sendMessage(text, 'text');
  });

  els.commandInput?.addEventListener('input', (event) => {
    state.input = event.target.value;
    updateComposer();
  });

  els.micBtn?.addEventListener('click', toggleVoiceInput);
  els.orbShell?.addEventListener('click', toggleVoiceInput);

  els.voiceBtn?.addEventListener('click', () => {
    setSpeechOn(!state.speechOn, { announce: true });
  });
  els.voiceNote?.addEventListener('click', handleVoiceNoteClick);

  // Unlock browser speech on the first tap or key press (Android Chrome needs this).
  document.addEventListener('pointerdown', () => primeSpeech(), { capture: true, passive: true });
  document.addEventListener('keydown', (event) => {
    if (event.key === 'Enter' || event.key === ' ') primeSpeech();
  }, { capture: true });

  els.logToggle?.addEventListener('click', () => {
    state.leftOpen = !state.leftOpen;
    if (state.leftOpen && window.innerWidth <= 1100) state.rightOpen = false;
    applyWorkspace();
  });

  els.statusToggle?.addEventListener('click', () => {
    state.rightOpen = !state.rightOpen;
    if (state.rightOpen && window.innerWidth <= 1100) state.leftOpen = false;
    applyWorkspace();
  });

  els.logClose?.addEventListener('click', () => {
    state.leftOpen = false;
    applyWorkspace();
  });

  els.statusClose?.addEventListener('click', () => {
    state.rightOpen = false;
    applyWorkspace();
  });

  window.addEventListener('resize', fitStage);
  window.addEventListener('orientationchange', fitStage);

  els.infoBtn?.addEventListener('click', openInfo);
  els.installHelpBtn?.addEventListener('click', openInfo);
  els.infoClose?.addEventListener('click', closeInfo);
  els.infoCloseBtn?.addEventListener('click', closeInfo);
  els.infoScrim?.addEventListener('click', closeInfo);
  els.infoInstallBtn?.addEventListener('click', promptInstall);

  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      if (state.infoOpen) closeInfo();
      else if (window.innerWidth <= 1100 && (state.leftOpen || state.rightOpen)) {
        state.leftOpen = false;
        state.rightOpen = false;
        applyWorkspace();
      }
    }
  });

  bindPageAudio();

  els.clearLog?.addEventListener('click', () => {
    state.messages = [greetingMessage()];
    saveMessages();
    state.lastAction = null;
    renderLog();
    renderCaption();
    renderActionBar();
    showToast('Command log cleared, sir.', 'info');
  });

  window.addEventListener('beforeinstallprompt', (event) => {
    event.preventDefault();
    state.installPrompt = event;
    updateInstallUI();
  });

  window.addEventListener('appinstalled', () => {
    state.installPrompt = null;
    updateInstallUI();
    showToast('J.A.R.V.I.S. was added as an app, sir.', 'ok');
  });

  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible' && state.online === false) loadHealth();
  });
}

function init() {
  collectEls();
  hydrateIcons();
  fitStage();

  state.speechOn = safeGet(STORAGE_VOICE) !== 'off';
  state.messages = [greetingMessage(), ...loadMessages()];
  const lastStored = [...state.messages].reverse().find((m) => !m.greeting);
  state.lastAction = lastStored?.action || null;

  if (els.orbCanvas) orb = createOrb(els.orbCanvas);
  initSpeech();

  els.greetingLine.textContent = `${timeGreeting()}, SIR`.toUpperCase();
  bindEvents();
  renderQuickCommands();
  applyWorkspace();
  updateLinkChip();
  updateVoiceUI();
  setOrbState('idle');
  updateListeningUI();
  renderActionBar();
  renderHealth();
  renderClock();
  setInterval(renderClock, 1000);
  buildTelemetry();
  telemetryTick();
  setInterval(telemetryTick, 1100);
  renderMusic();
  setInterval(renderMusic, 300);
  loadHealth();
  registerServiceWorker();
}

init();
