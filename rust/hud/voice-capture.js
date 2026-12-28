/*
 * Hidden microphone capture worker for the J.A.R.V.I.S. desktop app.
 * Connects to the local backend over /voice and streams 16 kHz mono PCM
 * while the backend asks for the microphone (push-to-talk, tap-to-talk, or
 * wake word). Runs in a hidden Electron window so it keeps working when the
 * HUD window is minimized, hidden in the tray, or not focused.
 */
(() => {
  const statusEl = document.getElementById('status');
  const WS_URL = `${location.protocol === 'https:' ? 'wss:' : 'ws:'}//${location.host}/voice`;
  const TARGET_RATE = 16000;

  let ws = null;
  let reconnectTimer = null;
  let wantCapture = false;
  let capturing = false;
  let starting = false;
  let stream = null;
  let ctx = null;
  let source = null;
  let node = null;
  let sink = null;

  function setStatus(text) {
    if (statusEl) statusEl.textContent = text;
  }

  function send(payload) {
    if (ws && ws.readyState === 1) {
      try {
        ws.send(JSON.stringify(payload));
      } catch {
        // The socket is closing; onclose reconnects.
      }
    }
  }

  function describeMicError(error) {
    const name = String(error?.name || '');
    if (name === 'NotAllowedError' || name === 'SecurityError') {
      return { code: 'mic_denied', message: 'Microphone access was denied. Allow the microphone for J.A.R.V.I.S., then try again.' };
    }
    if (name === 'NotFoundError' || name === 'OverconstrainedError') {
      return { code: 'mic_not_found', message: 'No microphone was found. Check that one is connected and enabled.' };
    }
    if (name === 'NotReadableError' || name === 'AbortError') {
      return { code: 'mic_busy', message: 'The microphone is busy or unavailable. Close other apps that use it, then try again.' };
    }
    return { code: 'mic_error', message: `Microphone capture failed. ${String(error?.message || name || 'Unknown error').slice(0, 160)}` };
  }

  function reportMicError(error) {
    const info = describeMicError(error);
    setStatus(info.message);
    send({ type: 'error', ...info });
  }

  async function startCapture() {
    if (capturing || starting) return;
    starting = true;
    try {
      if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {
        throw Object.assign(new Error('getUserMedia is not available'), { name: 'NotSupportedError' });
      }
      stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          channelCount: 1,
          echoCancellation: true,
          noiseSuppression: true,
          autoGainControl: true,
          sampleRate: TARGET_RATE,
        },
        video: false,
      });
      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      try {
        ctx = new AudioCtx({ sampleRate: TARGET_RATE });
      } catch {
        ctx = new AudioCtx();
      }
      if (ctx.state === 'suspended') {
        try {
          await ctx.resume();
        } catch {
          // The audio graph still runs once the context is allowed to start.
        }
      }
      await ctx.audioWorklet.addModule('/voice-worklet.js');
      source = ctx.createMediaStreamSource(stream);
      node = new AudioWorkletNode(ctx, 'pcm-capture');
      node.port.onmessage = (event) => {
        if (ws && ws.readyState === 1 && capturing) {
          try {
            ws.send(event.data);
          } catch {
            // Ignore a transient socket error; onclose handles reconnects.
          }
        }
      };
      // ScriptProcessor/AudioWorklet needs a path to the destination. A zero-gain
      // sink keeps the graph running without playing the microphone back.
      sink = ctx.createGain();
      sink.gain.value = 0;
      source.connect(node);
      node.connect(sink);
      sink.connect(ctx.destination);
      capturing = true;
      setStatus('Microphone streaming to J.A.R.V.I.S.');
      send({ type: 'capture-started', sampleRate: ctx.sampleRate });
      if (!wantCapture) await stopCapture();
    } catch (error) {
      await stopCapture();
      reportMicError(error);
    } finally {
      starting = false;
    }
  }

  async function stopCapture() {
    capturing = false;
    const activeStream = stream;
    const activeCtx = ctx;
    const activeNode = node;
    stream = null;
    ctx = null;
    source = null;
    node = null;
    sink = null;
    try {
      if (activeNode) activeNode.port.onmessage = null;
    } catch {
      // Ignore.
    }
    try {
      activeStream?.getTracks().forEach((track) => track.stop());
    } catch {
      // Ignore.
    }
    try {
      if (activeCtx && activeCtx.state !== 'closed') await activeCtx.close();
    } catch {
      // Ignore.
    }
    setStatus('Voice capture idle');
  }

  async function applyCapture() {
    if (wantCapture) await startCapture();
    else await stopCapture();
  }

  function scheduleReconnect() {
    if (reconnectTimer) return;
    reconnectTimer = setTimeout(() => {
      reconnectTimer = null;
      connect();
    }, 800);
  }

  function connect() {
    let socket;
    try {
      socket = new WebSocket(WS_URL);
    } catch {
      scheduleReconnect();
      return;
    }
    ws = socket;
    socket.onopen = () => {
      send({ type: 'hello', sampleRate: TARGET_RATE, worker: 'jarvis-voice-capture' });
      if (wantCapture) applyCapture();
    };
    socket.onmessage = (event) => {
      let msg;
      try {
        msg = JSON.parse(String(event.data));
      } catch {
        return;
      }
      if (msg.type === 'capture') {
        wantCapture = !!msg.on;
        applyCapture();
      }
    };
    socket.onclose = () => {
      if (ws === socket) ws = null;
      wantCapture = false;
      stopCapture();
      scheduleReconnect();
    };
    socket.onerror = () => {
      try {
        socket.close();
      } catch {
        // Ignore.
      }
    };
  }

  window.addEventListener('beforeunload', () => {
    try {
      if (ws) ws.close();
    } catch {
      // Ignore.
    }
  });

  connect();
})();
