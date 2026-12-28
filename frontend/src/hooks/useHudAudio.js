import { useCallback, useEffect, useRef, useState } from 'react';

function withFallbackNote(message) {
  const text = String(message || '').trim() || 'Fish Audio is unavailable.';
  return /browser voice/i.test(text) ? text : `${text} Using the browser voice.`;
}

/**
 * Voice output pipeline:
 *  - Fish Audio MP3 streams are fetched through the local backend into an
 *    <audio> element. A Web Audio AnalyserNode exposes live spectrum data so
 *    the orb is physically synced to the voice stream.
 *  - If the key is missing, Fish fails, playback is interrupted, or autoplay
 *    is blocked, playback falls back to the browser's speechSynthesis voice.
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
      try {
        await ctxRef.current.resume();
      } catch {
        // The next user gesture will unlock it.
      }
    }
    setUnlocked(true);
    return el;
  }, [ensureElement]);

  const stopTransport = useCallback(() => {
    if (sessionIdRef.current) {
      const id = sessionIdRef.current;
      sessionIdRef.current = null;
      fetch(`/api/tts/session/${encodeURIComponent(id)}`, { method: 'DELETE' }).catch(() => {});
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
    try {
      window.speechSynthesis?.cancel();
    } catch {
      // Ignore.
    }
  }, []);

  const speakBrowser = useCallback((text, token, reason, notify = true) => {
    if (token !== tokenRef.current) return 'none';
    const synth = window.speechSynthesis;
    const Utter = window.SpeechSynthesisUtterance;
    if (!synth || !Utter) {
      speakingRef.current = false;
      providerRef.current = 'none';
      cbRef.current.onSpeakingEnd?.('none');
      cbRef.current.onError?.('No voice playback is available in this browser.');
      return 'none';
    }
    try {
      synth.cancel();
      const utter = new Utter(text);
      utter.lang = 'en-GB';
      utter.rate = 1.02;
      utter.pitch = 0.9;
      utter.volume = 1;
      const voices = synth.getVoices?.() || [];
      const preferred =
        voices.find((v) => /^en-GB/i.test(v.lang) && /male|daniel|george|arthur|ryan|google uk english male/i.test(v.name)) ||
        voices.find((v) => /^en-GB/i.test(v.lang)) ||
        voices.find((v) => /^en-US/i.test(v.lang) && /male|david|guy|google us english/i.test(v.name)) ||
        voices.find((v) => /^en/i.test(v.lang));
      if (preferred) utter.voice = preferred;

      providerRef.current = 'browser';
      speakingRef.current = true;
      utter.onstart = () => {
        if (token !== tokenRef.current) return;
        cbRef.current.onSpeakingStart?.('browser');
      };
      utter.onend = () => {
        if (token !== tokenRef.current) return;
        speakingRef.current = false;
        providerRef.current = 'none';
        cbRef.current.onSpeakingEnd?.('browser');
      };
      utter.onerror = () => {
        if (token !== tokenRef.current) return;
        speakingRef.current = false;
        providerRef.current = 'none';
        cbRef.current.onSpeakingEnd?.('browser');
      };
      if (notify) cbRef.current.onFallback?.(reason || 'Using the browser voice.');
      cbRef.current.onSpeakingStart?.('browser');
      synth.speak(utter);
      return 'browser';
    } catch {
      speakingRef.current = false;
      providerRef.current = 'none';
      cbRef.current.onSpeakingEnd?.('none');
      cbRef.current.onError?.('Voice playback could not start.');
      return 'none';
    }
  }, []);

  const unlock = useCallback(async () => {
    await ensureGraph();
  }, [ensureGraph]);

  const speak = useCallback(
    async (text, { messageId = null } = {}) => {
      const clean = String(text || '').trim();
      if (!clean) return null;
      const token = tokenRef.current + 1;
      tokenRef.current = token;
      speakingRef.current = false;
      providerRef.current = 'none';
      stopTransport();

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
              speakBrowser(remainder, token, 'Fish Audio could not finish the reply. The rest uses the browser voice.');
              return;
            }
          }
        }
        speakingRef.current = false;
        providerRef.current = 'none';
        sessionIdRef.current = null;
        cbRef.current.onSpeakingEnd?.('fish');
      };
      el.onerror = () => {
        if (token !== tokenRef.current) return;
        if (providerRef.current !== 'fish') return;
        stopTransport();
        speakBrowser(clean, token, 'The Fish Audio stream was interrupted. Switching to the browser voice.');
      };

      el.src = `${data.streamUrl}${data.streamUrl.includes('?') ? '&' : '?'}t=${Date.now()}`;
      try {
        if (ctxRef.current?.state === 'suspended') {
          await ctxRef.current.resume().catch(() => {});
        }
        await el.play();
        return 'fish';
      } catch (error) {
        if (token !== tokenRef.current) return null;
        // The media error handler above may already have started the browser fallback.
        if (providerRef.current !== 'fish') return null;
        stopTransport();
        if (error?.name === 'NotAllowedError') {
          speakingRef.current = false;
          providerRef.current = 'none';
          cbRef.current.onSpeakingEnd?.('none');
          cbRef.current.onError?.('The browser blocked audio playback. Tap the HUD once, then try again.');
          return 'blocked';
        }
        return speakBrowser(clean, token, 'Fish Audio playback failed. Switching to the browser voice.');
      }
    },
    [ensureGraph, speakBrowser, stopTransport]
  );

  const stopSpeaking = useCallback(() => {
    tokenRef.current += 1;
    const wasSpeaking = speakingRef.current;
    speakingRef.current = false;
    providerRef.current = 'none';
    stopTransport();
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
