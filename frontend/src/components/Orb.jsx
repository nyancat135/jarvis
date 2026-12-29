import { useEffect, useRef } from 'react';

const TAU = Math.PI * 2;
const BARS = 104;

const PALETTES = {
  idle: { main: [82, 198, 255], accent: [255, 205, 74], glow: 0.14 },
  listening: { main: [102, 220, 255], accent: [255, 214, 92], glow: 0.26 },
  thinking: { main: [255, 190, 92], accent: [255, 226, 150], glow: 0.22 },
  speaking: { main: [92, 210, 255], accent: [255, 205, 74], glow: 0.28 },
};

const rgba = (rgb, alpha) => `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${alpha})`;
const clamp01 = (v) => (v < 0 ? 0 : v > 1 ? 1 : v);

export default function Orb({ state = 'idle', getSpectrum }) {
  const canvasRef = useRef(null);
  const stateRef = useRef(state);
  const spectrumRef = useRef(getSpectrum);
  stateRef.current = state;
  spectrumRef.current = getSpectrum;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return undefined;
    const ctx = canvas.getContext('2d');
    const reduceMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;
    const smooth = new Float32Array(BARS);
    const energyBox = { energy: 0, bass: 0 };
    let size = 0;
    let dpr = 1;
    let raf = 0;
    let alive = true;

    const resize = () => {
      const rect = canvas.getBoundingClientRect();
      size = Math.max(180, Math.round(Math.min(rect.width, rect.height)));
      dpr = Math.min(2, window.devicePixelRatio || 1);
      canvas.width = Math.round(size * dpr);
      canvas.height = Math.round(size * dpr);
    };
    const observer = new ResizeObserver(resize);
    observer.observe(canvas);
    resize();

    const start = performance.now();

    const frame = (now) => {
      if (!alive) return;
      const t = ((now - start) / 1000) * (reduceMotion ? 0.25 : 1);
      const st = stateRef.current || 'idle';
      const palette = PALETTES[st] || PALETTES.idle;
      const main = palette.main;
      const accent = palette.accent;
      const half = size / 2;
      const R = size * 0.46;

      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, size, size);

      /* ── 1. Sample audio or synthesize the right energy curve ───────────── */
      const spectrum = st === 'speaking' && spectrumRef.current ? spectrumRef.current() : null;
      const targets = new Float32Array(BARS);
      let rawEnergy = 0;
      let rawBass = 0;
      const spectrumMode = !!spectrum && spectrum.data;

      if (spectrumMode) {
        const { data, sampleRate, bins } = spectrum;
        const binHz = sampleRate / (bins * 2);
        const maxBin = Math.max(8, Math.min(bins - 1, Math.round(4400 / binHz)));
        const minBin = Math.max(1, Math.round(70 / binHz));
        for (let i = 0; i < BARS; i += 1) {
          const frac = i / (BARS - 1);
          // Mix linear and power distribution so speech fundamentals and sibilants both show.
          const pos = minBin + Math.pow(frac, 1.55) * (maxBin - minBin);
          const idx = Math.min(bins - 1, Math.max(0, Math.round(pos)));
          const raw = data[idx] / 255;
          const v = Math.pow(raw, 1.25) * 1.35;
          targets[i] = clamp01(v);
          rawEnergy += raw;
          if (idx <= minBin + (maxBin - minBin) * 0.25) rawBass += raw;
        }
        rawEnergy /= BARS;
        rawBass = Math.min(1, (rawBass / Math.max(1, BARS * 0.25)) * 1.4);
      } else if (st === 'speaking') {
        // Browser speechSynthesis fallback: organic syllable-like pulse.
        const syllable = 0.55 + 0.45 * Math.sin(t * 8.6 + Math.sin(t * 2.3) * 2.1);
        const phrase = 0.72 + 0.28 * Math.sin(t * 1.4 + 0.6);
        rawEnergy = clamp01(0.2 + syllable * phrase * 0.46);
        rawBass = rawEnergy;
        for (let i = 0; i < BARS; i += 1) {
          const centre = 1 - Math.abs(i / (BARS - 1) - 0.5) * 1.4;
          const v =
            0.18 +
            (Math.sin(i * 0.62 + t * 9.2) * 0.5 + 0.5) * 0.42 * centre * syllable +
            (Math.sin(i * 1.47 - t * 5.4) * 0.5 + 0.5) * 0.2 * phrase;
          targets[i] = clamp01(v);
        }
      } else if (st === 'listening') {
        rawEnergy = clamp01(0.4 + 0.16 * Math.sin(t * 2.6) + 0.08 * Math.sin(t * 5.1));
        rawBass = rawEnergy;
        for (let i = 0; i < BARS; i += 1) {
          const waveA = Math.abs(Math.sin(i * 0.31 + t * 3.4));
          const waveB = 0.5 + 0.5 * Math.sin(i * 0.74 - t * 5.3);
          targets[i] = clamp01(0.16 + waveA * 0.38 + waveB * 0.2);
        }
      } else if (st === 'thinking') {
        rawEnergy = clamp01(0.25 + 0.07 * Math.sin(t * 3.2));
        rawBass = rawEnergy;
        for (let i = 0; i < BARS; i += 1) {
          const sweep = Math.pow(Math.max(0, Math.sin(i * 0.18 - t * 4.2)), 8);
          targets[i] = clamp01(0.08 + sweep * 0.62 + 0.06 * Math.sin(i * 0.9 + t * 2));
        }
      } else {
        rawEnergy = clamp01(0.085 + 0.035 * Math.sin(t * 1.5));
        rawBass = rawEnergy;
        for (let i = 0; i < BARS; i += 1) {
          targets[i] = clamp01(0.04 + 0.055 * (0.5 + 0.5 * Math.sin(i * 0.19 + t * 1.3)));
        }
      }

      const smoothing = st === 'speaking' ? (spectrumMode ? 0.34 : 0.18) : 0.1;
      for (let i = 0; i < BARS; i += 1) {
        smooth[i] += (targets[i] - smooth[i]) * smoothing;
      }
      energyBox.energy += (rawEnergy - energyBox.energy) * 0.2;
      energyBox.bass += (rawBass - energyBox.bass) * 0.22;
      const energy = energyBox.energy;
      const bass = energyBox.bass;

      ctx.save();
      ctx.translate(half, half);

      /* ── 2. Ambient halo ─────────────────────────────────────────────────── */
      const haloRadius = R * 1.14;
      const halo = ctx.createRadialGradient(0, 0, R * 0.2, 0, 0, haloRadius);
      halo.addColorStop(0, rgba(main, palette.glow + energy * 0.18));
      halo.addColorStop(0.45, rgba(main, palette.glow * 0.38 + energy * 0.05));
      halo.addColorStop(1, rgba(main, 0));
      ctx.fillStyle = halo;
      ctx.beginPath();
      ctx.arc(0, 0, haloRadius, 0, TAU);
      ctx.fill();

      /* ── 3. Outer calibrated tick ring ───────────────────────────────────── */
      ctx.save();
      const tickRot = st === 'thinking' ? -t * 0.32 : st === 'listening' ? t * 0.16 : t * 0.045;
      ctx.rotate(tickRot);
      ctx.lineCap = 'round';
      for (let i = 0; i < 72; i += 1) {
        const angle = (i / 72) * TAU;
        const major = i % 6 === 0;
        const r1 = R * (major ? 0.93 : 0.955);
        const r2 = R * 1.0;
        ctx.strokeStyle = rgba(main, major ? 0.4 : 0.16);
        ctx.lineWidth = major ? 1.3 : 0.8;
        ctx.beginPath();
        ctx.moveTo(Math.cos(angle) * r1, Math.sin(angle) * r1);
        ctx.lineTo(Math.cos(angle) * r2, Math.sin(angle) * r2);
        ctx.stroke();
      }
      ctx.restore();

      /* ── 3b. Radial diagnostic bars in blue and yellow ───────────────────── */
      ctx.save();
      ctx.rotate(-t * 0.05);
      ctx.lineCap = 'butt';
      for (let i = 0; i < 64; i += 1) {
        const angle = (i / 64) * TAU;
        const yellow = i % 8 === 3 || i % 13 === 7;
        const flick = 0.5 + 0.5 * Math.sin(i * 0.63 + t * 2.2);
        const len = R * (yellow ? 0.085 : 0.032 + 0.045 * flick);
        const r0 = R * 0.865;
        ctx.strokeStyle = yellow ? rgba(accent, 0.78) : rgba(main, 0.42 + flick * 0.3);
        ctx.lineWidth = yellow ? 1.9 : 1.4;
        ctx.beginPath();
        ctx.moveTo(Math.cos(angle) * r0, Math.sin(angle) * r0);
        ctx.lineTo(Math.cos(angle) * (r0 + len), Math.sin(angle) * (r0 + len));
        ctx.stroke();
      }
      ctx.restore();

      /* ── 4. Segmented rotating arcs ──────────────────────────────────────── */
      const arcSpeed = st === 'thinking' ? 0.85 : st === 'listening' ? 0.3 : st === 'speaking' ? 0.22 : 0.09;
      const arcs = [
        { radius: R * 0.985, width: 2, spans: [[0.05, 0.95], [2.45, 1.15], [5.1, 0.55]], rot: t * arcSpeed, alpha: 0.72 },
        { radius: R * 0.845, width: 1.2, spans: [[0.4, 0.7], [1.8, 1.4], [4.4, 0.5], [5.7, 0.85]], rot: -t * arcSpeed * 0.72, alpha: 0.32 },
      ];
      for (const arc of arcs) {
        ctx.save();
        ctx.rotate(arc.rot);
        ctx.lineCap = 'round';
        ctx.lineWidth = arc.width;
        for (const [start, span] of arc.spans) {
          ctx.strokeStyle = rgba(main, arc.alpha);
          ctx.beginPath();
          ctx.arc(0, 0, arc.radius, start, start + span);
          ctx.stroke();
        }
        ctx.restore();
      }
      // Amber companion arc.
      ctx.save();
      ctx.rotate(-t * (arcSpeed * 0.55 + 0.02) + (st === 'thinking' ? 0.8 : 0.3));
      ctx.strokeStyle = rgba(accent, st === 'idle' ? 0.28 : 0.7);
      ctx.lineWidth = 1.6;
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.arc(0, 0, R * 1.035, 0, st === 'thinking' ? 0.55 : 0.34);
      ctx.stroke();
      ctx.beginPath();
      ctx.arc(0, 0, R * 1.035, Math.PI, Math.PI + 0.16);
      ctx.stroke();
      ctx.restore();

      /* ── 5. Circular audio-reactive waveform ─────────────────────────────── */
      const baseRadius = R * 0.71;
      const maxAmp = R * 0.2 * (st === 'idle' ? 0.6 : 1);
      const barWidth = Math.max(1.3, size * 0.0042);
      ctx.lineCap = 'round';
      ctx.save();
      ctx.rotate(-Math.PI / 2 + Math.sin(t * 0.25) * 0.04);
      for (let i = 0; i < BARS; i += 1) {
        const angle = (i / BARS) * TAU;
        const value = smooth[i];
        const amp = Math.max(barWidth * 0.8, value * maxAmp);
        const inner = baseRadius - amp * 0.28;
        const outer = baseRadius + amp * 0.72;
        const cos = Math.cos(angle);
        const sin = Math.sin(angle);
        const peak = st === 'speaking' && value > 0.58 && (spectrumMode ? true : i % 3 === 0);
        ctx.strokeStyle = peak ? rgba(accent, 0.8) : rgba(main, 0.34 + value * 0.62);
        ctx.lineWidth = barWidth + value * (st === 'idle' ? 0.2 : 0.9);
        ctx.shadowColor = peak ? rgba(accent, 0.7) : rgba(main, 0.65);
        ctx.shadowBlur = st === 'idle' ? 2 : 7;
        ctx.beginPath();
        ctx.moveTo(cos * inner, sin * inner);
        ctx.lineTo(cos * outer, sin * outer);
        ctx.stroke();
      }
      ctx.restore();
      ctx.shadowBlur = 0;

      /* ── 6. Inner measurement rings ──────────────────────────────────────── */
      ctx.strokeStyle = rgba(main, 0.2);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.arc(0, 0, R * 0.64, 0, TAU);
      ctx.stroke();

      ctx.save();
      ctx.rotate(t * (st === 'thinking' ? 0.9 : 0.18));
      ctx.setLineDash([2, 11]);
      ctx.lineDashOffset = -t * 14;
      ctx.strokeStyle = rgba(main, 0.48);
      ctx.lineWidth = 1.4;
      ctx.beginPath();
      ctx.arc(0, 0, R * 0.575, 0, TAU);
      ctx.stroke();
      ctx.restore();

      // Breathing core radius.
      const coreRadius = R * (0.335 + (st === 'idle' ? 0.015 : 0.035) + bass * R * 0.0 + energy * 0.055);
      const pulseRing = R * (0.4 + 0.055 * ((t * (st === 'thinking' ? 0.9 : 0.55)) % 1));
      ctx.strokeStyle = rgba(main, 0.2 * (1 - ((t * (st === 'thinking' ? 0.9 : 0.55)) % 1)));
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.arc(0, 0, pulseRing, 0, TAU);
      ctx.stroke();

      /* ── 7. Arc-reactor core ─────────────────────────────────────────────── */
      ctx.save();
      ctx.shadowColor = rgba(main, 0.8);
      ctx.shadowBlur = 26 + energy * 24;
      const coreGlow = ctx.createRadialGradient(0, 0, coreRadius * 0.1, 0, 0, coreRadius);
      coreGlow.addColorStop(0, rgba(main, 0.34 + energy * 0.14));
      coreGlow.addColorStop(0.72, rgba(main, 0.12 + energy * 0.06));
      coreGlow.addColorStop(1, rgba(main, 0.02));
      ctx.fillStyle = coreGlow;
      ctx.beginPath();
      ctx.arc(0, 0, coreRadius, 0, TAU);
      ctx.fill();
      ctx.restore();

      const coreDisc = ctx.createRadialGradient(-coreRadius * 0.25, -coreRadius * 0.3, coreRadius * 0.05, 0, 0, coreRadius);
      coreDisc.addColorStop(0, '#123345');
      coreDisc.addColorStop(0.52, '#071a28');
      coreDisc.addColorStop(1, '#020a12');
      ctx.fillStyle = coreDisc;
      ctx.beginPath();
      ctx.arc(0, 0, coreRadius * 0.96, 0, TAU);
      ctx.fill();

      ctx.strokeStyle = rgba(main, 0.82);
      ctx.lineWidth = Math.max(1.4, size * 0.0045);
      ctx.beginPath();
      ctx.arc(0, 0, coreRadius * 0.96, 0, TAU);
      ctx.stroke();

      ctx.strokeStyle = rgba(accent, st === 'idle' ? 0.35 : 0.8);
      ctx.lineWidth = 2;
      ctx.lineCap = 'round';
      const accentStart = st === 'thinking' ? t * 1.4 : -Math.PI * 0.5 + Math.sin(t * 0.7) * 0.2;
      ctx.beginPath();
      ctx.arc(0, 0, coreRadius * 0.96, accentStart, accentStart + 0.5);
      ctx.stroke();

      ctx.strokeStyle = rgba(main, 0.26);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.arc(0, 0, coreRadius * 0.82, 0, TAU);
      ctx.stroke();

      // Gyroscope ellipse rings inside the core.
      ctx.save();
      ctx.strokeStyle = rgba(main, 0.46);
      ctx.lineWidth = 1.2;
      ctx.rotate(t * (st === 'thinking' ? 0.85 : 0.26));
      ctx.beginPath();
      ctx.ellipse(0, 0, coreRadius * 0.8, coreRadius * 0.3, 0, 0, Math.PI * 1.52);
      ctx.stroke();
      ctx.rotate(-t * (st === 'thinking' ? 1.6 : 0.62) + 1.1);
      ctx.strokeStyle = rgba(accent, 0.5);
      ctx.beginPath();
      ctx.ellipse(0, 0, coreRadius * 0.82, coreRadius * 0.36, 0, 0, Math.PI * 1.15);
      ctx.stroke();
      ctx.restore();

      // Center monogram.
      ctx.save();
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      const fontSize = Math.round(size * 0.068);
      ctx.font = `700 ${fontSize}px Orbitron, Rajdhani, sans-serif`;
      ctx.shadowColor = rgba(main, 0.9);
      ctx.shadowBlur = 16;
      ctx.fillStyle = st === 'thinking' ? 'rgba(255, 238, 212, 0.96)' : 'rgba(226, 250, 255, 0.95)';
      ctx.fillText('J', 0, fontSize * 0.04);
      ctx.restore();

      /* ── 8. Orbiting sparks ──────────────────────────────────────────────── */
      const sparkCount = st === 'thinking' ? 4 : 3;
      for (let i = 0; i < sparkCount; i += 1) {
        const dir = i % 2 === 0 ? 1 : -1;
        const angle = t * dir * (0.34 + i * 0.1) + i * 1.9;
        const radius = R * (0.905 + i * 0.012);
        const sx = Math.cos(angle) * radius;
        const sy = Math.sin(angle) * radius;
        ctx.fillStyle = rgba(accent, 0.85);
        ctx.shadowColor = rgba(accent, 0.9);
        ctx.shadowBlur = 10;
        ctx.beginPath();
        ctx.arc(sx, sy, Math.max(1.2, size * 0.0035), 0, TAU);
        ctx.fill();
      }
      ctx.shadowBlur = 0;

      ctx.restore();
      raf = requestAnimationFrame(frame);
    };

    raf = requestAnimationFrame(frame);

    return () => {
      alive = false;
      cancelAnimationFrame(raf);
      observer.disconnect();
    };
  }, []);

  return <canvas ref={canvasRef} className="orb-canvas" aria-hidden="true" />;
}
