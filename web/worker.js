/**
 * J.A.R.V.I.S. web Worker.
 * Serves the installable web app from static assets and runs the chat brain.
 * Chat works with a built-in brain and no key. If OPENAI_API_KEY is set as a
 * site secret, open-ended answers use OpenAI. The key never goes to the page.
 */

const VERSION = '1.6.3';
const JSON_HEADERS = {
  'Content-Type': 'application/json; charset=utf-8',
  'Cache-Control': 'no-store',
  'X-Content-Type-Options': 'nosniff',
};

function json(data, status = 200, extra = {}) {
  return new Response(JSON.stringify(data), {
    status,
    headers: { ...JSON_HEADERS, ...extra },
  });
}

export function readConfig(env = {}) {
  const apiKey = String(env.OPENAI_API_KEY || env.LLM_API_KEY || '').trim();
  const baseUrl = String(env.OPENAI_BASE_URL || env.LLM_BASE_URL || 'https://api.openai.com/v1')
    .trim()
    .replace(/\/+$/, '');
  const model = String(env.OPENAI_MODEL || env.LLM_MODEL || 'gpt-4o-mini').trim();
  return { hasKey: !!apiKey, apiKey, baseUrl, model };
}

export function healthPayload(cfg) {
  return {
    ok: true,
    mode: 'web',
    name: 'J.A.R.V.I.S.',
    version: VERSION,
    llm: {
      provider: cfg.hasKey ? 'openai' : 'builtin',
      configured: true,
      keySet: cfg.hasKey,
      keyName: 'OPENAI_API_KEY',
      model: cfg.hasKey ? cfg.model : null,
      secretsPath: 'Freebuff > Sites > Secrets',
    },
    voice: { input: 'browser', output: 'browser', spoken: 'browser' },
    search: 'google',
    media: { scope: 'page', nowPlaying: 'page-audio', otherApps: false },
    desktopOnly: ['apps', 'files', 'system', 'gmail', 'other-app-music'],
  };
}

/* ── Spoken text cleanup (same rules as the desktop app) ─────────────────── */

export function sanitizeSpokenText(input = '') {
  let text = String(input ?? '');

  text = text.replace(/```[\s\S]*?```/g, ' I have the code ready for you. ');
  text = text.replace(/`([^`]+)`/g, '$1');

  text = text.replace(/\[([^\]]+)\]\((?:https?:\/\/|mailto:)[^)]+\)/gi, '$1');
  text = text.replace(/\b(?:https?:\/\/|www\.)[^\s<>()"']+/gi, 'the link');
  text = text.replace(/\bmailto:[^\s<>()"']+/gi, 'the email link');
  text = text.replace(/\b[\w.+-]+@[\w.-]+\.[a-z]{2,}\b/gi, (match) => match.split('@')[0].replace(/[._-]+/g, ' '));

  text = text.replace(/^#{1,6}\s+/gm, '');
  text = text.replace(/^\s*[-*+•●▪◦]\s+/gm, '');
  text = text.replace(/^\s*\d+[.)]\s+/gm, '');
  text = text.replace(/^\s*>\s?/gm, '');
  text = text.replace(/^\s*\|.*\|\s*$/gm, '');
  text = text.replace(/[*~#|]+/g, ' ');
  text = text.replace(/<\/?[a-z][^>]*>/gi, ' ');

  text = text.replace(/[\u{1F000}-\u{1FAFF}\u{2600}-\u{27BF}\u{FE0F}\u{200D}]/gu, '');

  text = text
    .replace(/&amp;/g, 'and')
    .replace(/&nbsp;/g, ' ')
    .replace(/&quot;/g, '"')
    .replace(/&#39;|&apos;/g, "'")
    .replace(/&lt;/g, 'less than')
    .replace(/&gt;/g, 'greater than');

  text = text
    .replace(/\s*(?:→|=>|->|—|–)\s*/g, ', ')
    .replace(/\s*\n+\s*/g, '. ')
    .replace(/\s{2,}/g, ' ')
    .replace(/\.(\s*\.)+/g, '.')
    .replace(/\s+([,.!?;:])/g, '$1')
    .trim();

  if (text && !/[.!?…"')\]]$/.test(text)) text += '.';
  return text.replace(/^\.\s*/, '').replace(/\.\s*\./g, '.');
}

export function truncateSpeech(text, max = 360) {
  const clean = String(text || '').trim();
  if (clean.length <= max) return clean;
  const slice = clean.slice(0, max);
  const lastStop = Math.max(slice.lastIndexOf('. '), slice.lastIndexOf('! '), slice.lastIndexOf('? '));
  if (lastStop > max * 0.45) return slice.slice(0, lastStop + 1).trim();
  return `${slice.slice(0, max - 1).trimEnd()}…`;
}

export function stripThinkingTags(text = '') {
  return String(text)
    .replace(/<think(?:ing)?>[\s\S]*?<\/think(?:ing)?>/gi, '')
    .replace(/^[\s\S]*?<\/think>/i, '')
    .trim();
}

/* ── Local clock from the browser offset ─────────────────────────────────── */

export function localClock(client, now = new Date()) {
  let offset = Number(client?.offsetMinutes);
  if (!Number.isFinite(offset)) offset = 0;
  offset = Math.max(-840, Math.min(840, Math.round(offset)));
  const shifted = new Date(now.getTime() - offset * 60000);
  const hour = shifted.getUTCHours();
  const greeting = hour < 5 ? 'Good evening' : hour < 12 ? 'Good morning' : hour < 18 ? 'Good afternoon' : 'Good evening';
  const time = shifted.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit', timeZone: 'UTC' });
  const date = shifted.toLocaleDateString('en-GB', {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    year: 'numeric',
    timeZone: 'UTC',
  });
  return { time, date, hour, greeting };
}

/* ── Intent helpers ──────────────────────────────────────────────────────── */

export function stripLead(raw) {
  let t = String(raw || '').replace(/\s+/g, ' ').trim();
  t = t.replace(/^(?:(?:hey|hi|hello|ok|okay|yo)\s+)?jarvis(?:\s+(?:please|can you|could you|would you|will you))?[,\s!.:-]+/i, '');
  t = t.replace(/^(?:please|kindly)\s+/i, '');
  t = t.replace(/^(?:can you|could you|would you|will you)\s+(?=(?:search|google|look|find|open|tell|check|show|read|send|draft|play|do)\b)/i, '');
  return t.replace(/[.!?]+$/g, '').trim();
}

export function looksLikeSecret(text) {
  const s = String(text || '').trim();
  if (/^(?:sk-[A-Za-z0-9_-]{16,}|sk-proj-[A-Za-z0-9_-]{10,}|AIza[0-9A-Za-z_-]{20,}|gsk_[A-Za-z0-9]{20,}|hf_[A-Za-z0-9]{20,})/.test(s)) return true;
  if (/^(?:api[ _-]?key|key|token|secret)\s*[:=]\s*\S{8,}/i.test(s)) return true;
  return false;
}

const DESKTOP_TARGETS = /\b(?:my|the|this)\s+(?:files?|folders?|documents?|pc|computer|hard\s?drive|downloads?|desktop|documents\s+folder|pictures?|photos?|videos?|music)\b/i;
const DESKTOP_SYSTEM = /\b(?:screenshots?|screen\s?shots?|screen\s?capture|clipboard|task\s+manager|file\s+explorer|control\s+panel|registry|command\s+(?:line|prompt)|powershell|terminal|cmd(?:\.exe)?|volume|brightness|mute|unmute|wi-?fi|bluetooth|battery|gpu|cpu|ram|memory\s+usage)\b/i;
const DESKTOP_LOCK = /\b(?:lock|shut\s?down|shut\s+down|restart|reboot|sleep|log\s+off|sign\s+out|turn\s+off)\b.{0,20}\b(?:pc|computer|screen|laptop|system|it)\b/i;
const DESKTOP_APPS = /\b(?:steam|epic(?:\s+games)?|discord|spotify|notepad|calculator|minecraft|fortnite|valorant|word|excel|powerpoint|outlook|vs\s?code|visual\s+studio\s+code|obs|blender|vlc|chrome|edge|firefox|file\s+explorer|task\s+manager|any\s+app|apps?|games?)\b/i;
const EMAIL_WORDS = /\b(?:gmail|inbox|e-?mails?|mailbox)\b/i;
const EMAIL_ASK = /\b(?:check|read|open|show|get|list|summari[sz]e|send|draft|compose|prepare|reply\s+to|any\s+new|write)\b.{0,26}\b(?:mail|e-?mails?|inbox|reply)\b/i;
const FILE_ASK = /\b(?:search|find|open|read|list|show|look\s+for|locate)\b.{0,30}\b(?:files?|folders?|documents?|director(?:y|ies)|downloads?)\b/i;
const APP_OPEN = /^(?:open|launch|start|close|quit|exit|kill|fire\s+up|bring\s+up|run)\s+(?!(?:https?:\/\/|www\.))/i;

const WEBSITES = {
  youtube: { url: 'https://www.youtube.com', label: 'YouTube' },
  google: { url: 'https://www.google.com', label: 'Google' },
  'google maps': { url: 'https://www.google.com/maps', label: 'Google Maps' },
  maps: { url: 'https://www.google.com/maps', label: 'Google Maps' },
  wikipedia: { url: 'https://www.wikipedia.org', label: 'Wikipedia' },
  reddit: { url: 'https://www.reddit.com', label: 'Reddit' },
  github: { url: 'https://github.com', label: 'GitHub' },
  twitter: { url: 'https://x.com', label: 'X' },
  x: { url: 'https://x.com', label: 'X' },
  netflix: { url: 'https://www.netflix.com', label: 'Netflix' },
  amazon: { url: 'https://www.amazon.com', label: 'Amazon' },
  instagram: { url: 'https://www.instagram.com', label: 'Instagram' },
  facebook: { url: 'https://www.facebook.com', label: 'Facebook' },
  tiktok: { url: 'https://www.tiktok.com', label: 'TikTok' },
  twitch: { url: 'https://www.twitch.tv', label: 'Twitch' },
};

const SEARCH_EXCLUDE = /^(?:for\s+|in\s+|on\s+)?(?:a\s+|an\s+|the\s+|my\s+)?(?:files?|folders?|documents?|pc|computer|e-?mails?|inbox|mail|apps?|games?|photos?|pictures?|desktop|downloads)\b/i;

export function detectGoogleSearch(raw) {
  const t = stripLead(raw);
  if (!t) return null;
  const patterns = [
    /^(?:search|look\s*up|lookup|google)\s+(?:on\s+google|google|the\s+web|online|the\s+internet)\s+(?:for\s+)?(.+)$/i,
    /^(?:search|look\s*up|lookup|google)\s+(?:for\s+)?(.+?)\s+(?:on\s+google|on\s+the\s+web|online)$/i,
    /^(?:search|google)\s+(?:for\s+)?(.+)$/i,
    /^(?:look\s*up|lookup)\s+(.+)$/i,
    /^(?:find)\s+(.+?)\s+(?:online|on\s+google)$/i,
  ];
  for (const re of patterns) {
    const match = t.match(re);
    if (!match || !match[1]) continue;
    const query = match[1].trim().replace(/^["']|["']$/g, '').replace(/\s+/g, ' ').slice(0, 180);
    if (!query) continue;
    if (SEARCH_EXCLUDE.test(query)) return null;
    return query;
  }
  return null;
}

export function detectOpenRequest(raw) {
  const t = stripLead(raw);
  if (!t) return null;
  const urlMatch = t.match(/^(?:open|go\s+to|visit|browse(?:\s+to)?|pull\s+up)\s+((?:https?:\/\/|www\.)[^\s]+|(?:[a-z0-9-]+\.)+(?:com|org|net|io|dev|ai|co|app|edu|gov|me|tv|gg|uk|de|fr|ca|au)(?:\/[^\s]*)?)$/i);
  if (urlMatch) {
    let href = urlMatch[1];
    if (!/^https?:\/\//i.test(href)) href = `https://${href}`;
    return { url: href.slice(0, 500), label: urlMatch[1].slice(0, 120) };
  }
  const siteMatch = t.match(/^(?:open|go\s+to|visit|pull\s+up)\s+(?:the\s+)?(youtube|google\s+maps|google|maps|wikipedia|reddit|github|twitter|x|netflix|amazon|instagram|facebook|tiktok|twitch)(?:\s+(?:website|site|page))?$/i);
  if (siteMatch) {
    const key = siteMatch[1].toLowerCase().replace(/\s+/g, ' ');
    const site = WEBSITES[key];
    if (site) return { url: site.url, label: site.label };
  }
  return null;
}

export function desktopOnlyReply(raw) {
  const t = stripLead(raw);
  if (!t) return null;
  if (detectOpenRequest(t)) return null;
  if (EMAIL_WORDS.test(t) || EMAIL_ASK.test(t)) {
    return "Gmail and your inbox need the desktop app, sir. The web version can't reach them.";
  }
  if (DESKTOP_TARGETS.test(t) || FILE_ASK.test(t)) {
    return "Reading files on your PC needs the desktop app, sir. The web version can't see your folders.";
  }
  if (DESKTOP_SYSTEM.test(t) || DESKTOP_LOCK.test(t) || /^(?:run|execute)\s+\S+/i.test(t)) {
    return "Controlling your PC needs the desktop app, sir. The web version can't change sound, take screenshots, or run commands.";
  }
  if (APP_OPEN.test(t)) {
    return 'Opening apps like Steam needs the desktop app, sir. The web version can open websites only.';
  }
  if (/^(?:close|quit|exit|kill)\s+/i.test(t) && DESKTOP_APPS.test(t)) {
    return "Closing apps on your PC needs the desktop app, sir. The web version can't reach them.";
  }
  if (/\b(?:steam|epic\s+games)\b/i.test(t) && /\b(?:open|launch|start|close|play)\b/i.test(t)) {
    return 'Opening apps like Steam needs the desktop app, sir. The web version can open websites only.';
  }
  return null;
}

const MEDIA_NONE_REPLY = 'Nothing is playing, sir. The browser cannot see or control music in other apps.';

const MEDIA_INTENTS = [
  ['play_demo', /^(?:play|start|put on)\s+(?:the\s+|a\s+|some\s+)?(?:demo|demo track|demo song|test track|test song|music demo)$|^demo(?: track)?$/],
  ['status', /^(?:what(?:'s| is|s)?\s+(?:playing|this song|the song|the music|on)|what song is this|now playing|current song|current track|which song is (?:this|playing)|what are you playing|what music is (?:this|playing))$/],
  ['next', /^(?:skip|next)(?:\s+(?:this|the))?(?:\s+(?:song|track|one|music))?$|^skip it$/],
  ['previous', /^(?:previous|prev|back)(?:\s+(?:song|track|one))?$|^last song$|^go back a (?:song|track)$/],
  ['pause', /^pause(?:\s+(?:the\s+|this\s+)?(?:music|song|track|audio|it|playback))?$/],
  ['stop', /^stop(?:\s+(?:the\s+|this\s+)?(?:music|song|track|audio|playback|it))?$/],
  ['play', /^(?:resume|unpause|continue)(?:\s+(?:the\s+|this\s+)?(?:music|song|track|audio|it|playback))?$|^play(?:\s+(?:the\s+|this\s+)?(?:music|song|track|audio|playback))?$/],
];

export function detectMediaIntent(raw) {
  let text = String(raw || '')
    .replace(/[\u2019]/g, "'")
    .replace(/[^\w\s'?]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
    .toLowerCase();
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

const JOKES = [
  'I told the server a joke about recursion, sir. It is still telling itself.',
  'Why did the browser go to therapy? It had too many open tabs.',
  'I would tell you a joke about UDP, sir, but you might not get it.',
  'My favorite kind of music is heavy metal, sir. The arc reactor hums along.',
];

export function builtinReply(raw, client, now = new Date()) {
  const clock = localClock(client, now);
  const t = stripLead(raw);
  const lower = t.toLowerCase();
  if (!t) return { content: 'Yes, sir?', action: null, hint: null };

  if (/^(?:hello|hi|hey|yo|good\s+(?:morning|afternoon|evening)|greetings)$/i.test(t)) {
    return { content: `${clock.greeting}, sir. All systems are online. How may I help?`, action: null, hint: null };
  }
  if (/^(?:thanks|thank\s+you|cheers|appreciate\s+it|nice\s+work|well\s+done|great|awesome)$/i.test(t)) {
    return { content: 'Always a pleasure, sir.', action: null, hint: null };
  }
  if (/^(?:how\s+are\s+you|how(?:'s|\s+is)\s+it\s+going|what(?:'s|\s+is)\s+up)$/i.test(t)) {
    return { content: 'All systems nominal, sir. Ready when you are.', action: null, hint: null };
  }
  if (/^(?:bye|goodbye|good\s+night|see\s+you|good\s+night\s+jarvis)$/i.test(t)) {
    return { content: /night/i.test(t) ? 'Good night, sir.' : 'Until next time, sir.', action: null, hint: null };
  }
  if (/^(?:who\s+are\s+you|what\s+are\s+you|introduce\s+yourself|what(?:'s|\s+is)\s+your\s+name)$/i.test(t)) {
    return {
      content: "I'm J.A.R.V.I.S., your assistant in the browser, sir. I chat, search Google, tell the time, and speak my replies. For apps, files and Gmail, use the desktop app.",
      action: null,
      hint: null,
    };
  }
  if (/^(?:who\s+(?:made|built|created)\s+you)$/i.test(t)) {
    return { content: 'I was built for you, sir. The desktop app runs on your PC; this web copy runs in your browser.', action: null, hint: null };
  }
  if (/^(?:what\s+can\s+you\s+do|help|what\s+are\s+your\s+capabilities|commands|show\s+commands|what\s+do\s+you\s+do)$/i.test(lower)) {
    return {
      content: 'In the browser I chat, search Google, tell the time, and speak my replies, sir. Opening apps, reading files, and Gmail need the desktop app.',
      action: null,
      hint: null,
    };
  }
  if (/^(?:tell\s+(?:me\s+)?a\s+joke|make\s+me\s+laugh|say\s+something\s+funny)$/i.test(t)) {
    const joke = JOKES[Math.floor(Math.random() * JOKES.length)];
    return { content: joke, action: null, hint: null };
  }
  if (/^(?:what(?:'s|\s+is)\s+the\s+time|what\s+time\s+is\s+it|tell\s+me\s+the\s+time|current\s+time|time)$/i.test(t)) {
    return { content: `It's ${clock.time}, sir.`, action: null, hint: null, kind: 'time' };
  }
  if (/^(?:what(?:'s|\s+is)\s+the\s+date|what\s+day\s+is\s+it|today(?:'s)?\s+date|what\s+is\s+today|what(?:'s|\s+is)\s+today(?:'s)?\s+date|date)$/i.test(t)) {
    return { content: `Today is ${clock.date}, sir.`, action: null, hint: null, kind: 'time' };
  }
  if (/date\s+and\s+time|time\s+and\s+date/i.test(t)) {
    return { content: `It's ${clock.time} on ${clock.date}, sir.`, action: null, hint: null, kind: 'time' };
  }
  if (/^(?:what(?:'s|\s+is)\s+the\s+weather|weather|how(?:'s|\s+is)\s+the\s+weather|weather\s+(?:today|now|report))$/i.test(t)) {
    const query = 'weather today';
    return {
      content: "I can't read live weather on my own, sir. Opening Google results for today's weather.",
      action: { type: 'google', query, url: `https://www.google.com/search?q=${encodeURIComponent(query)}` },
      hint: null,
    };
  }
  if (/^(?:search|google|look\s+it\s+up|lookup)$/i.test(t)) {
    return { content: 'What should I search for, sir?', action: null, hint: null };
  }
  if (/^(?:remember|memorize)\b/i.test(t)) {
    return { content: "I keep chat history in this browser, sir, not long-term memory. The desktop app can remember facts for you.", action: null, hint: null };
  }

  return {
    content: 'My built-in brain handles Google search, time, jokes, and simple chat, sir. For open-ended answers, add an OpenAI API key: in Freebuff, open Sites, pick J.A.R.V.I.S., open Secrets, and add OPENAI_API_KEY. Never send a key in chat.',
    action: null,
    hint: 'openai-key',
  };
}

/* ── Optional OpenAI brain ───────────────────────────────────────────────── */

export function buildSystemPrompt(clock) {
  return [
    "You are J.A.R.V.I.S., a razor-sharp, calm, quietly witty assistant running as a web app in the user's browser.",
    'Address the user as "sir" naturally, not in every single sentence.',
    'Speak in short, crisp, natural sentences made for spoken audio. Keep most replies to one to three sentences unless the user asks for detail.',
    'Never use markdown, bullet points, numbered lists, headings, code fences, emoji, or raw URLs. Never read an email address or URL aloud; say "the link" or use the person\'s name.',
    'Be concise, warm, precise, and lightly amusing. Never ramble. Never repeat the user\'s request back to them.',
    'You are the web version of JARVIS. You can answer questions, chat, open Google search results, and open websites in a new browser tab. The app opens links for search and website requests.',
    "You cannot open apps on the user's PC, read files on their PC, control their PC, or read their Gmail. If the user asks for one of those, say in one short sentence that it needs the desktop app. Never pretend you did it.",
    'You cannot see or control music in other apps from the browser, and you cannot start music yourself. If the user asks about music in other apps, say in one short sentence that the browser cannot see or control other apps music.',
    `Current local time for the user: ${clock.time}, ${clock.date}.`,
  ].join('\n');
}

export async function callOpenAI(cfg, system, history, message) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 25000);
  try {
    let response;
    try {
      response = await fetch(`${cfg.baseUrl}/chat/completions`, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Authorization: `Bearer ${cfg.apiKey}`,
        },
        body: JSON.stringify({
          model: cfg.model,
          temperature: 0.4,
          max_tokens: 260,
          messages: [{ role: 'system', content: system }, ...history, { role: 'user', content: message }],
        }),
        signal: controller.signal,
      });
    } catch (error) {
      if (error?.name === 'AbortError') throw new Error('The language model did not respond in time.');
      throw new Error('Could not reach the language model.');
    }
    let raw = '';
    try {
      raw = await response.text();
    } catch {
      // Ignore body read error.
    }
    if (!response.ok) {
      if (response.status === 401 || response.status === 403) throw new Error('The language model rejected the API key.');
      if (response.status === 404) throw new Error('The language model endpoint or model was not found.');
      if (response.status === 429) throw new Error('The language model is busy or out of credit.');
      throw new Error(`The language model returned an error (${response.status}).`);
    }
    let data;
    try {
      data = JSON.parse(raw);
    } catch {
      throw new Error('The language model returned an unreadable response.');
    }
    const reply = data?.choices?.[0]?.message;
    if (!reply) throw new Error('The language model returned no message.');
    let content = reply.content ?? '';
    if (Array.isArray(content)) content = content.map((part) => (typeof part === 'string' ? part : part?.text || '')).join('');
    return String(content || '');
  } finally {
    clearTimeout(timer);
  }
}

/* ── Chat ────────────────────────────────────────────────────────────────── */

function makeId(prefix) {
  const bytes = new Uint8Array(6);
  crypto.getRandomValues(bytes);
  return `${prefix}_${Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('')}`;
}

function cleanHistory(input) {
  if (!Array.isArray(input)) return [];
  return input
    .filter((item) => item && (item.role === 'user' || item.role === 'assistant'))
    .slice(-12)
    .map((item) => ({ role: item.role, content: String(item.content || '').replace(/\s+/g, ' ').trim().slice(0, 3000) }))
    .filter((item) => item.content);
}

export async function respondToChat(message, body, cfg, now = new Date()) {
  const clean = String(message || '').replace(/\s+/g, ' ').trim().slice(0, 2000);
  const clock = localClock(body?.client, now);
  const base = {
    ok: true,
    userMessage: { id: makeId('u'), role: 'user', content: clean, source: body?.source === 'voice' ? 'voice' : 'text', created_at: now.toISOString() },
  };
  const reply = (content, provider, extra = {}) => ({
    ...base,
    provider,
    message: {
      id: makeId('a'),
      role: 'assistant',
      content: sanitizeSpokenText(content) || 'Done, sir.',
      provider,
      created_at: now.toISOString(),
      ...(extra.action ? { action: extra.action } : {}),
      ...(extra.hint ? { hint: extra.hint } : {}),
    },
    ...(extra.warning ? { warning: extra.warning } : {}),
  });

  if (looksLikeSecret(clean)) {
    return reply(
      'Do not send keys in chat, sir. Add OPENAI_API_KEY in Freebuff under Sites, then Secrets. The server keeps it, and it never goes in the page.',
      'builtin',
      { hint: 'secret' }
    );
  }

  const searchQuery = detectGoogleSearch(clean);
  if (searchQuery) {
    const url = `https://www.google.com/search?q=${encodeURIComponent(searchQuery)}`;
    return reply(`Opening Google results for ${searchQuery}, sir.`, 'builtin', {
      action: { type: 'google', query: searchQuery, url },
    });
  }

  const openRequest = detectOpenRequest(clean);
  if (openRequest) {
    return reply(`Opening ${openRequest.label} in a new tab, sir.`, 'builtin', {
      action: { type: 'open', url: openRequest.url, label: openRequest.label },
    });
  }

  const mediaIntent = detectMediaIntent(clean);
  if (mediaIntent) {
    return reply(MEDIA_NONE_REPLY, 'builtin', { hint: 'media' });
  }

  const deskOnly = desktopOnlyReply(clean);
  if (deskOnly) {
    return reply(deskOnly, 'builtin');
  }

  const history = cleanHistory(body?.history);

  if (cfg.hasKey) {
    try {
      const rawReply = await callOpenAI(cfg, buildSystemPrompt(clock), history, clean);
      const content = sanitizeSpokenText(stripThinkingTags(rawReply));
      if (content) return reply(content, 'openai');
    } catch (error) {
      const warning = truncateSpeech(String(error?.message || 'Language model failed'), 200);
      const fallback = builtinReply(clean, body?.client, now);
      return reply(fallback.content, 'builtin-fallback', {
        action: fallback.action,
        hint: fallback.hint,
        warning: `${warning} Using the built-in brain.`,
      });
    }
  }

  const builtin = builtinReply(clean, body?.client, now);
  return reply(builtin.content, 'builtin', { action: builtin.action, hint: builtin.hint });
}

/* ── HTTP routes ─────────────────────────────────────────────────────────── */

function sameOrigin(request, url) {
  const origin = request.headers.get('origin');
  if (!origin) return true;
  try {
    return new URL(origin).host === url.host;
  } catch {
    return false;
  }
}

const rateBuckets = new Map();
function rateLimited(key, now = Date.now()) {
  const bucket = (rateBuckets.get(key) || []).filter((t) => now - t < 60000);
  if (bucket.length >= 30) {
    rateBuckets.set(key, bucket);
    return true;
  }
  bucket.push(now);
  rateBuckets.set(key, bucket);
  if (rateBuckets.size > 800) {
    for (const [k, v] of rateBuckets) {
      if (!v.length || now - v[v.length - 1] > 60000) rateBuckets.delete(k);
    }
  }
  return false;
}

async function handleApi(request, url, env) {
  if (url.pathname === '/api/health') {
    if (request.method !== 'GET') return json({ error: 'Method not allowed.' }, 405, { Allow: 'GET' });
    return json(healthPayload(readConfig(env)));
  }
  if (url.pathname === '/api/chat') {
    if (request.method !== 'POST') return json({ error: 'Method not allowed.' }, 405, { Allow: 'POST' });
    if (!sameOrigin(request, url)) return json({ error: 'Forbidden origin.' }, 403);
    const length = Number(request.headers.get('content-length') || 0);
    if (length > 64000) return json({ error: 'Request is too large.' }, 413);
    let body;
    try {
      body = await request.json();
    } catch {
      return json({ error: 'Invalid JSON body.' }, 400);
    }
    if (!body || typeof body !== 'object') return json({ error: 'Invalid request body.' }, 400);
    const message = String(body.message ?? '').replace(/\s+/g, ' ').trim().slice(0, 2000);
    if (!message) return json({ error: 'Message is empty.' }, 400);
    if (rateLimited(request.headers.get('cf-connecting-ip') || 'local')) {
      return json({ error: 'Too many requests, sir. Please wait a moment.' }, 429);
    }
    try {
      const result = await respondToChat(message, body, readConfig(env));
      return json(result);
    } catch (error) {
      return json({ error: truncateSpeech(String(error?.message || 'The web core ran into a problem.'), 200) }, 500);
    }
  }
  return json({ error: 'Not found.' }, 404);
}

async function withHeaders(response, mutate) {
  const headers = new Headers(response.headers);
  mutate(headers);
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
}

export default {
  async fetch(request, env = {}) {
    const url = new URL(request.url);
    if (url.pathname.startsWith('/api/')) return handleApi(request, url, env);

    if (!env.ASSETS || typeof env.ASSETS.fetch !== 'function') {
      return new Response('Static assets are not configured.', { status: 503 });
    }
    const response = await env.ASSETS.fetch(request);
    if (url.pathname === '/sw.js') {
      return withHeaders(response, (headers) => {
        headers.set('Cache-Control', 'no-cache, no-store, must-revalidate');
        headers.set('Service-Worker-Allowed', '/');
      });
    }
    if (url.pathname === '/manifest.webmanifest') {
      return withHeaders(response, (headers) => {
        headers.set('Content-Type', 'application/manifest+json; charset=utf-8');
        headers.set('Cache-Control', 'no-cache');
      });
    }
    return response;
  },
};
