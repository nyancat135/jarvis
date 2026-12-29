import { useCallback, useEffect, useRef, useState } from 'react';
import { chunkSpeech, estimateSpeechMs, pickBrowserVoice, targetSpeechLang } from './speechEngine.js';

function withFallbackNote(message) {
  const text = String(message || '').trim() || 'Fish Audio is unavailable.';
  return /browser voice/i.test(text) ? text : `${text} Using the browser voice.`;
}

/**
 * Voice output pipeline:
 *  - Fish Audio MP3 streams are fetched through the local backend into an
 *    <audio> element. A Web Audio AnalyserNode exposes live spectrum data so
 *    the orb is physically synced to the voice stream.
 *  - If the key is missing, Fish fails, or playback is interrupted, speech falls
 *    back to the browser voice. Speech is unlocked on the first tap, the voice
 *    list is read whenever it arrives, and the device language is used.
 *  - If the browser voice cannot start (for example a WebView with no voice),
 *    the backend speaks with the installed Windows system voice.
 *  - stopSpeaking() performs instant barge-in and aborts the Fish fetch.
 */
export function useHudAudio({ onSpeakingStart, onSpeakingEnd, onFallback, onError }) {
  const cbRef = useRef({ onSpeakingStart, onSpeakingEnd, onFallback, onError });
  cbRef.current = { onSpeakingStart, onSpeakingEnd, onFallback, onError };

  const audioRef = useRef(null);
  const ctxRef = useRef(null);
  const analyserRef = useRef(null);
  const freqRef = useRef(null);
  const speakingRef = useRef(false);
  const providerRef = useRef('none');
  const tokenRef = useRef(0);
  const sessionIdRef = useRef(null);
  const [unlocked, setUnlocked] = useState(false);

  // Browser speech state.
  const voicesRef = useRef([]);
  const primeRef = useRef(false);
  const primeUtterRef = useRef(null);
  const browserCleanupRef = useRef(null);
  const localTimerRef = useRef(null);

  const loadVoices = useCallback(() => {
    try {
      const list = window.speechSynthesis?.getVoices?.() || [];
      if (list.length) voicesRef.current = list;
    } catch {
      // Keep the last list.
    }
    return voicesRef.current;
  }, []);

  useEffect(() => {
    const synth = window.speechSynthesis;
    if (!synth) return undefined;
    loadVoices();
    const onChange = () => loadVoices();
    try {
      synth.addEventListener?.('voiceschanged', onChange);
    } catch {
      // Ignore.
    }
    try {
      synth.onvoiceschanged = onChange;
    } catch {
      // Ignore.
    }
    // Some browsers fill the list late without firing an event.
    const timers = [300, 1000, 2500, 5000].map((ms) => setTimeout(loadVoices, ms));
    return () => {
      timers.forEach((timer) => clearTimeout(timer));
      try {
        synth.removeEventListener?.('voiceschanged', onChange);
      } catch {
        // Ignore.
      }
      if (synth.onvoiceschanged === onChange) {
        try {
          synth.onvoiceschanged = null;
        } catch {
          // Ignore.
        }
      }
    };
  }, [loadVoices]);

  /** Android Chrome and WebView2 need a silent utterance inside a user tap. */
  const primeSpeech = useCallback(() => {
    const synth = window.speechSynthesis;
    const Utter = window.SpeechSynthesisUtterance;
    if (!synth || !Utter || primeRef.current) return;
    primeRef.current = true;
    try {
      if (!voicesRef.current.length) loadVoices();
      const utter = new Utter(' ');
      utter.volume = 0;
      const voice = pickBrowserVoice(voicesRef.current);
      if (voice) utter.voice = voice;
      utter.lang = voice?.lang || targetSpeechLang();
      const clear = () => {
        if (primeUtterRef.current === utter) primeUtterRef.current = null;
      };
      utter.onend = clear;
      utter.onerror = clear;
      primeUtterRef.current = utter;
      try {
        if (synth.paused) synth.resume();
      } catch {
        // Ignore.
      }
      synth.speak(utter);
    } catch {
      primeRef.current = false;
      primeUtterRef.current = null;
    }
  }, [loadVoices]);

  const ensureElement = useCallback(() => {
    if (!audioRef.current) {
      const el = new Audio();
      el.preload = 'auto';
      el.crossOrigin = 'anonymous';
      el.setAttribute('playsinline', '');
      audioRef.current = el;
    }
    return audioRef.current;
  }, []);

  const ensureGraph = useCallback(async () => {
    const el = ensureElement();
    if (!ctxRef.current) {
      try {
        const AC = window.AudioContext || window.webkitAudioContext;
        if (AC) {
          const ctx = new AC();
          const analyser = ctx.createAnalyser();
          analyser.fftSize = 1024;
          analyser.smoothingTimeConstant = 0.72;
          const source = ctx.createMediaElementSource(el);
          source.connect(analyser);
          analyser.connect(ctx.destination);
          ctxRef.current = ctx;
          analyserRef.current = analyser;
          freqRef.current = new Uint8Array(analyser.frequencyBinCount);
        }
      } catch {
        ctxRef.current = null;
        analyserRef.current = null;
        freqRef.current = null;
      }
    }
    if (ctxRef.current?.state === 'suspended') {
      // Do not block speech on the audio graph resume promise: some
      // WebViews resolve it late, and the reply must reach TTS right away.
      try {
        ctxRef.current.resume().catch(() => {});
      } catch {
        // The next user gesture will unlock it.
      }
    }
    setUnlocked(true);
    return el;
  }, [ensureElement]);

  const stopTransport = useCallback(() => {
    const wasLocal = providerRef.current === 'local';
    if (sessionIdRef.current) {
      const id = sessionIdRef.current;
      sessionIdRef.current = null;
      fetch(`/api/tts/session/${encodeURIComponent(id)}`, { method: 'DELETE' }).catch(() => {});
    }
    if (localTimerRef.current) {
      clearTimeout(localTimerRef.current);
      localTimerRef.current = null;
    }
    const cleanup = browserCleanupRef.current;
    browserCleanupRef.current = null;
    if (cleanup) {
      try {
        cleanup(true);
      } catch {
        // Ignore.
      }
    } else if (providerRef.current === 'browser') {
      try {
        window.speechSynthesis?.cancel();
      } catch {
        // Ignore.
      }
    }
    if (wasLocal) {
      fetch('/api/tts/local-stop', { method: 'POST' }).catch(() => {});
    }
    const el = audioRef.current;
    if (el) {
      el.onended = null;
      el.onerror = null;
      try {
        el.pause();
      } catch {
        // Ignore.
      }
      el.removeAttribute('src');
      try {
        el.load();
      } catch {
        // Ignore.
      }
    }
  }, []);

  /** Speak with the installed system voice (Windows SAPI) through the backend. */
  const speakLocal = useCallback(async (text, token, reason, notify = true) => {
    if (token !== tokenRef.current) return null;
    let response;
    let data = {};
    try {
      response = await fetch('/api/tts/local-speak', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ text, lang: targetSpeechLang() }),
      });
      const raw = await response.text();
      try {
        data = raw ? JSON.parse(raw) : {};
      } catch {
        data = {};
      }
    } catch {
      if (token !== tokenRef.current) return null;
      speakingRef.current = false;
      providerRef.current = 'none';
      cbRef.current.onSpeakingEnd?.('none');
      cbRef.current.onError?.('Could not reach the system voice. Add a Fish Audio key in Settings, or install an English voice on this PC.');
      return 'none';
    }
    if (token !== tokenRef.current) {
      if (response.ok) fetch('/api/tts/local-stop', { method: 'POST' }).catch(() => {});
      return null;
    }
    if (!response.ok || data.ok === false) {
      speakingRef.current = false;
      providerRef.current = 'none';
      cbRef.current.onSpeakingEnd?.('none');
      cbRef.current.onError?.(data.error || 'No speech voice is available. Add a Fish Audio key in Settings, or install an English voice on this PC.');
      return 'none';
    }
    providerRef.current = 'local';
    speakingRef.current = true;
    if (notify && reason) cbRef.current.onFallback?.(reason);
    cbRef.current.onSpeakingStart?.('local');
    localTimerRef.current = setTimeout(() => {
      localTimerRef.current = null;
      if (token !== tokenRef.current) return;
      speakingRef.current = false;
      if (providerRef.current === 'local') providerRef.current = 'none';
      cbRef.current.onSpeakingEnd?.('local');
    }, estimateSpeechMs(text));
    return 'local';
  }, []);

  const speakBrowser = useCallback(
    async (text, token, reason, notify = true, attempt = {}) => {
      if (token !== tokenRef.current) return null;
      const synth = window.speechSynthesis;
      const Utter = window.SpeechSynthesisUtterance;
      if (!synth || !Utter) {
        return speakLocal(text, token, 'The browser has no speech voice. Using the system voice.', notify);
      }
      if (!voicesRef.current.length) loadVoices();
      const desktop = typeof window !== 'undefined' && !!window.jarvisDesktop;
      // The desktop app has a local system voice. Skip the slow wait for a
      // browser voice when the WebView has none, so speech starts quickly.
      if (desktop && !voicesRef.current.length) {
        return speakLocal(text, token, 'The browser has no speech voice. Using the system voice.', notify);
      }
      const voice = attempt.useDefaultVoice ? null : pickBrowserVoice(voicesRef.current);
      const chunks = chunkSpeech(text);
      let finished = false;
      let started = false;
      let startTimer = null;
      let safetyTimer = null;

      const clearTimers = () => {
        clearTimeout(startTimer);
        clearTimeout(safetyTimer);
        startTimer = null;
        safetyTimer = null;
      };
      const cleanup = (cancelSynth) => {
        if (finished) return;
        finished = true;
        clearTimers();
        if (browserCleanupRef.current === cleanup) browserCleanupRef.current = null;
        if (cancelSynth) {
          try {
            synth.cancel();
          } catch {
            // Ignore.
          }
        }
      };
      browserCleanupRef.current = cleanup;

      const finish = () => {
        if (finished) return;
        cleanup(false);
        if (token !== tokenRef.current) return;
        speakingRef.current = false;
        if (providerRef.current === 'browser') providerRef.current = 'none';
        cbRef.current.onSpeakingEnd?.('browser');
      };

      const tryLocal = (cause) => {
        if (finished) return null;
        cleanup(true);
        if (token !== tokenRef.current) return null;
        speakingRef.current = false;
        providerRef.current = 'none';
        const note = notify ? 'The browser voice did not start. Using the system voice.' : reason;
        return speakLocal(text, token, note, notify);
      };

      providerRef.current = 'browser';
      speakingRef.current = true;
      if (notify && reason) cbRef.current.onFallback?.(reason);
      cbRef.current.onSpeakingStart?.('browser');

      const speakChunk = (index, useDefaultVoice) => {
        if (finished || token !== tokenRef.current) return;
        if (index >= chunks.length) {
          finish();
          return;
        }
        const activeVoice = useDefaultVoice ? null : voice;
        let utter;
        try {
          utter = new Utter(chunks[index]);
        } catch {
          tryLocal('synthesis-unavailable');
          return;
        }
        if (activeVoice) utter.voice = activeVoice;
        utter.lang = activeVoice?.lang || targetSpeechLang();
        utter.rate = 1.02;
        utter.pitch = 0.95;
        utter.volume = 1;
        utter.onstart = () => {
          if (finished || token !== tokenRef.current) return;
          started = true;
          clearTimeout(startTimer);
          startTimer = null;
        };
        utter.onend = () => {
          if (finished || token !== tokenRef.current) return;
          speakChunk(index + 1, useDefaultVoice);
        };
        utter.onerror = (event) => {
          if (finished || token !== tokenRef.current) return;
          const code = String(event?.error || 'unknown');
          if (code === 'canceled' || code === 'interrupted') {
            finish();
            return;
          }
          if (!useDefaultVoice && activeVoice && (code === 'voice-unavailable' || code === 'language-unavailable')) {
            setTimeout(() => {
              if (!finished && token === tokenRef.current) speakChunk(index, true);
            }, 60);
            return;
          }
          tryLocal(code);
        };
        try {
          if (synth.paused) synth.resume();
          synth.speak(utter);
        } catch {
          tryLocal('synthesis-unavailable');
          return;
        }
        if (!started) {
          clearTimeout(startTimer);
          startTimer = setTimeout(() => {
            if (finished || token !== tokenRef.current || started) return;
            try {
              if (synth.paused) synth.resume();
            } catch {
              // Ignore.
            }
            startTimer = setTimeout(() => {
              if (!finished && token === tokenRef.current && !started) tryLocal('no-start');
            }, desktop ? 500 : 1400);
          }, desktop ? 700 : 1700);
        }
      };

      safetyTimer = setTimeout(finish, Math.min(180000, 14000 + String(text).length * 130));
      speakChunk(0, !!attempt.useDefaultVoice);
      return 'browser';
    },
    [loadVoices, speakLocal]
  );

  const unlock = useCallback(async () => {
    primeSpeech();
    await ensureGraph();
  }, [ensureGraph, primeSpeech]);

  const speak = useCallback(
    async (text, { messageId = null } = {}) => {
      const clean = String(text || '').trim();
      if (!clean) return null;
      const token = tokenRef.current + 1;
      tokenRef.current = token;
      speakingRef.current = false;
      stopTransport();
      providerRef.current = 'none';
      try {
        if (typeof navigator !== 'undefined' && navigator.userActivation?.isActive) primeSpeech();
      } catch {
        // Ignore.
      }

      const el = await ensureGraph();
      if (token !== tokenRef.current) return null;

      let data;
      try {
        const response = await fetch('/api/tts/speak', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ text: clean, messageId }),
        });
        const raw = await response.text();
        try {
          data = raw ? JSON.parse(raw) : {};
        } catch {
          data = {};
        }
        if (!response.ok) {
          if (token !== tokenRef.current) return null;
          const base =
            response.status === 503 && data.code === 'fish_key_missing'
              ? 'Fish Audio key is missing.'
              : data.error || 'Fish Audio is unavailable.';
          return speakBrowser(clean, token, withFallbackNote(base));
        }
      } catch {
        if (token !== tokenRef.current) return null;
        return speakBrowser(clean, token, 'Could not reach Fish Audio. Using the browser voice.');
      }

      if (token !== tokenRef.current) {
        if (data?.id) fetch(`/api/tts/session/${encodeURIComponent(data.id)}`, { method: 'DELETE' }).catch(() => {});
        return null;
      }

      const sessionId = data.id;
      const parts = Array.isArray(data.parts) && data.parts.length ? data.parts.map((part) => String(part.text || '')) : null;
      sessionIdRef.current = sessionId;
      providerRef.current = 'fish';
      speakingRef.current = true;
      cbRef.current.onSpeakingStart?.('fish');

      el.onended = async () => {
        if (token !== tokenRef.current) return;
        // A multi-part reply can end early when a later Fish Audio part fails.
        // Ask the backend what played; if a part failed, speak the rest with
        // the browser voice instead of losing words.
        if (parts && parts.length > 1) {
          let failedAt = null;
          try {
            const response = await fetch(`/api/tts/session/${encodeURIComponent(sessionId)}`);
            if (token !== tokenRef.current) return;
            if (response.ok) {
              const status = await response.json();
              if (Number.isInteger(status?.failedAt)) failedAt = status.failedAt;
            }
          } catch {
            // Treat an unreachable status check as a normal end.
          }
          if (token !== tokenRef.current) return;
          if (failedAt !== null && failedAt < parts.length) {
            const remainder = parts.slice(failedAt).join(' ').trim();
            if (remainder) {
              stopTransport();
              await speakBrowser(remainder, token, 'Fish Audio could not finish the reply. The rest uses the browser voice.');
              return;
            }
          }
        }
        speakingRef.current = false;
        if (providerRef.current === 'fish') providerRef.current = 'none';
        sessionIdRef.current = null;
        cbRef.current.onSpeakingEnd?.('fish');
      };
      el.onerror = () => {
        if (token !== tokenRef.current) return;
        if (providerRef.current !== 'fish') return;
        stopTransport();
        speakingRef.current = false;
        providerRef.current = 'none';
        speakBrowser(clean, token, 'The Fish Audio stream was interrupted. Switching to the browser voice.');
      };

      el.src = `${data.streamUrl}${data.streamUrl.includes('?') ? '&' : '?'}t=${Date.now()}`;
      try {
        if (ctxRef.current?.state === 'suspended') {
          try {
            ctxRef.current.resume().catch(() => {});
          } catch {
            // Ignore.
          }
        }
        await el.play();
        return 'fish';
      } catch (error) {
        if (token !== tokenRef.current) return null;
        // The media error handler above may already have started the fallback.
        if (providerRef.current !== 'fish') return null;
        stopTransport();
        speakingRef.current = false;
        providerRef.current = 'none';
        return speakBrowser(clean, token, 'Fish Audio playback failed. Switching to the browser voice.');
      }
    },
    [ensureGraph, primeSpeech, speakBrowser, stopTransport]
  );

  const stopSpeaking = useCallback(() => {
    tokenRef.current += 1;
    const wasSpeaking = speakingRef.current;
    stopTransport();
    speakingRef.current = false;
    providerRef.current = 'none';
    if (wasSpeaking) cbRef.current.onSpeakingEnd?.('stopped');
  }, [stopTransport]);

  /** Live output spectrum for the orb. Returns null unless Fish audio is playing. */
  const getSpectrum = useCallback(() => {
    if (providerRef.current !== 'fish' || !speakingRef.current) return null;
    const analyser = analyserRef.current;
    const data = freqRef.current;
    if (!analyser || !data) return null;
    analyser.getByteFrequencyData(data);
    return { data, sampleRate: ctxRef.current?.sampleRate || 44100, bins: data.length };
  }, []);

  const isSpeaking = useCallback(() => speakingRef.current, []);

  useEffect(() => {
    return () => {
      tokenRef.current += 1;
      stopTransport();
      try {
        ctxRef.current?.close();
      } catch {
        // Ignore.
      }
    };
  }, [stopTransport]);

  return { speak, stopSpeaking, getSpectrum, isSpeaking, unlock, unlocked };
}
