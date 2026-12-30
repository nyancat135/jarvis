import { useEffect, useMemo, useRef } from 'react';
import { Check, Clock, MessageSquare, Trash2, X } from 'lucide-react';

function formatTime(iso) {
  try {
    return new Date(iso).toLocaleTimeString('en-US', { hour: '2-digit', minute: '2-digit', hour12: false });
  } catch {
    return '';
  }
}

function StepBadges({ steps }) {
  if (!steps || !steps.length) return null;
  const shown = steps.slice(0, 4);
  const more = steps.length - shown.length;
  return (
    <div className="step-badges">
      {shown.map((step, index) => (
        <span
          key={`${step.tool}-${index}`}
          className={`step-badge ${step.ok ? 'is-ok' : step.pending ? 'is-pending' : 'is-error'}`}
          title={step.summary || step.tool}
        >
          {step.pending ? <Clock size={9} /> : step.ok ? <Check size={9} /> : <X size={9} />}
          {String(step.tool || 'tool').replace(/_/g, ' ')}
        </span>
      ))}
      {more > 0 && <span className="step-more">+{more}</span>}
    </div>
  );
}

export default function LogPanel({ messages, interim = '', listening = false, onClear, onClose, clearing = false }) {
  const listRef = useRef(null);

  useEffect(() => {
    const el = listRef.current;
    if (el) el.scrollTo({ top: el.scrollHeight, behavior: 'smooth' });
  }, [messages.length, interim, listening]);

  const count = useMemo(() => messages.filter((m) => !m.greeting).length, [messages]);

  return (
    <aside id="logPanel" className="hud-panel panel-left log-drawer" aria-label="Command log">
      <div className="panel-head">
        <div className="panel-title">
          <MessageSquare size={13} strokeWidth={1.8} />
          <span>Command Log</span>
          <span className="panel-count">{count}</span>
        </div>
        <div className="panel-head-actions">
          <button
            type="button"
            className="icon-ghost"
            onClick={onClear}
            disabled={clearing || count === 0}
            title="Clear command log"
            aria-label="Clear command log"
          >
            <Trash2 size={13} />
          </button>
          <button type="button" className="icon-ghost" onClick={onClose} title="Close command log" aria-label="Close command log">
            <X size={14} />
          </button>
        </div>
      </div>
      <div className="panel-rule" />

      <div className="log-list" ref={listRef}>
        {messages.map((message) => {
          const isUser = message.role === 'user';
          return (
            <article key={message.id} className={`log-msg ${isUser ? 'is-user' : 'is-assistant'} ${message.greeting ? 'is-greeting' : ''}`}>
              <header className="log-msg-head">
                <span className="log-role">{isUser ? 'You' : 'J.A.R.V.I.S.'}</span>
                <span className="log-time">{message.greeting ? 'ONLINE' : formatTime(message.created_at)}</span>
              </header>
              <p className="log-text">{message.content}</p>
              {!isUser && <StepBadges steps={message.steps} />}
            </article>
          );
        })}

        {(listening || interim) && (
          <article className="log-msg is-user is-live" aria-live="polite">
            <header className="log-msg-head">
              <span className="log-role">You</span>
              <span className="log-time is-live">
                <span className="pulse-dot" /> LIVE
              </span>
            </header>
            <p className="log-text">
              {interim || <span className="listening-ellipsis">Listening, sir<i>.</i><i>.</i><i>.</i></span>}
              <span className="live-caret" aria-hidden="true" />
            </p>
          </article>
        )}
      </div>

      <div className="panel-foot-note">
        <span className="pulse-dot is-small" /> Context saved locally in SQLite
      </div>
    </aside>
  );
}
