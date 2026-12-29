import {
  addMessage,
  getState,
  listApps,
  listMemories,
  recentMessages,
  setState,
} from '../db.js';
import { broadcast } from '../events.js';
import { logActivity } from '../activity.js';
import { getFullSettings, resolveLlmConfig } from '../settings.js';
import { callLlm } from './llm.js';
import {
  TOOL_DEFINITIONS,
  executeTool,
  toolResultForModel,
} from './tools.js';
import {
  cancelAction,
  confirmAction,
  getLatestPending,
  getOpenPendingActions,
} from './actions.js';
import { getSystemInfo, oneLine } from './system.js';
import { sanitizeSpokenText, stripThinkingTags, truncateSpeech } from '../text.js';

/* ── System prompt ────────────────────────────────────────────────────────── */
export function buildSystemPrompt(settings) {
  const title = settings.assistantTitle || 'sir';
  const info = getSystemInfo();
  const memories = listMemories(14).map((m) => `- ${m.value}`);
  const apps = listApps().slice(0, 8);
  const favorites = listApps()
    .filter((a) => a.launchCount > 0)
    .sort((a, b) => b.launchCount - a.launchCount)
    .slice(0, 5)
    .map((a) => `${a.name} (${a.launchCount}x)`);
  const pending = getOpenPendingActions();
  const emailLine = settings.email?.address
    ? `Connected mailbox: ${settings.email.address}.`
    : 'No email account is connected; draft_email falls back to a mailto: link.';

  return [
    'You are J.A.R.V.I.S., a razor-sharp, calm, quietly witty desktop assistant running locally on the user\'s PC.',
    `Address the user as "${title}" naturally, not in every single sentence.`,
    'Speak in short, crisp, natural sentences made for spoken audio. Keep most replies to one to three sentences unless the user asks for detail.',
    'Never use markdown, bullet points, numbered lists, headings, code fences, emoji, or raw URLs. Never read an email address or URL aloud; say "the link" or use the person\'s name.',
    'Be concise, warm, precise, and lightly amusing. Never ramble. Never repeat the user\'s request back to them.',
    'You control a local backend through tools. Chain tools in one turn whenever a request has several parts. Do not stop after one step if more steps are needed.',
    'Always use tools for real actions instead of claiming you did something. Never claim an action succeeded before its tool result says it succeeded.',
    'For email replies: call list_emails with from="<sender name>" (limit 1) or use an email already fetched in this turn, then call draft_email with the original sender address as "to", subject "Re: ...", the requested body, and in_reply_to/references from the message.',
    'draft_email saves a draft and the HUD asks the user to confirm sending unless auto-send is enabled. Do not ask the user to confirm before calling draft_email; call it, then tell the user the draft is ready. If the tool reports pending_confirmation, do not say it was sent.',
    'If a command needs confirmation, the HUD displays a confirmation prompt. Summarize that it is waiting, and never try to confirm it yourself.',
    'If a tool fails, explain the problem briefly and suggest the most useful next step. Do not invent results.',
    'Use remember when the user shares a durable preference or fact worth keeping for later sessions.',
    `Current local time: ${info.time}, ${info.date}. Host: ${info.hostname} (${info.platform}).`,
    emailLine,
    'Auto-send email mode: ' + (settings.autoSendEmails ? 'on' : 'off') + '.',
    memories.length ? `Things you remember about the user:\n${memories.join('\n')}` : 'You have no saved memories yet.',
    favorites.length ? `Apps the user opens most: ${favorites.join(', ')}.` : '',
    apps.length ? `Some indexed apps/games: ${apps.map((a) => a.name).join(', ')}.` : '',
    pending.length ? `Open confirmations waiting in the HUD: ${pending.map((p) => p.summary).join('; ')}.` : '',
  ]
    .filter(Boolean)
    .join('\n');
}

/* ── Confirmation intents ─────────────────────────────────────────────────── */
function detectConfirmIntent(text) {
  const clean = String(text || '').toLowerCase().replace(/[’]/g, "'").replace(/[.!]+$/g, '').replace(/\s+/g, ' ').trim();
  const confirmExact = new Set([
    'yes', 'yeah', 'yep', 'yup', 'yes please', 'ok', 'okay', 'sure',
    'confirm', 'confirmed', 'send', 'send it', 'send that', 'send the email', 'send the reply', 'send the draft', 'send the message',
    'do it', 'go ahead', 'proceed', 'approve', 'approved', 'run it', 'ship it',
    'ok send it', 'okay send it', 'yes send it', 'yes, send it', 'yes send the email', 'go ahead and send it', 'send it now',
  ]);
  const cancelExact = new Set([
    'no', 'nope', 'cancel', 'cancel it', 'cancel that', 'no cancel', 'dont send', "don't send", 'dont send it', "don't send it",
    'never mind', 'nevermind', 'dismiss', 'abort', 'forget it', "don't", 'do not send',
  ]);
  if (confirmExact.has(clean)) return { kind: 'confirm', wantsEmail: /email|reply|draft|message/.test(clean) };
  if (cancelExact.has(clean)) return { kind: 'cancel' };
  if (/^(?:yes[,\s]+)?(?:please\s+)?(?:send|confirm|approve|run|do|go ahead with|proceed with)(?:\s+(?:it|that|the (?:email|reply|draft|message|command))){0,2}(?:\s+now)?$/i.test(clean)) {
    return { kind: 'confirm', wantsEmail: /email|reply|draft|message/.test(clean) };
  }
  if (/^(?:no[,\s]+)?(?:please\s+)?(?:cancel|dismiss|abort|never\s?mind|forget it|do not send|don'?t send)(?:\s+(?:it|that|the (?:email|reply|draft|message|command)))?$/i.test(clean)) {
    return { kind: 'cancel' };
  }
  return null;
}

/* ── Offline router helpers ───────────────────────────────────────────────── */
const ACTION_VERBS = 'open|launch|start|close|quit|check|read|show|get|list|summarize|search|find|look|draft|write|compose|prepare|reply|send|take|capture|set|turn|mute|unmute|lock|copy|put|run|execute|remember|tell|increase|decrease|raise|lower|adjust|rescan|scan|print|what';

export function splitCommandChain(input) {
  const text = String(input || '').trim();
  if (!text) return [];
  const parts = [];
  let start = 0;
  let quote = null;
  const push = (end) => {
    const piece = text.slice(start, end).replace(/^[\s,;]+/, '').replace(/[\s,;]+$/, '').trim();
    if (piece) parts.push(piece);
  };
  const sepPatterns = [
    /^;\s*/,
    /^,\s*and\s+/i,
    /^\s+and\s+then\s+/i,
    /^,\s*then\s+/i,
    /^\s+then\s+(?=(?:open|launch|start|close|quit|check|read|show|get|list|summarize|search|find|draft|write|compose|reply|send|take|capture|set|turn|mute|unmute|lock|copy|put|run|execute|remember|tell|rescan|scan)\b)/i,
    new RegExp(`^,\\s+(?=(?:${ACTION_VERBS})\\b)`, 'i'),
    new RegExp(`^\\s+and\\s+(?=(?:${ACTION_VERBS})\\b)`, 'i'),
    new RegExp(`^[.!?]\\s+(?=(?:Open|Launch|Close|Check|Read|Show|Summarize|Search|Find|Draft|Send|Take|Set|Turn|Mute|Lock|Copy|Run|Remember|Rescan|Scan|What)\\b)`),
  ];
  for (let i = 0; i < text.length; i += 1) {
    const ch = text[i];
    if (quote) {
      if (ch === quote) quote = null;
      continue;
    }
    if ((ch === '"' || ch === "'") && (i === 0 || /[\s(]/.test(text[i - 1])) && /[A-Za-z]/.test(text[i + 1] || '')) {
      quote = ch;
      continue;
    }
    const rest = text.slice(i);
    for (const re of sepPatterns) {
      const match = rest.match(re);
      if (match && match[0].length > 0) {
        push(i);
        start = i + match[0].length;
        i = start - 1;
        break;
      }
    }
  }
  push(text.length);
  return parts;
}

function senderName(message) {
  if (message.from?.name) return message.from.name;
  const address = message.from?.address || '';
  return address ? address.split('@')[0] : 'someone';
}

function emailGist(message) {
  let text = String(message.preview || message.body || '').replace(/\s+/g, ' ').trim();
  text = text.replace(/^(?:hi|hello|hey|dear)\b[^,.!?]{0,36}[,.!?]\s*/i, '');
  if (!text) return '';
  const first = text.match(/^.*?[.!?](?=\s|$)/)?.[0] || text;
  return truncateSpeech(first, 155);
}

function cleanSubject(subject = '') {
  return String(subject || '').replace(/^\s*((re|fwd?|aw|sv):\s*)+/i, '').trim() || 'your message';
}

function emailSpeech(messages = [], { from = '', query = '', lead = '' } = {}) {
  if (!messages.length) {
    if (from) return `I couldn't find an email from ${from}, sir.`;
    if (query) return `I couldn't find an email about ${query}, sir.`;
    return 'Your inbox is empty, sir.';
  }
  if (messages.length === 1) {
    const m = messages[0];
    const gist = emailGist(m);
    return `${lead || ''}Your latest email from ${senderName(m)} is about ${cleanSubject(m.subject)}.${gist ? ` ${gist}` : ''}`.trim();
  }
  const intro = from
    ? `I found ${messages.length} emails from ${from}, sir.`
    : query
      ? `I found ${messages.length} emails about ${query}, sir.`
      : `You have ${messages.length} recent emails, sir.`;
  const lines = messages.slice(0, 3).map((m) => {
    const gist = emailGist(m);
    return `${senderName(m)} wrote about ${cleanSubject(m.subject)}.${gist ? ` ${gist}` : ''}`;
  });
  const more = messages.length > 3 ? ` There are ${messages.length - 3} more.` : '';
  return truncateSpeech(`${intro} ${lines.join(' ')}${more}`, 560);
}

function findBodyDelimiter(text) {
  const patterns = [
    /^\s*(?:saying|that says|reading|telling (?:him|her|them)(?: that)?)\s+/i,
    /\s+(?:saying|that says|reading|telling (?:him|her|them)(?: that)?)\s+/i,
    /,\s*(?:saying|that says|reading|telling (?:him|her|them)(?: that)?)\s+/i,
    /\s+with(?: the)? (?:message|body)\s*[:,]?\s+/i,
    /\s*:\s+/,
  ];
  for (const re of patterns) {
    const match = text.match(re);
    if (match) return { index: match.index, length: match[0].length };
  }
  return null;
}

function subjectFromBody(body) {
  const words = String(body || '').replace(/\s+/g, ' ').trim().split(' ').slice(0, 6).join(' ');
  if (!words) return 'Quick note';
  return words.charAt(0).toUpperCase() + words.slice(1);
}

function timeOfDayGreeting() {
  const hour = new Date().getHours();
  if (hour < 5) return 'Good evening';
  if (hour < 12) return 'Good morning';
  if (hour < 18) return 'Good afternoon';
  return 'Good evening';
}

async function stepRemember(text, ctx) {
  const match = text.match(/^(?:please\s+)?remember(?:\s+that)?\s+(.+)$/i);
  if (!match) return null;
  const result = await executeTool('remember', { fact: match[1].trim() }, ctx);
  return result.speech;
}

async function stepEmail(text, ctx) {
  // 1. Summarize inbox.
  if (/^summarize\s+(?:my\s+|the\s+)?(?:inbox|emails|mail|recent emails)$/i.test(text)) {
    const result = await executeTool('list_emails', { limit: 5 }, ctx);
    return result.ok ? emailSpeech(result.data.messages) : result.speech;
  }

  // 2. Summarize a thread or a specific email.
  let match = text.match(/^summarize\s+(?:the\s+)?(?:thread|conversation|emails?)\s+(?:from|about|with|regarding)\s+(.+)$/i);
  if (match) {
    const query = match[1].trim();
    const result = await executeTool('summarize_thread', { query, limit: 6 }, ctx);
    return result.ok ? emailSpeech(result.data.messages, { query }) : result.speech;
  }
  if (/^summarize\s+(?:this|that|the)\s+(?:thread|conversation|email)$/i.test(text)) {
    const last = ctx.lastEmail || getState('lastEmail', null);
    const query = last ? cleanSubject(last.subject) || senderName(last) : '';
    if (!query) return 'Check an email first, sir, and I will summarize it.';
    const result = await executeTool('summarize_thread', { query, limit: 6 }, ctx);
    return result.ok ? emailSpeech(result.data.messages, { query }) : result.speech;
  }

  // 3. Draft a reply.
  match = text.match(/^(?:draft|write|compose|prepare)\s+(?:a\s+|an\s+)?(?:quick\s+)?reply\b(.*)$/i);
  if (match) {
    let rest = match[1].trim();
    let targetText = '';
    let body = '';
    if (/^to\s+/i.test(rest)) {
      rest = rest.replace(/^to\s+/i, '').trim();
      const delim = findBodyDelimiter(rest);
      if (delim) {
        targetText = rest.slice(0, delim.index).trim();
        body = rest.slice(delim.index + delim.length).trim();
      } else {
        const comma = rest.match(/^([^,]+),\s*(.+)$/);
        if (comma) {
          targetText = comma[1].trim();
          body = comma[2].trim();
        } else {
          targetText = rest;
        }
      }
      targetText = targetText
        .replace(/\s*,$/, '')
        .replace(/^(?:the\s+)?(?:email|message)\s+(?:from\s+)?/i, '')
        .replace(/^from\s+/i, '')
        .trim();
    } else {
      const delim = findBodyDelimiter(rest);
      if (delim) body = rest.slice(delim.index + delim.length).trim();
      else body = rest.replace(/^[,:\-\s]+/, '').trim();
    }
    let target = null;
    if (targetText) {
      if (/^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$/.test(targetText)) {
        target = { from: { name: '', address: targetText }, subject: '', messageId: '' };
      } else {
        const known = ctx.lastEmail || getState('lastEmail', null);
        if (known && `${known.from?.name || ''} ${known.from?.address || ''}`.toLowerCase().includes(targetText.toLowerCase())) {
          target = known;
        } else {
          const lookup = await executeTool('list_emails', { limit: 1, from: targetText }, ctx);
          target = lookup.ok && lookup.data.messages.length ? lookup.data.messages[0] : null;
          if (!target) return `I couldn't find an email from ${targetText}, sir.`;
        }
      }
    } else {
      target = ctx.lastEmail || getState('lastEmail', null);
    }
    if (!target || !target.from?.address) {
      return "Who should I reply to, sir? Check their email first, or give me their address.";
    }
    if (!body) return 'What would you like the reply to say, sir?';
    const subject = target.subject ? `Re: ${cleanSubject(target.subject)}` : 'Re: your message';
    const result = await executeTool(
      'draft_email',
      {
        to: target.from.address,
        subject,
        body,
        recipient_name: target.from.name || '',
        in_reply_to: target.messageId || '',
        references: target.messageId || '',
      },
      ctx
    );
    return result.speech;
  }

  // 4. Compose a new email to an explicit address.
  match = text.match(/^(?:send|draft|write|compose|prepare)\s+(?:an?\s+)?(?:new\s+)?(?:email|mail)\s+to\s+(.+)$/i);
  if (match) {
    const rest = match[1].trim();
    const addressMatch = rest.match(/^<?([^\s@<>]+@[^\s@<>]+\.[^\s@<>]+)>?[\s,;]*(.*)$/i);
    if (!addressMatch) {
      return "Give me the recipient's full email address, sir, and I'll draft it.";
    }
    const to = addressMatch[1];
    const after = addressMatch[2].trim();
    if (!after) return 'What should the email say, sir?';
    const delim = findBodyDelimiter(after) || after.match(/^,\s*/);
    let subjectPart = '';
    let body = '';
    if (delim && delim.length !== undefined) {
      subjectPart = after.slice(0, delim.index).trim();
      body = after.slice(delim.index + delim.length).trim();
    } else {
      body = after;
    }
    if (!body) {
      // Example: "draft an email to a@b.com about the meeting" — ask for the message.
      return 'What should the email say, sir?';
    }
    subjectPart = subjectPart
      .replace(/^(?:about|regarding|with subject|subject)\s+/i, '')
      .replace(/[,.\s]+$/g, '')
      .trim();
    const subject = subjectPart || subjectFromBody(body);
    const result = await executeTool(
      'draft_email',
      { to, subject, body, recipient_name: '' },
      ctx
    );
    return result.speech;
  }

  // 5. Read or search the inbox.
  match = text.match(
    /^(?:check|read|show|get|open|look at|fetch|pull up|see)\s+(?:my\s+|the\s+)?(?:(latest|new|recent|last|unread)\s+)?(?:emails?|mail|inbox|messages?)(?:\s+(from|about)\s+(.+))?$/i
  );
  if (!match) {
    const newMail = text.match(/^(?:any\s+)?(?:new|latest|recent)\s+(?:emails?|mail)$/i);
    if (newMail) match = [null, 'new', undefined, undefined];
  }
  if (match) {
    const qualifier = (match[1] || '').toLowerCase();
    const filterKind = (match[2] || '').toLowerCase();
    const filterValue = (match[3] || '').trim();
    const args = { limit: qualifier === 'latest' || qualifier === 'last' ? 1 : 3 };
    if (filterKind === 'from' && filterValue) args.from = filterValue;
    if (filterKind === 'about' && filterValue) args.query = filterValue;
    const result = await executeTool('list_emails', args, ctx);
    if (!result.ok) return result.speech;
    return emailSpeech(result.data.messages, { from: args.from || '', query: args.query || '' });
  }
  return null;
}

function matchAny(text, regexes) {
  for (const re of regexes) {
    const match = text.match(re);
    if (match) return match;
  }
  return null;
}

async function stepVolumeBrightness(text, ctx) {
  let m;
  // Volume
  m = matchAny(text, [
    /^(?:turn|put|take|set)?\s*(?:the\s+)?(?:volume|sound(?:\s+volume)?)\s+(up|down)$/i,
    /^(?:increase|raise|lower|decrease|turn up|turn down|bump)\s+(?:the\s+)?(?:volume|sound)$/i,
  ]);
  if (m) {
    const action = m[1] ? m[1].toLowerCase() : /increase|raise|turn up|bump/i.test(text) ? 'up' : 'down';
    const result = await executeTool('set_volume', { action }, ctx);
    return result.speech;
  }
  if (/^(?:turn it up|louder|volume up|sound up|a little louder|turn up the volume)$/i.test(text)) {
    return (await executeTool('set_volume', { action: 'up' }, ctx)).speech;
  }
  if (/^(?:turn it down|quieter|volume down|sound down|a little quieter|turn down the volume)$/i.test(text)) {
    return (await executeTool('set_volume', { action: 'down' }, ctx)).speech;
  }
  if (/^(?:mute|mute (?:the )?(?:sound|volume|audio|pc|computer)|toggle mute|unmute|unmute (?:the )?(?:sound|volume|audio))$/i.test(text)) {
    return (await executeTool('set_volume', { action: 'mute' }, ctx)).speech;
  }

  // Brightness
  if ((m = text.match(/^(?:set\s+)?(?:the\s+)?(?:screen\s+|display\s+)?brightness\s+(?:to\s+)?(\d{1,3})\s*%?$/i))) {
    return (await executeTool('set_brightness', { action: 'set', level: Number(m[1]) }, ctx)).speech;
  }
  m = matchAny(text, [
    /^(?:(?:turn|put|set)\s+)?(?:the\s+)?(?:screen\s+|display\s+)?brightness\s+(up|down)$/i,
    /^(?:(?:turn|make)\s+)?(?:the\s+)?(?:screen|display)\s+(brighter|dimmer)$/i,
    /^(increase|raise|lower|decrease|turn up|turn down)\s+(?:the\s+)?(?:screen\s+|display\s+)?brightness$/i,
  ]);
  if (m) {
    const action = m[1] ? (/up|brighter|increase|raise/i.test(m[1]) ? 'up' : 'down') : (/up|brighter|increase|raise/i.test(text) ? 'up' : 'down');
    const result = await executeTool('set_brightness', { action }, ctx);
    return result.speech;
  }
  if (/^(?:brighter|dimmer)$/i.test(text)) {
    return (await executeTool('set_brightness', { action: /brighter/i.test(text) ? 'up' : 'down' }, ctx)).speech;
  }
  return null;
}

async function stepSystem(text, ctx) {
  // Lock screen
  if (/^(?:lock|secure)\s+(?:the\s+|my\s+)?(?:screen|pc|computer|workstation|system|it)$/i.test(text) || /^(?:lock it|lock)$/i.test(text)) {
    return (await executeTool('lock_screen', {}, ctx)).speech;
  }

  // Screenshot
  if (/^(?:take|capture|grab|snap)\s+(?:a\s+)?(?:screenshot|screen\s?shot|screen capture|snapshot)(?:\s+of\s+(?:the\s+|my\s+)?screen)?$/i.test(text) || /^(?:screenshot|capture screen)$/i.test(text)) {
    return (await executeTool('take_screenshot', {}, ctx)).speech;
  }

  // Clipboard
  if (/^(?:what(?:'s| is)\s+(?:on|in)\s+(?:my\s+|the\s+)?clipboard|read\s+(?:my\s+|the\s+)?clipboard|show\s+(?:my\s+|the\s+)?clipboard)$/i.test(text)) {
    return (await executeTool('read_clipboard', {}, ctx)).speech;
  }
  let m = text.match(/^(?:copy|put|write)\s+(.+?)\s+(?:to|into|onto|on)\s+(?:my\s+|the\s+)?clipboard$/i)
    || text.match(/^set\s+(?:my\s+|the\s+)?clipboard\s+to\s+(.+)$/i)
    || text.match(/^copy\s*:\s*(.+)$/i);
  if (m) {
    const result = await executeTool('write_clipboard', { text: m[1].trim().replace(/^["']|["']$/g, '') }, ctx);
    return result.speech;
  }

  // Open URL
  m = text.match(/^(?:open|go to|visit|browse(?: to)?|pull up)\s+((?:https?:\/\/|www\.)[^\s]+|(?:[a-z0-9-]+\.)+(?:com|org|net|io|dev|ai|co|app|edu|gov|me|tv|gg|uk|de|fr|ca|au)(?:\/[^\s]*)?)$/i);
  if (m) {
    const result = await executeTool('open_url', { url: m[1] }, ctx);
    return result.speech;
  }

  // Date/time
  if (/^(?:what(?:'s| is)\s+(?:the\s+)?(?:time|date|date and time|time and date)|what time is it|what day is it|tell me the time|current time|today(?:'s)? date|date and time|time and date)$/i.test(text)) {
    const info = getSystemInfo();
    if (/date and time|time and date/i.test(text)) return `It's ${info.time} on ${info.date}, sir.`;
    if (/time/i.test(text) && !/date|day/i.test(text)) return `It's ${info.time}, sir.`;
    return `Today is ${info.date}, sir.`;
  }

  // System status
  if (/^(?:system (?:status|info|report)|status report|diagnostics?|how(?:'s| is) (?:the )?(?:system|pc|computer) (?:doing|running))$/i.test(text)) {
    const result = await executeTool('get_system_info', {}, ctx);
    const d = result.data || {};
    return `All systems nominal, sir. It's ${d.time || 'now'}, with ${d.cpuCount || 'several'} CPU cores and about ${d.freeMemoryGb ?? '?'} gigabytes of memory free.`;
  }

  return null;
}

async function stepShell(text, ctx) {
  const explicit = text.match(/^(?:run|execute)\s+(?:a\s+)?(?:(powershell|pwsh|cmd|bash|zsh|sh)\s+)?(?:shell\s+command|terminal command|command|script)\s*(?:[:\-]\s*|\s+)?(.+)$/i);
  let command = '';
  let shell = '';
  if (explicit) {
    shell = (explicit[1] || '').toLowerCase();
    command = explicit[2].trim().replace(/^["']|["']$/g, '');
  } else {
    const inline = text.match(/^(?:run|execute)\s+(?:(powershell|pwsh|cmd|bash|zsh|sh)\s+)?(.+)$/i);
    if (inline) {
      const candidate = inline[2].trim();
      const firstWord = candidate.split(/\s+/)[0] || '';
      const knownCommand = /^(?:ipconfig|whoami|hostname|systeminfo|date|echo|ls|dir|pwd|ping|curl|node|python3?|git|npm|npx|Get-[A-Za-z]+|[A-Za-z0-9_.-]+\.exe)$/i;
      // "run powershell Get-Date" without the word command.
      if (inline[1]) {
        shell = inline[1].toLowerCase();
        command = candidate;
      } else if (knownCommand.test(firstWord) && !/^run\s+(?:[A-Z][a-z]+\s*)+$/.test(text) && !/^(?:chrome|discord|spotify|steam|notepad|edge|code)$/i.test(firstWord)) {
        command = candidate;
      } else {
        return null;
      }
    }
  }
  if (!command) return null;
  const result = await executeTool('run_shell', { command, shell }, ctx);
  if (result.pendingAction) return result.speech;
  if (!result.ok) return result.speech;
  const stdout = String(result.data?.stdout || '').trim();
  if (!stdout) return 'Done, sir.';
  const clean = oneLine(stdout, 340);
  return `${clean}`;
}

async function stepFiles(text, ctx) {
  const m = text.match(
    /^(?:search(?:\s+(?:my\s+)?(?:pc|computer|files?))?\s+for|find(?:\s+(?:me\s+)?(?:a\s+|the\s+)?(?:file|folder|directory))?|locate|look\s+for)\s+(?:a\s+|the\s+)?(?:file|folder|directory)?\s*(?:named|called|for)?\s*(.+)$/i
  );
  if (!m) return null;
  if (/email|mail|inbox/i.test(m[1]) && /^find\b/i.test(text) && !/file|folder|directory/i.test(text)) return null;
  const query = m[1].trim().replace(/^["']|["']$/g, '').replace(/[?.!]+$/, '');
  if (!query) return 'What file should I look for, sir?';
  const result = await executeTool('search_files', { query }, ctx);
  if (!result.ok) return result.speech;
  const results = result.data?.results || [];
  if (!results.length) return `I couldn't find anything called ${query}, sir.`;
  const names = results.slice(0, 3).map((r) => `${r.name}${r.isDir ? ', a folder' : ''} in ${r.folder}`);
  return `I found ${results.length} match${results.length === 1 ? '' : 'es'}, sir. ${names.join('; ')}.`;
}

async function stepApps(text, ctx) {
  // Rescan index
  if (/^(?:re)?scan\s+(?:my\s+|the\s+)?(?:apps?|applications?|games?|pc|computer|programs?)$/i.test(text) || /^refresh\s+(?:the\s+)?app index$/i.test(text)) {
    return (await executeTool('scan_apps', {}, ctx)).speech;
  }

  // List apps/games
  if (/^(?:list|show|what(?:'s| is| are)?|which)?\s*(?:all\s+)?(?:my\s+|the\s+|installed\s+)?(?:apps?|applications?|programs?|games?)(?:\s+(?:are|do i have|have i got|installed|on (?:my|this) (?:pc|computer)))*\s*\??$/i.test(text)) {
    const kind = /\b(?:games?|titles?)\b/i.test(text) && !/\b(?:apps?|applications?|programs?)\b/i.test(text) ? 'game' : '';
    const result = await executeTool('list_apps', { kind }, ctx);
    return result.speech;
  }

  // Close app
  let m = text.match(/^(?:close|quit|exit|kill|stop)\s+(.+)$/i);
  if (m) {
    let name = m[1].trim().replace(/\s+(?:for me|please|now)$/i, '');
    name = name.replace(/^(?:the\s+)?(?:app|game|application|program)\s+(?:called\s+|named\s+)?/i, '').trim();
    if (/^(?:talking|speaking|your voice|the voice|it)$/i.test(name)) return 'As you wish, sir.';
    const result = await executeTool('close_app', { app: name }, ctx);
    return result.speech;
  }

  // Open/launch app
  m = text.match(/^(?:open|launch|start|fire up|bring up|run)\s+(.+)$/i);
  if (m) {
    let name = m[1].trim().replace(/\s+(?:for me|please|now)$/i, '').replace(/^["']|["']$/g, '');
    name = name.replace(/^(?:the\s+)?(?:app|application|program|game)\s+(?:called\s+|named\s+)?/i, '').trim();
    if (!name) return 'Which app should I open, sir?';
    const result = await executeTool('open_app', { app: name }, ctx);
    return result.speech;
  }

  return null;
}

async function stepMemoryQuery(text, ctx) {
  if (/^(?:what do you remember|show (?:me )?(?:your |my )?memories|list (?:your |my )?memories|recall (?:your )?memories|what have you remembered)$/i.test(text)) {
    const result = await executeTool('recall_memory', {}, ctx);
    return result.speech;
  }
  return null;
}

function stepSocial(text, isSingle) {
  if (!isSingle) return null;
  const lower = text.toLowerCase();
  if (/^(?:hello|hi|hey|yo|good (?:morning|afternoon|evening)|greetings|jarvis)$/i.test(text)) {
    return `${timeOfDayGreeting()}, sir. All systems are online. How may I help?`;
  }
  if (/^(?:thanks|thank you|thank you jarvis|cheers|appreciate it|nice work|well done)$/i.test(text)) {
    return 'Always a pleasure, sir.';
  }
  if (/^(?:who are you|what are you|introduce yourself)$/i.test(text)) {
    return "I'm J.A.R.V.I.S., your local assistant, sir. I launch apps and games, manage your inbox, control this PC, and keep track of what matters to you.";
  }
  if (/^(?:what can you do|help|what are your capabilities|commands|show commands)$/i.test(lower)) {
    return "I can open or close apps and games, read and draft email, take screenshots, adjust volume and brightness, lock the PC, use the clipboard, search files, run shell commands, and remember preferences. Just ask in plain English, sir.";
  }
  if (/^(?:stop talking|be quiet|silence|shut up)$/i.test(text)) return 'As you wish, sir.';
  return null;
}

async function handleOfflineStep(step, ctx, isSingle) {
  const text = step.trim().replace(/[.!?]+$/g, '').trim();
  if (!text) return null;

  const social = stepSocial(text, isSingle);
  if (social) return social;

  let out;
  out = await stepRemember(text, ctx);
  if (out) return out;
  out = await stepMemoryQuery(text, ctx);
  if (out) return out;
  out = await stepEmail(text, ctx);
  if (out) return out;
  out = await stepSystem(text, ctx);
  if (out) return out;
  out = await stepVolumeBrightness(text, ctx);
  if (out) return out;
  out = await stepShell(text, ctx);
  if (out) return out;
  out = await stepFiles(text, ctx);
  if (out) return out;
  out = await stepApps(text, ctx);
  if (out) return out;
  return null;
}

async function collectOfflineSteps(steps, ctx) {
  const outputs = [];
  for (let i = 0; i < steps.length; i += 1) {
    let spoken;
    try {
      spoken = await handleOfflineStep(steps[i], ctx, steps.length === 1);
    } catch (error) {
      spoken = `That step ran into a problem, sir. ${oneLine(error.message, 180)}`;
    }
    if (spoken) outputs.push(spoken);
  }
  return outputs;
}

/** Fast path for a single everyday command. Returns null when the model is needed. */
async function tryOfflineTurn(clean, ctx) {
  const steps = splitCommandChain(clean);
  if (steps.length !== 1) return null;
  const outputs = await collectOfflineSteps(steps, ctx);
  if (!outputs.length) return null;
  return { content: sanitizeSpokenText(outputs.join(' ')), provider: 'offline' };
}

async function runOfflineTurn(clean, ctx, { note = '' } = {}) {
  const steps = splitCommandChain(clean);
  let outputs = [];
  if (steps.length === 1) {
    const quick = await tryOfflineTurn(clean, ctx);
    if (quick) return quick;
  } else {
    outputs = await collectOfflineSteps(steps, ctx);
    if (outputs.length) {
      return {
        content: sanitizeSpokenText(outputs.join(' ')),
        provider: note ? 'offline-fallback' : 'offline',
      };
    }
  }
  return {
    content:
      "I didn't catch an offline command I can run, sir. Connect a local model or API in Settings for open-ended requests, or ask me to open an app, check email, take a screenshot, or control the system.",
    provider: 'offline',
  };
}

/* ── LLM tool-calling loop ────────────────────────────────────────────────── */
async function runLlmTurn(clean, history, settings, ctx, llm) {
  const system = buildSystemPrompt(settings);
  const messages = [
    { role: 'system', content: system },
    ...history.slice(-14).map((m) => ({ role: m.role === 'assistant' ? 'assistant' : 'user', content: m.content })),
    { role: 'user', content: clean },
  ];

  for (let round = 0; round < 8; round += 1) {
    const reply = await callLlm(messages, TOOL_DEFINITIONS, llm);
    const calls = Array.isArray(reply.tool_calls) ? reply.tool_calls : [];
    if (!calls.length) {
      const text = sanitizeSpokenText(stripThinkingTags(reply.content));
      return {
        content: text || 'Done, sir.',
        provider: llm.provider,
      };
    }
    const normalized = calls.map((call, index) => ({
      ...call,
      id: call.id || `call_${round}_${index}`,
      type: call.type || 'function',
    }));
    messages.push({ role: 'assistant', content: reply.content || '', tool_calls: normalized });
    for (const call of normalized) {
      const name = call.function?.name || '';
      let args = {};
      const rawArgs = call.function?.arguments;
      if (typeof rawArgs === 'string' && rawArgs.trim()) {
        try {
          args = JSON.parse(rawArgs);
        } catch {
          args = {};
        }
      } else if (rawArgs && typeof rawArgs === 'object') {
        args = rawArgs;
      }
      const result = await executeTool(name, args, ctx);
      messages.push({
        role: 'tool',
        tool_call_id: call.id,
        name,
        content: toolResultForModel(result),
      });
    }
  }

  const summaries = (ctx.steps || []).map((s) => s.summary).filter(Boolean);
  return {
    content: sanitizeSpokenText(summaries.length ? summaries.slice(-4).join(' ') : 'I completed the steps, sir.'),
    provider: llm.provider,
  };
}

/* ── Main entry point ─────────────────────────────────────────────────────── */
export async function processMessage(rawText, { source = 'text' } = {}) {
  const clean = String(rawText || '').replace(/\s+/g, ' ').trim().slice(0, 4000);
  if (!clean) {
    const error = new Error('Message is empty.');
    error.status = 400;
    throw error;
  }

  const settings = getFullSettings();
  const history = recentMessages(16);
  const userMessage = addMessage('user', clean, { source });
  broadcast({ type: 'message', message: userMessage });

  // A confirmation or cancellation applies to the current pending action before anything else.
  const intent = detectConfirmIntent(clean);
  const pendingBefore = getLatestPending();
  if (intent && pendingBefore) {
    const target =
      intent.kind === 'confirm' && intent.wantsEmail
        ? getLatestPending('send_email') || pendingBefore
        : pendingBefore;
    if (intent.kind === 'confirm') {
      const result = await confirmAction(target.id);
      if (result.ok && result.message) {
        return {
          userMessage,
          message: result.message,
          pendingAction: getLatestPending(),
          pendingActions: getOpenPendingActions(),
          provider: 'confirmation',
          mailtoUrl: result.mailtoUrl || null,
          steps: result.message.steps || [],
        };
      }
      if (!result.ok) {
        const message = addMessage('assistant', sanitizeSpokenText(result.speech), {
          steps: [{ tool: 'confirm_action', ok: false, pending: true, summary: truncateSpeech(result.speech, 170) }],
          provider: 'confirmation',
        });
        broadcast({ type: 'message', message });
        return {
          userMessage,
          message,
          pendingAction: getLatestPending(),
          pendingActions: getOpenPendingActions(),
          provider: 'confirmation',
          steps: message.steps,
        };
      }
    } else {
      const result = await cancelAction(target.id);
      return {
        userMessage,
        message: result.message,
        pendingAction: getLatestPending(),
        pendingActions: getOpenPendingActions(),
        provider: 'confirmation',
        steps: result.message.steps || [],
      };
    }
  }

  if (intent && !pendingBefore) {
    const content =
      intent.kind === 'confirm'
        ? "There's nothing waiting for confirmation, sir."
        : "There's nothing to cancel, sir.";
    const message = addMessage('assistant', content, { steps: [], provider: 'confirmation' });
    broadcast({ type: 'message', message });
    return {
      userMessage,
      message,
      pendingAction: null,
      pendingActions: getOpenPendingActions(),
      provider: 'confirmation',
      steps: [],
    };
  }

  const ctx = { settings, source, steps: [], lastPending: null, mailtoUrl: null };
  const llm = resolveLlmConfig(settings);
  let turn;
  let warning = null;

  if (llm.provider !== 'offline' && llm.configured) {
    // Everyday commands skip the model, so they answer at once.
    const quick = await tryOfflineTurn(clean, ctx);
    if (quick) {
      turn = quick;
    } else {
      try {
        turn = await runLlmTurn(clean, history, settings, ctx, llm);
      } catch (error) {
        warning = oneLine(error.message || 'Language model failed', 200);
        logActivity({ type: 'assistant', title: 'Model fallback', detail: `${warning} Using the built-in router.`, status: 'error' });
        turn = await runOfflineTurn(clean, ctx, { note: warning });
        turn.provider = 'offline-fallback';
      }
    }
  } else {
    if (llm.provider !== 'offline' && !llm.configured) {
      warning = 'The selected language model is not fully configured. Using the built-in router.';
    }
    turn = await runOfflineTurn(clean, ctx);
  }

  const content = sanitizeSpokenText(turn.content) || 'Done, sir.';
  const message = addMessage('assistant', content, { steps: ctx.steps, provider: turn.provider });
  broadcast({ type: 'message', message });

  return {
    userMessage,
    message,
    pendingAction: getLatestPending(),
    pendingActions: getOpenPendingActions(),
    provider: turn.provider,
    warning,
    mailtoUrl: ctx.mailtoUrl || null,
    steps: ctx.steps,
  };
}

export { detectConfirmIntent as _detectConfirmIntent, emailSpeech as _emailSpeech };
