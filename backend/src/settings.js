import { getStoredJson, setStoredJson, replaceCustomApps } from './db.js';
import { broadcast } from './events.js';

const STORE_KEY = 'app_settings';

const bool = (value, fallback) => (typeof value === 'boolean' ? value : fallback);
const str = (value, fallback = '', max = 600) =>
  typeof value === 'string' ? value.trim().slice(0, max) : fallback;
const clampInt = (value, fallback, min, max) => {
  const n = Number(value);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(max, Math.max(min, Math.round(n)));
};

function envEmailDefaults() {
  return {
    name: str(process.env.EMAIL_NAME, '', 80),
    address: str(process.env.EMAIL_ADDRESS, '', 160),
    imapHost: str(process.env.EMAIL_IMAP_HOST, '', 160),
    imapPort: clampInt(process.env.EMAIL_IMAP_PORT, 993, 1, 65535),
    imapSecure: process.env.EMAIL_IMAP_SECURE !== 'false',
    smtpHost: str(process.env.EMAIL_SMTP_HOST, '', 160),
    smtpPort: clampInt(process.env.EMAIL_SMTP_PORT, 465, 1, 65535),
    smtpSecure: process.env.EMAIL_SMTP_SECURE !== 'false',
    username: str(process.env.EMAIL_USERNAME, '', 160),
    password: str(process.env.EMAIL_PASSWORD, '', 400),
  };
}

function defaults() {
  const envEmail = envEmailDefaults();
  return {
    ttsEnabled: process.env.TTS_ENABLED !== 'false',
    fishVoiceId: str(process.env.FISH_VOICE_ID, '41f0953d7a6b4c078445c7e65d620eeb', 120),
    fishModel: str(process.env.FISH_MODEL, 's3-pro-free', 60),
    wakeWord: 'Jarvis',
    wakeEnabled: false,
    pttHotkey: 'Ctrl+Shift+Space',
    assistantTitle: 'sir',
    llmProvider: str(process.env.LLM_PROVIDER, 'offline', 20),
    llmBaseUrl: str(process.env.LLM_BASE_URL, '', 300),
    llmModel: str(process.env.LLM_MODEL, '', 120),
    confirmDestructive: true,
    autoSendEmails: false,
    email: envEmail,
    customApps: [],
    searchRoots: [],
  };
}

function stored() {
  const value = getStoredJson(STORE_KEY);
  return value && typeof value === 'object' ? value : {};
}

/** Full settings, including secrets. Never send this object to the browser. */
export function getFullSettings() {
  const base = defaults();
  const s = stored();
  const email = { ...base.email, ...(s.email && typeof s.email === 'object' ? s.email : {}) };
  return {
    ...base,
    ...s,
    email,
    fishApiKey: str(s.fishApiKey, '', 400) || str(process.env.FISH_API_KEY, '', 400),
    llmApiKey: str(s.llmApiKey, '', 400) || str(process.env.LLM_API_KEY, '', 400),
    customApps: Array.isArray(s.customApps) ? s.customApps : [],
    searchRoots: Array.isArray(s.searchRoots) ? s.searchRoots : [],
  };
}

export function getEmailConfig() {
  return getFullSettings().email;
}

export function isEmailConfigured(email = getEmailConfig()) {
  return !!(
    email &&
    email.address &&
    email.username &&
    email.password &&
    email.imapHost &&
    email.smtpHost
  );
}

/** Safe settings for the frontend. Secrets are replaced by *Set flags. */
export function getRedactedSettings() {
  const s = getFullSettings();
  const st = stored();
  const envEmail = envEmailDefaults();
  const emailStored = st.email && typeof st.email === 'object' ? st.email : {};
  const emailPasswordSource = str(emailStored.password, '', 400)
    ? 'settings'
    : envEmail.password
      ? 'env'
      : null;
  const fishApiKeySource = str(st.fishApiKey, '', 400) ? 'settings' : process.env.FISH_API_KEY ? 'env' : null;
  const llmApiKeySource = str(st.llmApiKey, '', 400) ? 'settings' : process.env.LLM_API_KEY ? 'env' : null;

  return {
    ttsEnabled: s.ttsEnabled,
    fishVoiceId: s.fishVoiceId,
    fishModel: s.fishModel,
    fishApiKeySet: !!s.fishApiKey,
    fishApiKeySource,
    wakeWord: s.wakeWord,
    wakeEnabled: s.wakeEnabled,
    pttHotkey: s.pttHotkey,
    assistantTitle: s.assistantTitle,
    llmProvider: s.llmProvider,
    llmBaseUrl: s.llmBaseUrl,
    llmModel: s.llmModel,
    llmApiKeySet: !!s.llmApiKey,
    llmApiKeySource,
    confirmDestructive: s.confirmDestructive,
    autoSendEmails: s.autoSendEmails,
    email: {
      name: s.email.name,
      address: s.email.address,
      imapHost: s.email.imapHost,
      imapPort: s.email.imapPort,
      imapSecure: s.email.imapSecure,
      smtpHost: s.email.smtpHost,
      smtpPort: s.email.smtpPort,
      smtpSecure: s.email.smtpSecure,
      username: s.email.username,
      passwordSet: !!s.email.password,
      passwordSource: emailPasswordSource,
    },
    emailConfigured: isEmailConfigured(s.email),
    customApps: s.customApps,
    searchRoots: s.searchRoots,
  };
}

function normalizeCustomApps(input) {
  if (!Array.isArray(input)) return [];
  return input
    .map((item) => ({
      id: str(item?.id, '', 60) || `app-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`,
      name: str(item?.name, '', 80),
      path: str(item?.path, '', 600),
      args: str(item?.args, '', 400),
      kind: item?.kind === 'game' ? 'game' : 'app',
    }))
    .filter((item) => item.name && item.path)
    .slice(0, 80);
}

export function updateSettings(partial = {}) {
  const next = { ...stored() };

  if (typeof partial.fishApiKey === 'string' && partial.fishApiKey.trim()) {
    next.fishApiKey = partial.fishApiKey.trim();
  }
  if (partial.clearFishApiKey === true) delete next.fishApiKey;
  if (typeof partial.fishVoiceId === 'string') next.fishVoiceId = str(partial.fishVoiceId, '', 120);
  if (typeof partial.fishModel === 'string') next.fishModel = str(partial.fishModel, 's3-pro-free', 60) || 's3-pro-free';
  if (typeof partial.ttsEnabled === 'boolean') next.ttsEnabled = partial.ttsEnabled;

  if (typeof partial.wakeWord === 'string') next.wakeWord = str(partial.wakeWord, 'Jarvis', 40) || 'Jarvis';
  if (typeof partial.wakeEnabled === 'boolean') next.wakeEnabled = partial.wakeEnabled;
  if (typeof partial.pttHotkey === 'string') next.pttHotkey = str(partial.pttHotkey, 'Ctrl+Shift+Space', 60) || 'Ctrl+Shift+Space';
  if (typeof partial.assistantTitle === 'string') next.assistantTitle = str(partial.assistantTitle, 'sir', 30) || 'sir';

  if (typeof partial.llmProvider === 'string' && ['offline', 'ollama', 'openai'].includes(partial.llmProvider)) {
    next.llmProvider = partial.llmProvider;
  }
  if (typeof partial.llmBaseUrl === 'string') next.llmBaseUrl = str(partial.llmBaseUrl, '', 300);
  if (typeof partial.llmModel === 'string') next.llmModel = str(partial.llmModel, '', 120);
  if (typeof partial.llmApiKey === 'string' && partial.llmApiKey.trim()) next.llmApiKey = partial.llmApiKey.trim();
  if (partial.clearLlmApiKey === true) delete next.llmApiKey;

  if (typeof partial.confirmDestructive === 'boolean') next.confirmDestructive = partial.confirmDestructive;
  if (typeof partial.autoSendEmails === 'boolean') next.autoSendEmails = partial.autoSendEmails;

  if (partial.email && typeof partial.email === 'object') {
    const prevEmail = next.email && typeof next.email === 'object' ? next.email : {};
    const incoming = partial.email;
    const email = { ...prevEmail };
    for (const field of ['name', 'address', 'imapHost', 'smtpHost', 'username']) {
      if (typeof incoming[field] === 'string') email[field] = str(incoming[field], '', 180);
    }
    if (incoming.imapPort !== undefined) email.imapPort = clampInt(incoming.imapPort, 993, 1, 65535);
    if (incoming.smtpPort !== undefined) email.smtpPort = clampInt(incoming.smtpPort, 465, 1, 65535);
    if (typeof incoming.imapSecure === 'boolean') email.imapSecure = incoming.imapSecure;
    if (typeof incoming.smtpSecure === 'boolean') email.smtpSecure = incoming.smtpSecure;
    if (typeof incoming.password === 'string' && incoming.password.trim()) email.password = incoming.password.trim();
    if (incoming.clearPassword === true) delete email.password;
    next.email = email;
  }

  if (partial.customApps !== undefined) {
    next.customApps = normalizeCustomApps(partial.customApps);
    replaceCustomApps(next.customApps);
  }
  if (partial.searchRoots !== undefined) {
    const roots = Array.isArray(partial.searchRoots) ? partial.searchRoots : [];
    next.searchRoots = roots.map((p) => str(p, '', 400)).filter(Boolean).slice(0, 20);
  }

  setStoredJson(STORE_KEY, next);
  const redacted = getRedactedSettings();
  broadcast({ type: 'settings_changed', at: new Date().toISOString() });
  return redacted;
}

export function resolveLlmConfig(settings = getFullSettings()) {
  const provider = settings.llmProvider || 'offline';
  if (provider === 'offline') return { provider: 'offline', baseUrl: '', model: '', apiKey: '', configured: true };
  if (provider === 'ollama') {
    const baseUrl = settings.llmBaseUrl || 'http://127.0.0.1:11434/v1';
    return {
      provider,
      baseUrl,
      model: settings.llmModel || 'llama3.1',
      apiKey: settings.llmApiKey || '',
      configured: true,
    };
  }
  const baseUrl = settings.llmBaseUrl || '';
  const model = settings.llmModel || '';
  const apiKey = settings.llmApiKey || '';
  return {
    provider: 'openai',
    baseUrl,
    model,
    apiKey,
    configured: !!(baseUrl && model && apiKey),
  };
}
