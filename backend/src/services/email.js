import { ImapFlow } from 'imapflow';
import { simpleParser } from 'mailparser';
import nodemailer from 'nodemailer';
import {
  createDraft,
  getDraft,
  setDraftStatus,
} from '../db.js';
import { getEmailConfig, isEmailConfigured } from '../settings.js';
import { logActivity } from '../activity.js';

const MAX_BODY = 6000;
const MAILBOX = 'INBOX';

function stripHtml(html = '') {
  return String(html)
    .replace(/<(script|style)[^>]*>[\s\S]*?<\/\1>/gi, ' ')
    .replace(/<br\s*\/?>/gi, '\n')
    .replace(/<\/p>/gi, '\n')
    .replace(/<[^>]+>/g, ' ')
    .replace(/&nbsp;/g, ' ')
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'");
}

function cleanText(value = '') {
  return String(value)
    .replace(/\r\n/g, '\n')
    .replace(/[ \t]+\n/g, '\n')
    .replace(/\n{3,}/g, '\n\n')
    .replace(/[ \t]{2,}/g, ' ')
    .trim();
}

function stripQuotedReply(text = '') {
  const lines = String(text).split('\n');
  const kept = [];
  for (const line of lines) {
    if (/^On .+ wrote:$/i.test(line.trim())) break;
    if (/^-{2,}\s*Original Message\s*-{2,}$/i.test(line.trim())) break;
    if (/^From:\s.+/i.test(line.trim()) && kept.length > 2) break;
    if (/^_{5,}$/.test(line.trim())) break;
    if (/^>/.test(line.trim())) continue;
    kept.push(line);
  }
  const result = cleanText(kept.join('\n'));
  return result || cleanText(text);
}

function friendlyEmailError(error) {
  const raw = String(error?.message || error || 'Unknown email error').replace(/\s+/g, ' ').trim();
  if (/auth|login|credential|password|invalid user/i.test(raw)) {
    return 'The mail server rejected the login. Check the address, password, or app password.';
  }
  if (/self.signed|certificate/i.test(raw)) return 'The mail server has a certificate problem.';
  if (/timeout|timed out|ETIMEDOUT|ECONNREFUSED|ENOTFOUND|EAI_AGAIN/i.test(raw)) {
    return 'The mail server did not respond. Check the server name, port, and internet connection.';
  }
  return raw.slice(0, 240);
}

export function buildImapClient(email) {
  return new ImapFlow({
    host: email.imapHost,
    port: Number(email.imapPort) || 993,
    secure: email.imapSecure !== false,
    auth: { user: email.username || email.address, pass: email.password },
    logger: false,
    connectionTimeout: 12000,
    greetingTimeout: 10000,
    socketTimeout: 25000,
  });
}

export function buildSmtpTransport(email) {
  return nodemailer.createTransport({
    host: email.smtpHost,
    port: Number(email.smtpPort) || 465,
    secure: email.smtpSecure !== false,
    auth: { user: email.username || email.address, pass: email.password },
    connectionTimeout: 12000,
    greetingTimeout: 10000,
    socketTimeout: 25000,
  });
}

async function withMailbox(email, callback) {
  const client = buildImapClient(email);
  client.on('error', () => {});
  await client.connect();
  try {
    const lock = await client.getMailboxLock(MAILBOX);
    try {
      return await callback(client);
    } finally {
      lock.release();
    }
  } finally {
    try {
      await client.logout();
    } catch {
      try {
        client.close();
      } catch {
        // Ignore.
      }
    }
  }
}

async function parseMessage(msg) {
  let parsed;
  try {
    parsed = await simpleParser(msg.source);
  } catch {
    parsed = {};
  }
  const fromValue = parsed.from?.value?.[0] || {};
  const textBody = cleanText(parsed.text || stripHtml(parsed.html || ''));
  const compactBody = stripQuotedReply(textBody);
  const toList = [];
  const toField = Array.isArray(parsed.to) ? parsed.to : parsed.to ? [parsed.to] : [];
  for (const item of toField) {
    for (const value of item?.value || []) {
      if (value?.address) toList.push(value.name ? `${value.name} <${value.address}>` : value.address);
    }
  }
  const dateValue = parsed.date instanceof Date && !Number.isNaN(parsed.date.getTime()) ? parsed.date : new Date();
  return {
    uid: msg.uid,
    messageId: parsed.messageId || msg.envelope?.messageId || '',
    subject: cleanText(parsed.subject || msg.envelope?.subject || '(no subject)').slice(0, 220),
    from: {
      name: cleanText(fromValue.name || msg.envelope?.from?.[0]?.name || ''),
      address: cleanText(fromValue.address || msg.envelope?.from?.[0]?.address || ''),
    },
    to: toList,
    date: dateValue.toISOString(),
    preview: compactBody.slice(0, 900),
    body: compactBody.slice(0, MAX_BODY),
    inReplyTo: typeof parsed.inReplyTo === 'string' ? parsed.inReplyTo : '',
    references: Array.isArray(parsed.references)
      ? parsed.references.join(' ')
      : String(parsed.references || ''),
    seen: Array.isArray(msg.flags) ? msg.flags.has('\\Seen') : undefined,
  };
}

async function fetchFromClient(client, { limit, from, query }) {
  const fetchLimit = Math.min(30, Math.max(limit * 3, limit + 4, 12));
  let uids = null;

  try {
    if (from && query) {
      // Narrow by sender on the server, then filter by text locally.
      uids = await client.search({ from }, { uid: true });
    } else if (from) {
      uids = await client.search({ from }, { uid: true });
    } else if (query) {
      uids = await client.search(
        { or: [{ from: query }, { or: [{ subject: query }, { body: query }] }] },
        { uid: true }
      );
    }
  } catch {
    uids = null; // Fall back to recent messages filtered locally.
  }

  const messages = [];
  if (uids && uids.length) {
    const newestUids = [...uids].sort((a, b) => a - b).slice(-fetchLimit);
    for await (const msg of client.fetch(newestUids.join(','), { uid: true, source: true, envelope: true, flags: true }, { uid: true })) {
      messages.push(await parseMessage(msg));
    }
  } else if (!uids || from || query) {
    // Either no search was requested, IMAP search failed, or a combined filter needs local work.
    if (uids && uids.length === 0 && !from && !query) return [];
    if (uids && uids.length === 0 && (from || query)) {
      // Some servers do not index all fields; check recent messages locally before giving up.
    }
    const total = client.mailbox?.exists || 0;
    if (total > 0) {
      const fallbackCount = query || from ? Math.min(30, total) : fetchLimit;
      const start = Math.max(1, total - fallbackCount + 1);
      for await (const msg of client.fetch(`${start}:*`, { uid: true, source: true, envelope: true, flags: true })) {
        messages.push(await parseMessage(msg));
      }
    }
  }

  let filtered = messages;
  if (from) {
    const needle = from.toLowerCase();
    filtered = filtered.filter((m) =>
      `${m.from.name} ${m.from.address}`.toLowerCase().includes(needle) ||
      (!m.from.address && `${m.subject} ${m.body}`.toLowerCase().includes(needle))
    );
  }
  if (query) {
    const needle = query.toLowerCase();
    filtered = filtered.filter((m) =>
      `${m.from.name} ${m.from.address} ${m.subject} ${m.body}`.toLowerCase().includes(needle)
    );
  }
  filtered.sort((a, b) => new Date(b.date) - new Date(a.date));
  return filtered.slice(0, limit);
}

/**
 * Read or search inbox messages. Never marks messages as read.
 * Returns { ok, messages, speech, error? } and logs an activity.
 */
export async function listMessages({ limit = 5, from = '', query = '', email: emailOverride = null } = {}) {
  const email = emailOverride || getEmailConfig();
  const count = Math.min(10, Math.max(1, Number(limit) || 5));
  if (!isEmailConfigured(email)) {
    const speech = 'Email is not connected yet, sir. Add your inbox in Settings, and I will read it for you.';
    logActivity({ type: 'email', title: 'Inbox unavailable', detail: 'No email account is connected', status: 'error' });
    return { ok: false, notConfigured: true, messages: [], speech };
  }
  try {
    const messages = await withMailbox(email, (client) => fetchFromClient(client, { limit: count, from, query }));
    const description = from
      ? `from ${from}`
      : query
        ? `matching "${query}"`
        : 'most recent';
    logActivity({
      type: 'email',
      title: messages.length ? 'Inbox checked' : 'No matching emails',
      detail: `${messages.length} message${messages.length === 1 ? '' : 's'} · ${description}`,
      status: 'ok',
      meta: { count: messages.length },
    });
    let speech;
    if (!messages.length) {
      speech = from
        ? `I couldn't find an email from ${from}, sir.`
        : query
          ? `I couldn't find an email about ${query}, sir.`
          : 'Your inbox is empty, sir.';
    } else if (messages.length === 1) {
      speech = `Your latest email from ${senderName(messages[0])} is about ${messages[0].subject}.`;
    } else {
      speech = `I found ${messages.length} emails, sir.`;
    }
    return { ok: true, messages, speech };
  } catch (error) {
    const detail = friendlyEmailError(error);
    logActivity({ type: 'email', title: 'Inbox check failed', detail, status: 'error' });
    return { ok: false, messages: [], error: detail, speech: `I couldn't read your inbox, sir. ${detail}` };
  }
}

export async function testEmailConnection(overrides = {}) {
  const stored = getEmailConfig();
  const email = {
    ...stored,
    ...Object.fromEntries(
      Object.entries(overrides || {}).filter(([key, value]) => key !== 'password' && value !== undefined && value !== null && value !== '')
    ),
  };
  if (typeof overrides.password === 'string' && overrides.password.trim()) email.password = overrides.password.trim();
  if (!email.address || !email.username || !email.password || !email.imapHost || !email.smtpHost) {
    return { ok: false, message: 'Fill in the address, username, password, IMAP host, and SMTP host first.' };
  }
  const result = { imap: { ok: false, message: '' }, smtp: { ok: false, message: '' } };
  const client = buildImapClient(email);
  client.on('error', () => {});
  try {
    await client.connect();
    const lock = await client.getMailboxLock(MAILBOX);
    lock.release();
    result.imap = { ok: true, message: 'IMAP connected' };
  } catch (error) {
    result.imap = { ok: false, message: friendlyEmailError(error) };
  } finally {
    try {
      await client.logout();
    } catch {
      try {
        client.close();
      } catch {
        // Ignore.
      }
    }
  }
  try {
    const transport = buildSmtpTransport(email);
    await transport.verify();
    result.smtp = { ok: true, message: 'SMTP connected' };
    transport.close();
  } catch (error) {
    result.smtp = { ok: false, message: friendlyEmailError(error) };
  }
  const ok = result.imap.ok && result.smtp.ok;
  let message;
  if (ok) message = 'Inbox and outgoing mail both connected.';
  else if (result.imap.ok) message = `Inbox connected, but outgoing mail failed: ${result.smtp.message}`;
  else if (result.smtp.ok) message = `Outgoing mail connected, but inbox failed: ${result.imap.message}`;
  else message = `Connection failed. Inbox: ${result.imap.message} Outgoing: ${result.smtp.message}`;
  return { ok, message, ...result };
}

/* ── Drafts and sending ───────────────────────────────────────────────────── */
export function newDraft({ to, subject, body, inReplyTo = '', references = '', recipientName = '' }) {
  const id = `draft-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
  return createDraft({ id, to: to.trim(), subject: (subject || '').trim() || 'Quick note', body: String(body || '').trim(), inReplyTo, references, recipientName });
}

function recipientLabel(draft) {
  if (draft.recipientName) return draft.recipientName.replace(/[<>"]/g, '').trim();
  return draft.to.split('@')[0] || draft.to;
}

export function buildMailtoUrl(draft) {
  const address = String(draft.to || '')
    .split('@')
    .map((part) => encodeURIComponent(part))
    .join('@');
  const params = new URLSearchParams();
  params.set('subject', draft.subject || '');
  params.set('body', draft.body || '');
  return `mailto:${address}?${params.toString()}`;
}

/**
 * Send an existing draft by SMTP. If no mailbox is configured, return a
 * mailto: link so the browser can open the default mail client.
 */
export async function sendDraft(draftId) {
  const draft = getDraft(draftId);
  if (!draft) return { ok: false, speech: "I couldn't find that draft, sir.", error: 'Draft not found' };
  if (draft.status === 'sent') {
    return { ok: true, mode: 'smtp', speech: `That email was already sent to ${recipientLabel(draft)}, sir.`, draft };
  }
  const email = getEmailConfig();
  const label = recipientLabel(draft);
  if (!isEmailConfigured(email)) {
    const mailtoUrl = buildMailtoUrl(draft);
    setDraftStatus(draft.id, 'mailto');
    logActivity({
      type: 'email',
      title: 'Prepared in mail app',
      detail: `To ${draft.to} · ${draft.subject} · no mailbox connected, using mailto:`,
      status: 'ok',
      meta: { draftId: draft.id, mode: 'mailto' },
    });
    return {
      ok: true,
      mode: 'mailto',
      mailtoUrl,
      draft: { ...draft, status: 'mailto' },
      speech: `No mailbox is connected, sir. I've prepared it in your default mail client.`,
    };
  }
  try {
    const transport = buildSmtpTransport(email);
    const from = email.name ? `"${email.name.replace(/"/g, '')}" <${email.address}>` : email.address;
    const mail = {
      from,
      to: draft.recipientName ? `"${draft.recipientName.replace(/"/g, '')}" <${draft.to}>` : draft.to,
      subject: draft.subject,
      text: draft.body,
    };
    if (draft.inReplyTo) {
      mail.inReplyTo = draft.inReplyTo;
      mail.references = draft.references || draft.inReplyTo;
    }
    const info = await transport.sendMail(mail);
    transport.close();
    setDraftStatus(draft.id, 'sent');
    logActivity({
      type: 'email',
      title: 'Email sent',
      detail: `To ${draft.to} · ${draft.subject}`,
      status: 'ok',
      meta: { draftId: draft.id, mode: 'smtp', messageId: info.messageId || '' },
    });
    return {
      ok: true,
      mode: 'smtp',
      messageId: info.messageId || '',
      draft: { ...draft, status: 'sent' },
      speech: `Sent to ${label}, sir.`,
    };
  } catch (error) {
    const detail = friendlyEmailError(error);
    logActivity({
      type: 'email',
      title: 'Email send failed',
      detail: `To ${draft.to} · ${detail}`,
      status: 'error',
      meta: { draftId: draft.id },
    });
    return { ok: false, speech: `I couldn't send the email to ${label}, sir. ${detail}`, error: detail, draft };
  }
}

export function emailStatus() {
  const email = getEmailConfig();
  return {
    configured: isEmailConfigured(email),
    address: email.address || '',
    imapHost: email.imapHost || '',
  };
}

export { senderName as _senderName, stripQuotedReply as _stripQuotedReply };

function senderName(message) {
  if (message.from?.name) return message.from.name;
  const address = message.from?.address || '';
  return address ? address.split('@')[0] : 'someone';
}
