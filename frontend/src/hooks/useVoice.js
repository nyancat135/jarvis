import { useEffect, useRef, useState } from 'react';

function escapeRegExp(value) {
  return String(value).replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

export function parseHotkey(text) {
  const parts = String(text || 'Ctrl+Shift+Space')
    .split('+')
    .map((s) => s.trim())
    .filter(Boolean);
  const mods = { ctrl: false, shift: false, alt: false, meta: false };
  let key = 'space';
  for (const part of parts) {
    const p = part.toLowerCase();
    if (p === 'ctrl' || p === 'control') mods.ctrl = true;
    else if (p === 'shift') mods.shift = true;
    else if (p === 'alt' || p === 'option') mods.alt = true;
    else if (p === 'meta' || p === 'cmd' || p === 'command' || p === 'win' || p === 'super') mods.meta = true;
    else key = p === 'spacebar' ? 'space' : p;
  }
  return { key, mods };
}

function matchesHotkey(event, spec) {
  let keyOk = false;
  if (spec.key === 'space') keyOk = event.code === 'Space' || event.key === ' ' || event.key === 'Spacebar';
  else if (spec.key.length === 1) keyOk = event.key.toLowerCase() === spec.key || event.code.toLowerCase() === `key${spec.key}`;
  else keyOk = event.key.toLowerCase() === spec.key;
  const wantsPrimary = spec.mods.ctrl || spec.mods.meta;
  const primary = event.ctrlKey || event.metaKey;
  return keyOk && primary === wantsPrimary && event.shiftKey === spec.mods.shift && event.altKey === spec.mods.alt;
}

function isModifierKey(key) {
  return /^(Control|Shift|Alt|Meta|OS|Command)$/i.test(String(key || ''));
}

/**
 * Browser speech recognition controller:
 *  - continuous hands-free wake-word mode with auto-restart
 *  - push-to-talk hotkey (hold)
 *  - tap-to-talk single utterance
 *  - live interim transcripts and instant barge-in while Jarvis speaks
 */
export function useVoice({
  enabled = true,
  wakeWord,
  wakeArmed,
  pttHotkey,
  onCommand,
  onInterim,
  onListeningChange,
  onBargeIn,
  onWakeEngineChange,
  onFatalError,
  onError,
}) {
  const SR = typeof window !== 'undefined' ? window.SpeechRecognition || window.webkitSpeechRecognition : null;
  const supported = !!SR;

  const cbRef = useRef({});
  cbRef.current = { onCommand, onInterim, onListeningChange, onBargeIn, onWakeEngineChange, onFatalError, onError };

  const [engineActive, setEngineActive] = useState(false);
  const [listening, setListening] = useState(false);

  const wakeWordRef = useRef(wakeWord || 'Jarvis');
  wakeWordRef.current = wakeWord || 'Jarvis';
  const wakeArmedRef = useRef(!!wakeArmed);
  const recRef = useRef(null);
  const modeRef = useRef('idle'); // idle | wake | ptt | single
  const engineActiveRef = useRef(false);
  const listeningRef = useRef(false);
  const awaitingRef = useRef(false);
  const pttHeldRef = useRef(false);
  const singleRef = useRef(false);
  const manualStopRef = useRef(false);
  const fatalRef = useRef(false);
  const errorCountRef = useRef(0);
  const restartTimerRef = useRef(null);
  const generationRef = useRef(0);
  const apiRef = useRef({});

  function notifyListening(value) {
    if (listeningRef.current === value) return;
    listeningRef.current = value;
    setListening(value);
    cbRef.current.onListeningChange?.(value);
  }

  function clearRestart() {
    if (restartTimerRef.current) {
      clearTimeout(restartTimerRef.current);
      restartTimerRef.current = null;
    }
  }

  function silenceRec(rec) {
    if (!rec) return;
    try {
      rec.onstart = null;
      rec.onresult = null;
      rec.onerror = null;
      rec.onend = null;
    } catch {
      // Ignore.
    }
    try {
      rec.abort();
    } catch {
      // Ignore.
    }
  }

  function hardStop() {
    clearRestart();
    generationRef.current += 1;
    const rec = recRef.current;
    recRef.current = null;
    if (rec) silenceRec(rec);
    engineActiveRef.current = false;
    setEngineActive(false);
    modeRef.current = 'idle';
    awaitingRef.current = false;
    singleRef.current = false;
    pttHeldRef.current = false;
    notifyListening(false);
    cbRef.current.onInterim?.('');
  }

  function wakeRegex() {
    const words = String(wakeWordRef.current || 'Jarvis').trim().split(/\s+/).map(escapeRegExp).join('\\s+');
    return words || 'Jarvis';
  }

  function findWake(text) {
    if (!text) return null;
    try {
      const re = new RegExp(`(?:^|[\\s,.;:!?-])(?:(?:hey|ok|okay)\\s+)?${wakeRegex()}\\b`, 'i');
      return re.exec(text);
    } catch {
      return null;
    }
  }

  function stripWake(text) {
    if (!text) return '';
    let out = String(text).trim();
    try {
      const pattern = wakeRegex();
      const leading = new RegExp(`^\\s*(?:(?:hey|ok|okay)[,.\\s]+)?${pattern}\\b[\\s,.:;!?-]*`, 'i');
      if (leading.test(out)) return out.replace(leading, '').trim();
      const anywhere = new RegExp(`${pattern}\\b[\\s,.:;!?-]*`, 'i');
      if (anywhere.test(out)) out = out.replace(anywhere, '').trim();
    } catch {
      // Ignore malformed wake words.
    }
    return out;
  }

  function scheduleRestart(mode) {
    clearRestart();
    restartTimerRef.current = setTimeout(() => {
      restartTimerRef.current = null;
      if (manualStopRef.current || fatalRef.current) return;
      if (mode === 'wake' && !wakeArmedRef.current) return;
      if (mode === 'ptt' && !pttHeldRef.current) return;
      apiRef.current.startEngine(mode);
    }, 320);
  }

  function fatalStop(message) {
    fatalRef.current = true;
    manualStopRef.current = true;
    hardStop();
    cbRef.current.onFatalError?.(message);
  }

  function handleError(event) {
    const err = event?.error || 'unknown';
    if (err === 'aborted' || err === 'no-speech') return;
    errorCountRef.current += 1;
    if (err === 'not-allowed' || err === 'service-not-allowed') {
      fatalStop('Microphone access was denied. Allow the microphone in the browser, then arm the wake word again.');
      return;
    }
    if (err === 'audio-capture') {
      fatalStop('No microphone was found. Check your microphone, then try again.');
      return;
    }
    if (err === 'network') {
      if (errorCountRef.current <= 1) {
        cbRef.current.onError?.('Voice recognition hit a network problem. Retrying.');
        return; // onend will restart
      }
      fatalStop('Voice recognition is unavailable right now. Chrome and Edge need a connection for speech input. You can still type commands.');
      return;
    }
    cbRef.current.onError?.(`Voice input error: ${err}`);
  }

  function handleResult(event) {
    let interimText = '';
    let finalText = '';
    for (let i = event.resultIndex; i < event.results.length; i += 1) {
      const result = event.results[i];
      const piece = result[0]?.transcript || '';
      if (result.isFinal) finalText += `${piece} `;
      else interimText += `${piece} `;
    }
    interimText = interimText.trim();
    finalText = finalText.trim();
    if (!interimText && !finalText) return;

    const mode = modeRef.current;
    let active = mode !== 'wake' || awaitingRef.current || pttHeldRef.current || singleRef.current;
    const wakeHit = wakeArmedRef.current ? findWake(interimText || finalText) : null;

    if (!active && wakeHit) {
      // Wake word heard in standby: barge in if Jarvis is speaking and capture the follow-up.
      cbRef.current.onBargeIn?.();
      awaitingRef.current = true;
      active = true;
      errorCountRef.current = 0;
      notifyListening(true);
    }
    if (!active) return;

    if (interimText) {
      cbRef.current.onInterim?.(stripWake(interimText));
    }
    if (!finalText) return;

    const command = stripWake(finalText).replace(/^[\s,.:;!?-]+/, '').trim();
    if (!command) {
      // Bare wake word (or silence). Keep the mic open for the actual command.
      if (wakeHit || awaitingRef.current || pttHeldRef.current || singleRef.current) {
        awaitingRef.current = true;
        notifyListening(true);
        cbRef.current.onInterim?.('');
      }
      return;
    }

    const wasSingle = singleRef.current || modeRef.current === 'single';
    awaitingRef.current = false;
    singleRef.current = false;
    errorCountRef.current = 0;
    notifyListening(false);
    cbRef.current.onInterim?.('');
    cbRef.current.onCommand?.(command);

    const rec = recRef.current;
    if (rec && wasSingle && (modeRef.current === 'single' || !pttHeldRef.current)) {
      try {
        rec.stop();
      } catch {
        // The recognizer may already be stopping.
      }
    }
  }

  function startEngine(mode) {
    if (!SR) {
      cbRef.current.onFatalError?.('Voice input needs Chrome or Edge. You can still type commands.');
      return;
    }
    clearRestart();
    const previous = recRef.current;
    recRef.current = null;
    if (previous) silenceRec(previous);

    let rec;
    try {
      rec = new SR();
    } catch {
      cbRef.current.onError?.('Voice recognition could not start.');
      return;
    }
    rec.continuous = true;
    rec.interimResults = true;
    rec.lang = 'en-US';
    rec.maxAlternatives = 1;
    modeRef.current = mode;
    manualStopRef.current = false;
    const myGeneration = generationRef.current + 1;
    generationRef.current = myGeneration;

    rec.onstart = () => {
      if (myGeneration !== generationRef.current) return;
      engineActiveRef.current = true;
      setEngineActive(true);
      cbRef.current.onWakeEngineChange?.(true);
    };
    rec.onresult = (event) => {
      if (myGeneration !== generationRef.current) return;
      apiRef.current.handleResult(event);
    };
    rec.onerror = (event) => {
      if (myGeneration !== generationRef.current) return;
      apiRef.current.handleError(event);
    };
    rec.onend = () => {
      if (myGeneration !== generationRef.current) return;
      engineActiveRef.current = false;
      setEngineActive(false);
      cbRef.current.onWakeEngineChange?.(false);
      if (pttHeldRef.current) {
        apiRef.current.scheduleRestart(modeRef.current === 'wake' ? 'wake' : 'ptt');
        return;
      }
      const shouldWake = wakeArmedRef.current && !fatalRef.current && !manualStopRef.current;
      if (!singleRef.current) {
        awaitingRef.current = false;
        notifyListening(false);
        cbRef.current.onInterim?.('');
      }
      if (shouldWake) {
        modeRef.current = 'wake';
        apiRef.current.scheduleRestart('wake');
      } else {
        modeRef.current = 'idle';
        singleRef.current = false;
        notifyListening(false);
        cbRef.current.onInterim?.('');
      }
    };

    recRef.current = rec;
    try {
      rec.start();
    } catch (error) {
      if (String(error?.message || '').toLowerCase().includes('already started')) return;
      recRef.current = null;
      engineActiveRef.current = false;
      setEngineActive(false);
      modeRef.current = 'idle';
      notifyListening(false);
      cbRef.current.onError?.('Voice recognition could not start. Check the microphone permission.');
      if (wakeArmedRef.current) cbRef.current.onFatalError?.('Voice recognition could not start. Check the microphone permission.');
    }
  }

  function startWake() {
    if (!supported) return;
    fatalRef.current = false;
    manualStopRef.current = false;
    errorCountRef.current = 0;
    awaitingRef.current = false;
    singleRef.current = false;
    pttHeldRef.current = false;
    notifyListening(false);
    startEngine('wake');
  }

  function beginPTT() {
    if (!supported) {
      cbRef.current.onError?.('Voice input needs Chrome or Edge. Type your command instead.');
      return;
    }
    if (pttHeldRef.current) return;
    cbRef.current.onBargeIn?.();
    fatalRef.current = false;
    errorCountRef.current = 0;
    pttHeldRef.current = true;
    awaitingRef.current = true;
    singleRef.current = false;
    notifyListening(true);
    cbRef.current.onInterim?.('');
    if (modeRef.current === 'wake' && engineActiveRef.current) {
      // The continuous recognizer is already hot. Just treat the next utterance as a command.
      return;
    }
    startEngine('ptt');
  }

  function endPTT() {
    if (!pttHeldRef.current) return;
    pttHeldRef.current = false;
    const rec = recRef.current;
    if (rec) {
      try {
        rec.stop();
      } catch {
        // The engine did not start yet.
        awaitingRef.current = false;
        notifyListening(false);
        if (wakeArmedRef.current) startWake();
        else hardStop();
      }
    } else {
      awaitingRef.current = false;
      notifyListening(false);
      if (wakeArmedRef.current && !fatalRef.current) startWake();
    }
  }

  function cancelActiveListening() {
    awaitingRef.current = false;
    singleRef.current = false;
    notifyListening(false);
    cbRef.current.onInterim?.('');
    if (modeRef.current === 'single') {
      const wasWakeArmed = wakeArmedRef.current && !fatalRef.current;
      manualStopRef.current = true;
      const rec = recRef.current;
      recRef.current = null;
      generationRef.current += 1;
      if (rec) silenceRec(rec);
      engineActiveRef.current = false;
      setEngineActive(false);
      modeRef.current = 'idle';
      if (wasWakeArmed) {
        manualStopRef.current = false;
        startWake();
      }
    }
  }

  function toggleSingle() {
    if (!supported) {
      cbRef.current.onError?.('Voice input needs Chrome or Edge. Type your command instead.');
      return;
    }
    // Stop an active one-shot capture.
    if (listeningRef.current && !pttHeldRef.current && (singleRef.current || (modeRef.current === 'single' && awaitingRef.current))) {
      cancelActiveListening();
      return;
    }
    cbRef.current.onBargeIn?.();
    fatalRef.current = false;
    errorCountRef.current = 0;
    awaitingRef.current = true;
    singleRef.current = true;
    cbRef.current.onInterim?.('');
    notifyListening(true);
    if (modeRef.current === 'wake' && engineActiveRef.current) {
      // Reuse the continuous engine; the next final transcript is handled as a command.
      return;
    }
    startEngine('single');
  }

  apiRef.current = {
    startEngine,
    startWake,
    hardStop,
    handleResult,
    handleError,
    scheduleRestart,
  };

  /* Wake word arming effect */
  useEffect(() => {
    wakeArmedRef.current = !!wakeArmed;
    if (!enabled) {
      // The desktop shell handles voice input in the backend instead.
      fatalRef.current = false;
      apiRef.current.hardStop();
      return;
    }
    if (wakeArmed) {
      if (supported && modeRef.current !== 'wake' && !fatalRef.current) {
        apiRef.current.startWake();
      }
    } else {
      fatalRef.current = false;
      apiRef.current.hardStop();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wakeArmed, supported, enabled]);

  /* Push-to-talk hotkey effect */
  useEffect(() => {
    if (!enabled) return undefined;
    const spec = parseHotkey(pttHotkey);
    const onKeyDown = (event) => {
      if (event.repeat) return;
      if (!matchesHotkey(event, spec)) return;
      event.preventDefault();
      event.stopPropagation();
      beginPTT();
    };
    const onKeyUp = (event) => {
      if (!pttHeldRef.current) return;
      if (matchesHotkey(event, spec) || isModifierKey(event.key)) {
        event.preventDefault();
        endPTT();
      }
    };
    const onBlur = () => {
      if (pttHeldRef.current) endPTT();
    };
    window.addEventListener('keydown', onKeyDown, true);
    window.addEventListener('keyup', onKeyUp, true);
    window.addEventListener('blur', onBlur);
    return () => {
      window.removeEventListener('keydown', onKeyDown, true);
      window.removeEventListener('keyup', onKeyUp, true);
      window.removeEventListener('blur', onBlur);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pttHotkey, supported, enabled]);

  /* Cleanup on unmount */
  useEffect(() => {
    return () => {
      clearRestart();
      generationRef.current += 1;
      if (recRef.current) silenceRec(recRef.current);
    };
  }, []);

  return {
    supported,
    engineActive,
    listening,
    toggleSingle,
    cancelActiveListening,
  };
}
