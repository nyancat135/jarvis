/*
 * Hidden microphone capture worker for the J.A.R.V.I.S. desktop app.
 * Connects to the local backend over /voice and streams mono PCM while the
 * backend asks for the microphone (push-to-talk, tap-to-talk, or wake word).
 * It runs in a hidden webview/window, so it must work while the HUD is
 * minimized, hidden in the tray, or not focused.
 *
 * Audio path: getUserMedia -> AudioWorklet (or ScriptProcessor fallback) ->
 * Int16 PCM over the WebSocket. The backend resamples from the sampleRate
 * reported in `capture-started`, so 44.1/48 kHz audio devices work too.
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
  let generation = 0;
  let stream = null;
  let ctx = null;
  let source = null;
  let node = null;
  let sink = null;
  let lastDeviceKey = '';
  const state = { wakeArmed: false, micDeviceId: '' };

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
      return {
        code: 'mic_denied',
        message:
          'Microphone access was denied. Allow the microphone for J.A.R.V.I.S. in Windows Settings, Privacy and security, Microphone, then try again.',
      };
    }
    if (name === 'NotFoundError') {
      return {
        code: 'mic_not_found',
        message: 'No microphone was found. Connect a microphone, then pick it in Settings, Voice.',
      };
    }
    if (name === 'OverconstrainedError') {
      return {
        code: 'mic_not_found',
        message: 'The selected microphone is no longer available. Pick another microphone in Settings, Voice.',
      };
    }
    if (name === 'NotReadableError' || name === 'AbortError') {
      return {
        code: 'mic_busy',
        message: 'The microphone is busy or unavailable. Close other apps that use it, then try again.',
      };
    }
    if (name === 'AudioBlockedError') {
      return {
        code: 'audio_blocked',
        message: 'The system blocked audio capture for the hidden window. Restart J.A.R.V.I.S. and try again.',
      };
    }
    if (name === 'NotSupportedError') {
      return {
        code: 'mic_unsupported',
        message: 'This system does not let J.A.R.V.I.S. use a microphone. Check that microphone access is enabled, then try again.',
      };
    }
    return {
      code: 'mic_error',
      message: `Microphone capture failed. ${String(error?.message || name || 'Unknown error').slice(0, 160)}`,
    };
  }

  function reportMicError(error) {
    const info = describeMicError(error);
    setStatus(info.message);
    send({ type: 'error', ...info });
  }

  async function refreshDevices(force = false) {
    if (!navigator.mediaDevices || !navigator.mediaDevices.enumerateDevices) return;
    try {
      const all = await navigator.mediaDevices.enumerateDevices();
      const inputs = all.filter((device) => device.kind === 'audioinput');
      const seen = new Set();
      const devices = [{ id: 'default', label: 'System default microphone' }];
      let index = 0;
      for (const device of inputs) {
        const id = String(device.deviceId || '').trim();
        if (!id || id === 'default' || seen.has(id)) continue;
        seen.add(id);
        index += 1;
        devices.push({ id, label: String(device.label || '').trim() || `Microphone ${index}` });
      }
      const key = JSON.stringify(devices);
      if (force || key !== lastDeviceKey) {
        lastDeviceKey = key;
        send({ type: 'devices', devices });
      }
    } catch {
      // Device listing is best effort; capture still uses the default device.
    }
  }

  function closeLocalStream(localStream, localCtx) {
    try {
      localStream?.getTracks().forEach((track) => {
        track.onended = null;
        track.stop();
      });
    } catch {
      // Ignore.
    }
    try {
      if (localCtx && localCtx.state !== 'closed') return localCtx.close();
    } catch {
      // Ignore.
    }
    return Promise.resolve();
  }

  async function openStream() {
    if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {
      throw Object.assign(new Error('getUserMedia is not available'), { name: 'NotSupportedError' });
    }
    const audio = {
      channelCount: 1,
      echoCancellation: true,
      noiseSuppression: true,
      autoGainControl: true,
    };
    const wanted = String(state.micDeviceId || '').trim();
    if (wanted && wanted !== 'default') {
      try {
        return await navigator.mediaDevices.getUserMedia({
          audio: { ...audio, deviceId: { exact: wanted } },
          video: false,
        });
      } catch (error) {
        const name = String(error?.name || '');
        if (name !== 'OverconstrainedError' && name !== 'NotFoundError') throw error;
        send({
          type: 'notice',
          code: 'mic_fallback',
          message: 'The selected microphone was not available. Using the system default microphone.',
        });
      }
    }
    return navigator.mediaDevices.getUserMedia({
      audio: { ...audio, sampleRate: TARGET_RATE },
      video: false,
    });
  }

  function floatToPcm16(input) {
    const pcm = new Int16Array(input.length);
    for (let i = 0; i < input.length; i += 1) {
      let sample = input[i];
      if (sample > 1) sample = 1;
      else if (sample < -1) sample = -1;
      pcm[i] = sample < 0 ? sample * 0x8000 : sample * 0x7fff;
    }
    return pcm.buffer;
  }

  async function startCapture() {
    if (capturing || starting) return;
    starting = true;
    const myGen = ++generation;
    let committed = false;
    let localStream = null;
    let localCtx = null;
    let localSource = null;
    let localNode = null;
    let localSink = null;
    let workletLoaded = false;
    try {
      localStream = await openStream();
      if (myGen !== generation || !wantCapture) return;

      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      if (!AudioCtx) {
        throw Object.assign(new Error('Web Audio is not available'), { name: 'NotSupportedError' });
      }
      try {
        localCtx = new AudioCtx({ sampleRate: TARGET_RATE });
      } catch {
        localCtx = new AudioCtx();
      }
      if (localCtx.state === 'suspended') {
        try {
          await Promise.race([
            localCtx.resume(),
            new Promise((resolve) => setTimeout(resolve, 1500)),
          ]);
        } catch {
          // Handled by the state check below.
        }
      }
      if (localCtx.state !== 'running') {
        throw Object.assign(new Error('AudioContext is suspended'), { name: 'AudioBlockedError' });
      }
      if (myGen !== generation || !wantCapture) return;

      localSource = localCtx.createMediaStreamSource(localStream);
      localSink = localCtx.createGain();
      localSink.gain.value = 0;

      // Preferred path: AudioWorklet (fast, off the main thread).
      if (localCtx.audioWorklet && typeof AudioWorkletNode !== 'undefined') {
        try {
          if (!workletLoaded) {
            await localCtx.audioWorklet.addModule('/voice-worklet.js');
            workletLoaded = true;
          }
          localNode = new AudioWorkletNode(localCtx, 'pcm-capture');
          localNode.port.onmessage = (event) => {
            if (capturing && ws && ws.readyState === 1) {
              try {
                ws.send(event.data);
              } catch {
                // Ignore a transient socket error; onclose handles reconnects.
              }
            }
          };
          localSource.connect(localNode);
          localNode.connect(localSink);
          localSink.connect(localCtx.destination);
        } catch {
          try {
            localNode?.disconnect?.();
            localSource.disconnect();
          } catch {
            // Ignore.
          }
          localNode = null;
        }
      }

      // Fallback path: ScriptProcessorNode (works in older webviews).
      if (!localNode) {
        const processor = localCtx.createScriptProcessor(4096, 1, 1);
        processor.onaudioprocess = (event) => {
          if (!capturing || !ws || ws.readyState !== 1) return;
          try {
            ws.send(floatToPcm16(event.inputBuffer.getChannelData(0)));
          } catch {
            // Ignore.
          }
        };
        localSource.connect(processor);
        processor.connect(localSink);
        localSink.connect(localCtx.destination);
        localNode = processor;
      }

      if (myGen !== generation || !wantCapture) return;

      stream = localStream;
      ctx = localCtx;
      source = localSource;
      node = localNode;
      sink = localSink;
      capturing = true;
      committed = true;

      localStream.getAudioTracks().forEach((track) => {
        track.onended = () => {
          if (!capturing || stream !== localStream) return;
          stopCapture();
          send({
            type: 'error',
            code: 'mic_disconnected',
            message: 'The microphone was disconnected. Reconnect it, then try again.',
          });
        };
      });

      setStatus('Microphone streaming to J.A.R.V.I.S.');
      send({ type: 'capture-started', sampleRate: ctx.sampleRate });
      refreshDevices();
      if (!wantCapture) await stopCapture();
    } catch (error) {
      await closeLocalStream(localStream, localCtx);
      localStream = null;
      localCtx = null;
      // Only report errors for the active attempt (not after a cancel).
      if (myGen === generation && wantCapture) {
        reportMicError(error);
      }
    } finally {
      if (myGen === generation) starting = false;
      if (!committed) {
        await closeLocalStream(localStream, localCtx);
        if (wantCapture && !capturing && myGen === generation) {
          setTimeout(() => applyCapture(), 0);
        }
      }
    }
  }

  async function stopCapture() {
    generation += 1;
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
      if (activeNode) {
        if (activeNode.port) activeNode.port.onmessage = null;
        activeNode.onaudioprocess = null;
      }
    } catch {
      // Ignore.
    }
    await closeLocalStream(activeStream, activeCtx);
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

  async function handleStateMessage(msg) {
    const nextId = typeof msg.micDeviceId === 'string' ? msg.micDeviceId : state.micDeviceId;
    const changed = nextId !== state.micDeviceId;
    state.micDeviceId = nextId;
    state.wakeArmed = !!msg.wakeArmed;
    if (changed && wantCapture) {
      await stopCapture();
      if (wantCapture) await startCapture();
    }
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
      refreshDevices(true);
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
      } else if (msg.type === 'state') {
        handleStateMessage(msg);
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

  try {
    if (navigator.mediaDevices && navigator.mediaDevices.addEventListener) {
      navigator.mediaDevices.addEventListener('devicechange', () => refreshDevices(true));
    }
  } catch {
    // Ignore.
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
