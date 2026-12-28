/*
 * One-shot microphone test for the setup check. It asks for the microphone,
 * listens for about 1.5 seconds and measures the loudest frame. The result is
 * a small object that /api/setup/check reads to name microphone problems.
 */
export async function probeMicrophone(deviceId = '') {
  let permission = 'unknown';
  try {
    if (navigator.permissions?.query) {
      const status = await navigator.permissions.query({ name: 'microphone' });
      if (status?.state) permission = status.state;
    }
  } catch {
    // The Permissions API does not know the microphone in this browser.
  }

  const media = typeof navigator !== 'undefined' ? navigator.mediaDevices : null;
  if (!media?.getUserMedia) {
    return {
      outcome: 'unsupported',
      permission,
      level: 0,
      message: 'This window cannot use a microphone. Open J.A.R.V.I.S. in its desktop app, or in Chrome or Edge.',
    };
  }

  let stream = null;
  let ctx = null;
  try {
    const audio = { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true };
    const wanted = String(deviceId || '').trim();
    if (wanted && wanted !== 'default') {
      try {
        stream = await media.getUserMedia({ audio: { ...audio, deviceId: { exact: wanted } }, video: false });
      } catch (error) {
        const name = String(error?.name || '');
        if (name !== 'OverconstrainedError' && name !== 'NotFoundError') throw error;
      }
    }
    if (!stream) {
      stream = await media.getUserMedia({ audio, video: false });
    }
    permission = 'granted';

    const AudioCtx = window.AudioContext || window.webkitAudioContext;
    if (!AudioCtx) {
      return { outcome: 'unsupported', permission, level: 0, message: 'Web Audio is not available in this window.' };
    }
    ctx = new AudioCtx();
    if (ctx.state === 'suspended') {
      try {
        await ctx.resume();
      } catch {
        // The measurement below still reads silence.
      }
    }
    const source = ctx.createMediaStreamSource(stream);
    const analyser = ctx.createAnalyser();
    analyser.fftSize = 2048;
    source.connect(analyser);
    const buffer = new Float32Array(analyser.fftSize);
    let peak = 0;
    const started = performance.now();
    while (performance.now() - started < 1500) {
      analyser.getFloatTimeDomainData(buffer);
      let sum = 0;
      for (let i = 0; i < buffer.length; i += 1) sum += buffer[i] * buffer[i];
      const rms = Math.sqrt(sum / buffer.length);
      if (rms > peak) peak = rms;
      await new Promise((resolve) => setTimeout(resolve, 80));
    }
    const level = Math.max(0, Math.min(100, Math.round(peak * 500)));
    if (peak >= 0.005) {
      return { outcome: 'heard', permission, level, message: 'Heard sound.' };
    }
    return {
      outcome: 'silent',
      permission,
      level,
      message: 'No sound was heard. Speak while the test runs, and check that the microphone is not muted.',
    };
  } catch (error) {
    const name = String(error?.name || '');
    if (name === 'NotAllowedError' || name === 'SecurityError') {
      return {
        outcome: 'denied',
        permission: 'denied',
        level: 0,
        message: 'Microphone access is blocked. Allow the microphone in Windows Settings, Privacy and security, Microphone, then run the check again.',
      };
    }
    if (name === 'NotFoundError' || name === 'OverconstrainedError') {
      return {
        outcome: 'not_found',
        permission,
        level: 0,
        message: 'No microphone was found. Connect a microphone and run the check again.',
      };
    }
    if (name === 'NotReadableError' || name === 'AbortError') {
      return {
        outcome: 'busy',
        permission,
        level: 0,
        message: 'The microphone is busy. Close the other app that uses it, then run the check again.',
      };
    }
    return {
      outcome: 'error',
      permission,
      level: 0,
      message: `The microphone test failed. ${String(error?.message || name || 'Unknown error').slice(0, 160)}`,
    };
  } finally {
    try {
      stream?.getTracks().forEach((track) => track.stop());
    } catch {
      // Ignore.
    }
    try {
      if (ctx && ctx.state !== 'closed') await ctx.close();
    } catch {
      // Ignore.
    }
  }
}
