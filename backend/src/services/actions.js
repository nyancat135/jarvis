import { randomUUID } from 'node:crypto';
import {
  addMessage,
  createPending,
  getDraft,
  getPending,
  latestPendingAction,
  listPendingActions,
  resolvePending,
  setDraftStatus,
} from '../db.js';
import { broadcast } from '../events.js';
import { logActivity } from '../activity.js';
import { sendDraft } from './email.js';
import { oneLine, runShell } from './system.js';

export function createPendingAction({ type, payload = {}, summary, detail = '' }) {
  const action = createPending({
    id: `act-${randomUUID()}`,
    type,
    payload,
    summary: String(summary || 'Confirm this action'),
    detail: String(detail || ''),
  });
  broadcast({ type: 'pending', action });
  return action;
}

export function getLatestPending(type = null) {
  return latestPendingAction(type);
}

export function hasPending(type = null) {
  return !!latestPendingAction(type);
}

export function getOpenPendingActions() {
  return listPendingActions();
}

function publishAssistantMessage(content, steps) {
  const message = addMessage('assistant', content, { steps, provider: 'system' });
  broadcast({ type: 'message', message });
  return message;
}

/**
 * Run a pending action after explicit confirmation from the UI or chat.
 * Returns { ok, speech, message?, mailtoUrl? }.
 */
export async function confirmAction(id) {
  const action = getPending(id);
  if (!action || action.status !== 'pending') {
    return { ok: false, speech: 'That request is no longer waiting for confirmation, sir.' };
  }

  if (action.type === 'send_email') {
    const draftId = action.payload?.draftId;
    const draft = draftId ? getDraft(draftId) : null;
    if (!draft) {
      resolvePending(id, 'cancelled');
      broadcast({ type: 'pending_resolved', id, status: 'cancelled' });
      return { ok: false, speech: "I couldn't find that draft anymore, sir." };
    }
    const result = await sendDraft(draftId);
    if (!result.ok) {
      // Keep the pending action so the user can retry or cancel.
      return { ok: false, speech: result.speech, error: result.error };
    }
    const resolved = resolvePending(id, 'confirmed');
    broadcast({ type: 'pending_resolved', id, status: 'confirmed' });
    const label = draft.recipientName || draft.to;
    const message = publishAssistantMessage(result.speech, [
      { tool: 'send_email', ok: true, summary: `Sent to ${label}` },
    ]);
    return {
      ok: true,
      speech: result.speech,
      mailtoUrl: result.mailtoUrl || null,
      mode: result.mode,
      action: resolved,
      message,
    };
  }

  if (action.type === 'run_shell') {
    const { command = '', shell = '' } = action.payload || {};
    const result = await runShell(command, shell);
    const resolved = resolvePending(id, 'confirmed');
    broadcast({ type: 'pending_resolved', id, status: 'confirmed' });
    logActivity({
      type: 'shell',
      title: result.ok ? 'Shell command run' : 'Shell command failed',
      detail: oneLine(command, 110),
      status: result.ok ? 'ok' : 'error',
    });
    const speech = result.ok ? result.speech || 'Done, sir.' : result.speech || 'The command failed, sir.';
    const message = publishAssistantMessage(speech, [
      { tool: 'run_shell', ok: result.ok, summary: result.ok ? 'Confirmed and executed' : 'Confirmed, failed' },
    ]);
    return {
      ok: result.ok,
      speech,
      action: resolved,
      message,
      result: { stdout: result.stdout, stderr: result.stderr, exitCode: result.exitCode, timedOut: result.timedOut },
    };
  }

  resolvePending(id, 'confirmed');
  broadcast({ type: 'pending_resolved', id, status: 'confirmed' });
  return { ok: true, speech: 'Done, sir.' };
}

export async function cancelAction(id) {
  const action = getPending(id);
  if (!action || action.status !== 'pending') {
    return { ok: false, speech: 'There is nothing waiting for confirmation, sir.' };
  }
  const resolved = resolvePending(id, 'cancelled');
  broadcast({ type: 'pending_resolved', id, status: 'cancelled' });
  if (action.type === 'send_email' && action.payload?.draftId) {
    setDraftStatus(action.payload.draftId, 'cancelled');
    logActivity({
      type: 'email',
      title: 'Draft discarded',
      detail: action.summary,
      status: 'info',
    });
  } else if (action.type === 'run_shell') {
    logActivity({ type: 'safety', title: 'Command cancelled', detail: action.summary, status: 'info' });
  }
  const message = publishAssistantMessage('Cancelled, sir.', [{ tool: 'cancel_action', ok: true, summary: 'Cancelled' }]);
  return { ok: true, speech: 'Cancelled, sir.', action: resolved, message };
}
