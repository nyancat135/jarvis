import { Send, Mic, MicOff, Square, Loader2 } from 'lucide-react';

export default function Composer({
  value,
  onChange,
  onSubmit,
  onToggleMic,
  listening,
  thinking,
  voiceSupported,
  wakeArmed,
  wakeWord,
  placeholder,
}) {
  const canSend = value.trim().length > 0 && !thinking;
  return (
    <form
      className={`composer ${listening ? 'is-listening' : ''} ${thinking ? 'is-thinking' : ''}`}
      onSubmit={(event) => {
        event.preventDefault();
        if (canSend) onSubmit(value);
      }}
    >
      <button
        type="button"
        className={`mic-btn ${listening ? 'is-active' : ''}`}
        onClick={onToggleMic}
        disabled={!voiceSupported}
        aria-label={listening ? 'Stop listening' : 'Talk to Jarvis'}
        title={
          voiceSupported
            ? listening
              ? 'Stop listening'
              : 'Tap to talk. Hold the push-to-talk hotkey for hold-to-speak.'
            : 'Voice input needs Chrome or Edge. You can still type.'
        }
      >
        {!voiceSupported ? <MicOff size={17} /> : listening ? <Square size={13} fill="currentColor" /> : <Mic size={17} />}
      </button>

      <div className="composer-field">
        <span className="composer-prompt" aria-hidden="true">&gt;_</span>
        <input
          id="command-input"
          className="composer-input"
          type="text"
          autoComplete="off"
          spellCheck="false"
          maxLength={2000}
          value={value}
          onChange={(event) => onChange(event.target.value)}
          placeholder={placeholder || (listening ? 'Listening, sir...' : wakeArmed ? `Say "${wakeWord}" or type a command...` : 'Type a command, sir...')}
          aria-label="Command input"
        />
      </div>

      <button type="submit" className="send-btn" disabled={!canSend} aria-label="Send command" title="Send command">
        {thinking ? <Loader2 size={17} className="spin" /> : <Send size={16} />}
      </button>
    </form>
  );
}
