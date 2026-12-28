import { getState, listMemories, setState, upsertMemory } from '../db.js';
import { logActivity } from '../activity.js';
import { truncateSpeech } from '../text.js';
import { getFullSettings } from '../settings.js';
import {
  closeApp,
  launchApp,
  listAppsForSpeech,
  rescanApps,
} from './apps.js';
import { listMessages, newDraft, sendDraft } from './email.js';
import {
  getSystemInfo,
  isDangerousCommand,
  lockScreen,
  oneLine,
  openUrl,
  readClipboard,
  runShell,
  setBrightness,
  setVolume,
  takeScreenshot,
  writeClipboard,
} from './system.js';
import { searchFiles as searchFilesService } from './files.js';
import { createPendingAction } from './actions.js';

const str = (value, max = 2000) => (typeof value === 'string' ? value.trim().slice(0, max) : '');
const int = (value, fallback, min, max) => {
  const n = Number(value);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(max, Math.max(min, Math.round(n)));
};

function slimMessage(message, index = 0) {
  return {
    uid: message.uid,
    messageId: message.messageId,
    from: message.from,
    to: message.to,
    subject: message.subject,
    date: message.date,
    preview: message.preview,
    body: index < 3 ? message.body : message.preview,
  };
}

async function handleListEmails(args) {
  const limit = int(args.limit, 5, 1, 10);
  const from = str(args.from, 120);
  const query = str(args.query, 160);
  const result = await listMessages({ limit, from, query });
  if (!result.ok) return { ok: false, speech: result.speech, data: { messages: [], notConfigured: !!result.notConfigured } };
  const modelMessages = result.messages.map(slimMessage);
  if (modelMessages.length) {
    const latest = modelMessages[0];
    setState('lastEmail', {
      uid: latest.uid,
      messageId: latest.messageId,
      from: latest.from,
      subject: latest.subject,
      date: latest.date,
      preview: latest.preview,
    });
  }
  return {
    ok: true,
    speech: result.speech,
    data: {
      messages: modelMessages,
      count: modelMessages.length,
      latest: modelMessages[0] || null,
      lastEmail: getState('lastEmail', null),
    },
  };
}

async function handleDraftEmail(args, ctx) {
  const to = str(args.to, 180);
  const subject = str(args.subject, 240) || 'Quick note';
  const body = str(args.body, 8000);
  const recipientName = str(args.recipient_name, 80);
  const inReplyTo = str(args.in_reply_to, 300);
  const references = str(args.references, 600) || inReplyTo;
  if (!/^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$/.test(to)) {
    return { ok: false, speech: "That email address doesn't look right, sir. Please give me the full address." };
  }
  if (!body) {
    return { ok: false, speech: 'What would you like the email to say, sir?' };
  }

  const draft = newDraft({ to, subject, body, inReplyTo, references, recipientName });
  const label = recipientName || to.split('@')[0];
  const kind = inReplyTo ? 'reply' : 'email';

  if (ctx.settings.autoSendEmails) {
    const sent = await sendDraft(draft.id);
    if (sent.ok) {
      return {
        ok: true,
        speech: sent.speech,
        mailtoUrl: sent.mailtoUrl || null,
        data: { draftId: draft.id, mode: sent.mode, autoSent: true, mailtoUrl: sent.mailtoUrl || null, to, subject },
      };
    }
    return { ok: false, speech: sent.speech, data: { draftId: draft.id, autoSent: true, failed: true } };
  }

  const summary = `${inReplyTo ? 'Send reply' : 'Send email'} to ${label} (${to}) — ${subject}`;
  const pending = createPendingAction({
    type: 'send_email',
    payload: { draftId: draft.id },
    summary,
    detail: body.slice(0, 700),
  });
  logActivity({
    type: 'email',
    title: inReplyTo ? 'Reply drafted' : 'Email drafted',
    detail: `To ${to} · ${subject} · awaiting confirmation`,
    status: 'pending',
    meta: { draftId: draft.id, pendingId: pending.id },
  });
  return {
    ok: true,
    pendingAction: pending,
    speech: `${inReplyTo ? 'Drafted the reply to' : 'Drafted the email to'} ${label} — ready to send, sir?`,
    data: { draftId: draft.id, pendingId: pending.id, to, subject, mode: 'pending_confirmation' },
  };
}

/* ── Tool definitions (OpenAI function-calling schema) ────────────────────── */
export const TOOL_DEFINITIONS = [
  {
    type: 'function',
    function: {
      name: 'open_app',
      description: 'Launch an installed application or game on the local PC by name (for example Epic Games, Chrome, Discord, VS Code, Spotify, File Explorer, or an Epic/Steam game).',
      parameters: {
        type: 'object',
        properties: { app: { type: 'string', description: 'App or game name, e.g. "Epic Games Launcher" or "Chrome".' } },
        required: ['app'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'close_app',
      description: 'Close a running desktop app by name.',
      parameters: {
        type: 'object',
        properties: { app: { type: 'string', description: 'App name to close.' } },
        required: ['app'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'list_apps',
      description: 'List indexed installed apps and games, optionally filtered by name or kind.',
      parameters: {
        type: 'object',
        properties: {
          query: { type: 'string', description: 'Optional text filter.' },
          kind: { type: 'string', enum: ['app', 'game'], description: 'Optional kind filter.' },
        },
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'scan_apps',
      description: 'Rescan the PC for installed applications, Start Menu shortcuts, Epic Games, and Steam games.',
      parameters: { type: 'object', properties: {} },
    },
  },
  {
    type: 'function',
    function: {
      name: 'list_emails',
      description: 'Read the newest inbox emails or search the inbox. Use this before drafting a reply unless the user already gave a recipient address. Never marks messages read.',
      parameters: {
        type: 'object',
        properties: {
          limit: { type: 'integer', description: 'How many messages to fetch (1-10). Use 1 for "latest email".' },
          from: { type: 'string', description: 'Filter by sender name or email address.' },
          query: { type: 'string', description: 'Search text across sender, subject, and body.' },
        },
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'summarize_thread',
      description: 'Fetch a set of related emails or a thread about a person/topic so you can summarize it.',
      parameters: {
        type: 'object',
        properties: {
          query: { type: 'string', description: 'Sender name, subject, or topic of the thread.' },
          limit: { type: 'integer', description: 'Maximum messages to pull (1-8).' },
        },
        required: ['query'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'draft_email',
      description: 'Compose an email or reply and save it as a draft. By default the HUD asks the user to confirm sending; with auto-send enabled it sends immediately. For a reply, pass the original from address as "to", subject "Re: ...", and in_reply_to/references from list_emails.',
      parameters: {
        type: 'object',
        properties: {
          to: { type: 'string', description: 'Recipient email address.' },
          subject: { type: 'string', description: 'Subject line.' },
          body: { type: 'string', description: 'Plain-text message body.' },
          recipient_name: { type: 'string', description: 'Recipient display name, if known.' },
          in_reply_to: { type: 'string', description: 'Message-ID of the email being replied to.' },
          references: { type: 'string', description: 'References header for a reply.' },
        },
        required: ['to', 'subject', 'body'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'set_volume',
      description: 'Change system audio volume: up, down, or toggle mute.',
      parameters: {
        type: 'object',
        properties: { action: { type: 'string', enum: ['up', 'down', 'mute'] } },
        required: ['action'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'set_brightness',
      description: 'Raise, lower, or set display brightness.',
      parameters: {
        type: 'object',
        properties: {
          action: { type: 'string', enum: ['up', 'down', 'set'] },
          level: { type: 'integer', description: 'Brightness 0-100 when action is "set".' },
        },
        required: ['action'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'lock_screen',
      description: 'Lock the computer workstation.',
      parameters: { type: 'object', properties: {} },
    },
  },
  {
    type: 'function',
    function: {
      name: 'take_screenshot',
      description: 'Capture the current screen and save it locally. The HUD activity feed shows a preview.',
      parameters: { type: 'object', properties: {} },
    },
  },
  {
    type: 'function',
    function: {
      name: 'read_clipboard',
      description: 'Read the current clipboard text.',
      parameters: { type: 'object', properties: {} },
    },
  },
  {
    type: 'function',
    function: {
      name: 'write_clipboard',
      description: 'Replace the clipboard text.',
      parameters: {
        type: 'object',
        properties: { text: { type: 'string' } },
        required: ['text'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'open_url',
      description: 'Open an http or https URL in the default browser.',
      parameters: {
        type: 'object',
        properties: { url: { type: 'string' } },
        required: ['url'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'search_files',
      description: 'Search local folders (Home, Desktop, Documents, Downloads, or configured roots) for files or folders by name.',
      parameters: {
        type: 'object',
        properties: {
          query: { type: 'string', description: 'File or folder name or words in the name.' },
          limit: { type: 'integer', description: 'Maximum results (default 12).' },
        },
        required: ['query'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'run_shell',
      description: 'Run a shell command on the PC (PowerShell on Windows, bash/zsh on macOS/Linux, or the requested shell). Destructive commands are held for confirmation when the safety toggle is on.',
      parameters: {
        type: 'object',
        properties: {
          command: { type: 'string', description: 'Exact command or script to run.' },
          shell: { type: 'string', enum: ['powershell', 'cmd', 'bash', 'zsh', 'sh'], description: 'Optional shell selection.' },
        },
        required: ['command'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'remember',
      description: 'Store a durable user preference, fact, or favorite in local memory for future sessions.',
      parameters: {
        type: 'object',
        properties: {
          fact: { type: 'string', description: 'The fact to remember, written as a short statement.' },
          topic: { type: 'string', description: 'Optional short topic key, e.g. "favorite browser".' },
        },
        required: ['fact'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'recall_memory',
      description: 'Read saved memories and user preferences.',
      parameters: { type: 'object', properties: {} },
    },
  },
  {
    type: 'function',
    function: {
      name: 'get_system_info',
      description: 'Get current local time, date, hostname, OS, memory, and uptime.',
      parameters: { type: 'object', properties: {} },
    },
  },
];

/* ── Tool handlers ────────────────────────────────────────────────────────── */
const HANDLERS = {
  async open_app(args) {
    const app = str(args.app, 120) || str(args.name, 120);
    if (!app) return { ok: false, speech: 'Which app should I open, sir?' };
    return launchApp(app);
  },

  async close_app(args) {
    const app = str(args.app, 120) || str(args.name, 120);
    if (!app) return { ok: false, speech: 'Which app should I close, sir?' };
    return closeApp(app);
  },

  async list_apps(args) {
    const kind = args.kind === 'game' || args.kind === 'app' ? args.kind : '';
    const result = await listAppsForSpeech({ query: str(args.query, 80), kind });
    return {
      ok: true,
      speech: result.speech,
      data: { total: result.total, apps: result.apps },
    };
  },

  async scan_apps() {
    const info = await rescanApps();
    const count = info.count || 0;
    return {
      ok: !!info.ok,
      speech: info.ok
        ? `Rescanned, sir. I found ${count} app${count === 1 ? '' : 's'} and games.`
        : `The scan ran into a problem, sir. ${info.error || 'Unknown error'}`,
      data: info,
    };
  },

  async list_emails(args) {
    return handleListEmails(args || {});
  },

  async summarize_thread(args) {
    const query = str(args.query, 160);
    const limit = int(args.limit, 6, 1, 8);
    if (!query) return { ok: false, speech: 'Which thread should I summarize, sir?' };
    const result = await listMessages({ limit, query });
    if (!result.ok) return { ok: false, speech: result.speech, data: { messages: [] } };
    const messages = result.messages.map(slimMessage);
    if (messages.length) {
      const latest = messages[0];
      setState('lastEmail', {
        uid: latest.uid,
        messageId: latest.messageId,
        from: latest.from,
        subject: latest.subject,
        date: latest.date,
        preview: latest.preview,
      });
    }
    return {
      ok: true,
      speech: messages.length
        ? `I pulled up ${messages.length} message${messages.length === 1 ? '' : 's'} about ${query}, sir.`
        : `I couldn't find a thread about ${query}, sir.`,
      data: {
        messages: [...messages].sort((a, b) => new Date(a.date) - new Date(b.date)),
        count: messages.length,
        lastEmail: getState('lastEmail', null),
      },
    };
  },

  async draft_email(args, ctx) {
    return handleDraftEmail(args || {}, ctx);
  },

  async set_volume(args) {
    const action = ['up', 'down', 'mute'].includes(args.action) ? args.action : 'up';
    try {
      await setVolume(action);
      logActivity({ type: 'system', title: `Volume ${action}`, detail: 'System audio adjusted', status: 'ok', meta: { action } });
      const speech = action === 'up' ? 'Volume up, sir.' : action === 'down' ? 'Volume down, sir.' : 'Toggled mute, sir.';
      return { ok: true, speech, data: { action } };
    } catch (error) {
      const detail = oneLine(error.message, 220);
      logActivity({ type: 'system', title: 'Volume control failed', detail, status: 'error' });
      return { ok: false, speech: `I couldn't change the volume, sir. ${detail}`, data: { error: detail } };
    }
  },

  async set_brightness(args) {
    const action = ['up', 'down', 'set'].includes(args.action) ? args.action : 'up';
    const level = args.level === undefined || args.level === null ? null : int(args.level, 50, 0, 100);
    try {
      const result = await setBrightness({ action, level });
      logActivity({
        type: 'system',
        title: 'Brightness adjusted',
        detail: result.level !== null && result.level !== undefined ? `${result.level}%` : `Turned ${action}`,
        status: 'ok',
      });
      const speech = action === 'set' && Number.isFinite(Number(result.level))
        ? `Brightness set to ${result.level} percent, sir.`
        : action === 'up'
          ? 'Brightened the display, sir.'
          : 'Dimmed the display, sir.';
      return { ok: true, speech, data: result };
    } catch (error) {
      const detail = oneLine(error.message, 220);
      logActivity({ type: 'system', title: 'Brightness control failed', detail, status: 'error' });
      return { ok: false, speech: `I couldn't change the brightness, sir. ${detail}`, data: { error: detail } };
    }
  },

  async lock_screen() {
    try {
      await lockScreen();
      logActivity({ type: 'system', title: 'Workstation locked', detail: 'Screen lock requested', status: 'ok' });
      return { ok: true, speech: 'Locking the screen now, sir.' };
    } catch (error) {
      const detail = oneLine(error.message, 220);
      logActivity({ type: 'system', title: 'Lock screen failed', detail, status: 'error' });
      return { ok: false, speech: `I couldn't lock the screen, sir. ${detail}`, data: { error: detail } };
    }
  },

  async take_screenshot() {
    try {
      const shot = await takeScreenshot();
      logActivity({
        type: 'system',
        title: 'Screenshot captured',
        detail: shot.filename,
        status: 'ok',
        meta: { imageUrl: shot.url, filename: shot.filename },
      });
      return {
        ok: true,
        speech: 'Captured, sir. The screenshot is in the activity feed.',
        data: { url: shot.url, filename: shot.filename },
      };
    } catch (error) {
      const detail = oneLine(error.message, 220);
      logActivity({ type: 'system', title: 'Screenshot failed', detail, status: 'error' });
      return { ok: false, speech: `I couldn't take a screenshot, sir. ${detail}`, data: { error: detail } };
    }
  },

  async read_clipboard() {
    try {
      const text = await readClipboard();
      logActivity({ type: 'clipboard', title: 'Clipboard read', detail: `${text.length} characters`, status: 'ok' });
      const clipped = text.slice(0, 4000);
      const speech = !clipped.trim()
        ? 'Your clipboard is empty, sir.'
        : `Your clipboard says: ${truncateSpeech(oneLine(clipped, 330), 330)}`;
      return { ok: true, speech, data: { text: clipped, length: text.length } };
    } catch (error) {
      const detail = oneLine(error.message, 200);
      logActivity({ type: 'clipboard', title: 'Clipboard read failed', detail, status: 'error' });
      return { ok: false, speech: `I couldn't read the clipboard, sir. ${detail}`, data: { error: detail } };
    }
  },

  async write_clipboard(args) {
    const text = typeof args.text === 'string' ? args.text : '';
    if (!text.trim()) return { ok: false, speech: 'What should I copy to the clipboard, sir?' };
    try {
      await writeClipboard(text);
      logActivity({ type: 'clipboard', title: 'Copied to clipboard', detail: `${text.length} characters`, status: 'ok' });
      return { ok: true, speech: 'Copied to your clipboard, sir.', data: { length: text.length } };
    } catch (error) {
      const detail = oneLine(error.message, 200);
      logActivity({ type: 'clipboard', title: 'Clipboard write failed', detail, status: 'error' });
      return { ok: false, speech: `I couldn't write to the clipboard, sir. ${detail}`, data: { error: detail } };
    }
  },

  async open_url(args) {
    try {
      const result = await openUrl(args.url);
      logActivity({ type: 'system', title: 'Opened link', detail: result.domain, status: 'ok', meta: { domain: result.domain } });
      return { ok: true, speech: 'Opening it now, sir.', data: result };
    } catch (error) {
      const detail = oneLine(error.message, 200);
      logActivity({ type: 'system', title: 'Could not open link', detail, status: 'error' });
      return { ok: false, speech: `I couldn't open that link, sir. ${detail}`, data: { error: detail } };
    }
  },

  async search_files(args, ctx) {
    const query = str(args.query, 120);
    const limit = int(args.limit, 12, 1, 30);
    if (!query) return { ok: false, speech: 'What file should I look for, sir?' };
    try {
      const result = await searchFilesService(query, {
        roots: ctx.settings?.searchRoots || [],
        limit,
      });
      const count = result.results.length;
      logActivity({
        type: 'files',
        title: count ? `Found ${count} match${count === 1 ? '' : 'es'}` : 'No files found',
        detail: `"${query}" · searched ${result.searched} entries in ${result.elapsedMs} ms`,
        status: count ? 'ok' : 'info',
        meta: { query, count },
      });
      return {
        ok: true,
        speech: count
          ? `Found ${count} match${count === 1 ? '' : 'es'} for ${query}, sir.`
          : `I couldn't find anything called ${query}, sir.`,
        data: { query, results: result.results, truncated: result.truncated, searched: result.searched },
      };
    } catch (error) {
      const detail = oneLine(error.message, 200);
      logActivity({ type: 'files', title: 'File search failed', detail, status: 'error' });
      return { ok: false, speech: `The file search failed, sir. ${detail}`, data: { error: detail } };
    }
  },

  async run_shell(args, ctx) {
    const command = str(args.command, 4000);
    const shell = str(args.shell, 20).toLowerCase();
    if (!command) return { ok: false, speech: 'There was no command to run, sir.' };
    if (ctx.settings?.confirmDestructive && isDangerousCommand(command)) {
      const pending = createPendingAction({
        type: 'run_shell',
        payload: { command, shell },
        summary: `Run shell command: ${oneLine(command, 100)}`,
        detail: command.slice(0, 600),
      });
      logActivity({
        type: 'safety',
        title: 'Command needs confirmation',
        detail: oneLine(command, 110),
        status: 'pending',
        meta: { pendingId: pending.id },
      });
      return {
        ok: false,
        pendingAction: pending,
        speech: "That command can delete or change system data. Confirm it, and I'll run it, sir.",
        data: { pendingConfirmation: true, actionId: pending.id },
      };
    }
    const result = await runShell(command, shell);
    logActivity({
      type: 'shell',
      title: result.ok ? 'Shell command run' : 'Shell command failed',
      detail: oneLine(command, 110),
      status: result.ok ? 'ok' : 'error',
    });
    return {
      ok: result.ok,
      speech: result.speech,
      data: {
        stdout: (result.stdout || '').slice(0, 5000),
        stderr: (result.stderr || '').slice(0, 2000),
        exitCode: result.exitCode,
        timedOut: result.timedOut,
        shell: result.shell,
      },
    };
  },

  async remember(args) {
    const fact = str(args.fact || args.value, 800);
    if (!fact) return { ok: false, speech: 'What should I remember, sir?' };
    const topic = str(args.topic, 60);
    const slug = fact.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 42) || 'note';
    const key = topic
      ? `topic:${topic.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '')}`
      : `note:${slug}`;
    const memory = upsertMemory({ key, value: fact, kind: topic ? 'preference' : 'note' });
    logActivity({
      type: 'memory',
      title: 'Memory saved',
      detail: truncateSpeech(fact, 110),
      status: 'ok',
      meta: { memoryId: memory.id, key: memory.key },
    });
    return {
      ok: true,
      speech: "Noted, sir. I'll remember that.",
      data: { id: memory.id, key: memory.key, value: memory.value },
    };
  },

  async recall_memory() {
    const memories = listMemories(25);
    logActivity({
      type: 'memory',
      title: 'Memory reviewed',
      detail: `${memories.length} saved note${memories.length === 1 ? '' : 's'}`,
      status: 'info',
    });
    if (!memories.length) {
      return { ok: true, speech: "I don't have any saved notes yet, sir. Say remember, followed by what you want me to keep.", data: { memories: [] } };
    }
    const top = memories.slice(0, 4).map((m) => m.value);
    const speech = truncateSpeech(
      `I remember ${memories.length} thing${memories.length === 1 ? '' : 's'}, sir. ${top.join('. ')}.`,
      420
    );
    return {
      ok: true,
      speech,
      data: { memories: memories.map((m) => ({ id: m.id, key: m.key, value: m.value, kind: m.kind })) },
    };
  },

  async get_system_info() {
    const info = getSystemInfo();
    logActivity({ type: 'system', title: 'System report', detail: `${info.hostname} · ${info.platform}`, status: 'info' });
    return {
      ok: true,
      speech: `It is ${info.time} on ${info.hostname}, sir.`,
      data: info,
    };
  },
};

/**
 * Execute one tool call, record a compact step for the HUD, and keep the
 * pending-confirmation / mailto context on ctx.
 */
export async function executeTool(name, rawArgs = {}, ctx = {}) {
  const handler = HANDLERS[name];
  if (!handler) {
    return { ok: false, speech: `I don't have a tool called ${name}, sir.`, data: {} };
  }
  const args = rawArgs && typeof rawArgs === 'object' ? rawArgs : {};
  const settings = ctx.settings || getFullSettings();
  const runCtx = { ...ctx, settings };
  let result;
  try {
    result = await handler(args, runCtx);
  } catch (error) {
    const detail = oneLine(error.message || 'Unexpected error', 220);
    logActivity({ type: 'error', title: `${name} failed`, detail, status: 'error' });
    result = { ok: false, speech: `That action failed, sir. ${detail}`, data: { error: detail } };
  }
  result = result || { ok: false, speech: 'That action did not return a result, sir.', data: {} };

  if (result.pendingAction) {
    ctx.lastPending = result.pendingAction;
    ctx.pendingActions = [...(ctx.pendingActions || []), result.pendingAction];
  }
  if (result.mailtoUrl) ctx.mailtoUrl = result.mailtoUrl;

  const step = {
    tool: name,
    ok: !!result.ok,
    pending: !!result.pendingAction,
    summary: truncateSpeech(result.speech || '', 170),
  };
  if (!Array.isArray(ctx.steps)) ctx.steps = [];
  ctx.steps.push(step);
  return result;
}

/** Serialize a tool result for the next LLM turn (bounded size). */
export function toolResultForModel(result) {
  const payload = {
    ok: !!result.ok,
    spoken_summary: result.speech || '',
    data: result.data || {},
  };
  if (result.pendingAction) {
    payload.pending_confirmation = {
      action_id: result.pendingAction.id,
      summary: result.pendingAction.summary,
      note: 'The HUD now asks the user to confirm. Do not claim it has run yet.',
    };
  }
  if (result.mailtoUrl) payload.mailto_url = result.mailtoUrl;
  return JSON.stringify(payload).slice(0, 15000);
}

export function toolNames() {
  return Object.keys(HANDLERS);
}
