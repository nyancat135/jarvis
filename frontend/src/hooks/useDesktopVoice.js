import { useCallback, useEffect, useRef, useState } from 'react';
import { wsUrl } from '../api.js';

/**
 * Voice input bridge for the J.A.R.V.I.S. desktop app (Electron).
 *
 * Microphone capture and local speech recognition run in the desktop shell
 * and the backend, so this hook only relays state and transcribed commands.
 * It keeps working while the HUD window is minimized, hidden in the tray, or
 * not focused. Commands go through the normal App command flow, which means
 * chat, confirmations, Fish Audio streaming, browser fallback, and barge-in
 * all behave the same as typed input.
 */
export function useDesktopVoice({
  enabled = true,
  onCommand,
  onInterim,
  onListeningChange,
  onBargeIn,
  onWakeEngineChange,
  onError,
}) {
  const cbRef = useRef({});
  cbRef.current = { onCommand, onInterim, onListeningChange, onBargeIn, onWakeEngineChange, onError };

  const [status, setStatus] = useState(null);
  const [listening, setListening] = useState(false);
  const listeningRef = useRef(false);
  const engineRef = useRef(false);
  const wsRef = useRef(null);

  const notifyListening = useCallback((value) => {
    if (listeningRef.current === value) return;
    listeningRef.current = value;
    setListening(value);
    cbRef.current.onListeningChange?.(value);
  }, []);

  const setEngine = useCallback((value) => {
    if (engineRef.current === value) return;
    engineRef.current = value;
    cbRef.current.onWakeEngineChange?.(value);
  }, []);

  useEffect(() => {
    if (!enabled) {
      notifyListening(false);
      setEngine(false);
      setStatus(null);
      return undefined;
    }
    let disposed = false;
    let retryTimer = null;
    let attempts = 0;
    let socket = null;

    const schedule = () => {
      if (disposed) return;
      attempts += 1;
      retryTimer = setTimeout(connect, Math.min(4000, 500 * attempts));
    };

    const handle = (msg) => {
      switch (msg.type) {
        case 'voice_status': {
          setStatus(msg);
          setEngine(
            !!(
              msg.wakeArmed &&
              msg.captureOn &&
              msg.workerConnected &&
              !msg.micError &&
              msg.stt?.status !== 'error'
            )
          );
          if (!msg.workerConnected) notifyListening(false);
          break;
        }
        case 'voice_state': {
          if (msg.state === 'listening') {
            // Start of push-to-talk, a tap, or the follow-up after the wake word:
            // interrupt Jarvis and show the listening state.
            cbRef.current.onBargeIn?.();
            cbRef.current.onInterim?.('');
            notifyListening(true);
          } else {
            notifyListening(false);
          }
          break;
        }
        case 'voice_command': {
          notifyListening(false);
          const text = String(msg.text || '').trim();
          if (text) {
            cbRef.current.onInterim?.('');
            cbRef.current.onCommand?.(text);
          }
          break;
        }
        case 'voice_error': {
          cbRef.current.onError?.(msg.message || 'Local voice input failed.');
          break;
        }
        default:
          break;
      }
    };

    const connect = () => {
      if (disposed) return;
      try {
        socket = new WebSocket(wsUrl());
      } catch {
        schedule();
        return;
      }
      wsRef.current = socket;
      socket.onopen = () => {
        attempts = 0;
      };
      socket.onmessage = (event) => {
        let msg;
        try {
          msg = JSON.parse(event.data);
        } catch {
          return;
        }
        handle(msg);
      };
      socket.onclose = () => {
        if (wsRef.current === socket) wsRef.current = null;
        if (disposed) return;
        setStatus(null);
        setEngine(false);
        notifyListening(false);
        schedule();
      };
      socket.onerror = () => {
        try {
          socket.close();
        } catch {
          // Ignore.
        }
      };
    };

    connect();
    return () => {
      disposed = true;
      if (retryTimer) clearTimeout(retryTimer);
      try {
        socket?.close();
      } catch {
        // Ignore.
      }
      wsRef.current = null;
    };
  }, [enabled, notifyListening, setEngine]);

  const post = useCallback(async (path) => {
    try {
      const res = await fetch(path, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: '{}',
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok || data.ok === false) {
        cbRef.current.onError?.(data.error || 'Local voice input is not available.');
        return { ok: false, ...data };
      }
      return data;
    } catch {
      cbRef.current.onError?.('Could not reach the local backend.');
      return { ok: false };
    }
  }, []);

  const toggleSingle = useCallback(() => {
    if (enabled) post('/api/voice/toggle');
  }, [enabled, post]);

  const cancelActiveListening = useCallback(() => {
    if (enabled) post('/api/voice/cancel');
  }, [enabled, post]);

  const engineActive =
    !!enabled &&
    !!(
      status?.wakeArmed &&
      status?.captureOn &&
      status?.workerConnected &&
      !status?.micError &&
      status?.stt?.status !== 'error'
    );

  return {
    supported: !!enabled,
    engineActive,
    listening,
    toggleSingle,
    cancelActiveListening,
    desktop: true,
    status,
  };
}
