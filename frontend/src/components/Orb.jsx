import { useEffect, useRef } from 'react';

const TAU = Math.PI * 2;
const BARS = 88;

const PALETTES = {
  idle: { blue: [58, 152, 255], light: [150, 216, 255], amber: [255, 164, 64], glow: 0.34 },
  listening: { blue: [80, 176, 255], light: [184, 234, 255], amber: [255, 178, 82], glow: 0.5 },
  thinking: { blue: [86, 164, 255], light: [176, 224, 255], amber: [255, 172, 66], glow: 0.5 },
  speaking: { blue: [72, 172, 255], light: [190, 238, 255], amber: [255, 172, 74], glow: 0.68 },
};

const rgba = (rgb, alpha) => `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${alpha})`;
const clamp01 = (v) => (v <= 0 ? 0 : v >= 1 ? 1 : v);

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
    const energyBox = { energy: 0 };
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

    const arcPath = (radius, a0, a1, ccw = false) => {
      ctx.beginPath();
      ctx.arc(0, 0, radius, a0, a1, ccw);
    };

    const frame = (now) => {
      if (!alive) return;
      const t = ((now - start) / 1000) * (reduceMotion ? 0.22 : 1);
      const st = stateRef.current || 'idle';
      const palette = PALETTES[st] || PALETTES.idle;
      const blue = palette.blue;
      const light = palette.light;
      const amber = palette.amber;
      const half = size / 2;
      const R = size * 0.47;

      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, size, size);

      /* 1. Energy curve. Live spectrum when available, otherwise a speech pulse. */
      const spectrum = st === 'speaking' && spectrumRef.current ? spectrumRef.current() : null;
      const targets = new Float32Array(BARS);
      let rawEnergy = 0;
      const spectrumMode = !!spectrum && spectrum.data;

      if (spectrumMode) {
        const { data, sampleRate, bins } = spectrum;
        const binHz = sampleRate / (bins * 2);
        const maxBin = Math.max(8, Math.min(bins - 1, Math.round(4400 / binHz)));
        const minBin = Math.max(1, Math.round(70 / binHz));
        for (let i = 0; i < BARS; i += 1) {
          const frac = i / (BARS - 1);
          const pos = minBin + Math.pow(frac, 1.55) * (maxBin - minBin);
          const idx = Math.min(bins - 1, Math.max(0, Math.round(pos)));
          const raw = data[idx] / 255;
          const v = Math.pow(raw, 1.25) * 1.35;
          targets[i] = clamp01(v);
          rawEnergy += raw;
        }
        rawEnergy /= BARS;
      } else if (st === 'speaking') {
        const syllable = 0.55 + 0.45 * Math.sin(t * 8.4 + Math.sin(t * 2.3) * 2.1);
        const phrase = 0.7 + 0.3 * Math.sin(t * 1.35 + 0.6);
        rawEnergy = clamp01(0.24 + syllable * phrase * 0.52);
        for (let i = 0; i < BARS; i += 1) {
          const v =
            0.16 +
            (Math.sin(i * 0.57 + t * 8.8) * 0.5 + 0.5) * 0.5 * syllable +
            (Math.sin(i * 1.41 - t * 5.1) * 0.5 + 0.5) * 0.26 * phrase;
          targets[i] = clamp01(v);
        }
      } else if (st === 'listening') {
        rawEnergy = clamp01(0.44 + 0.15 * Math.sin(t * 2.7) + 0.08 * Math.sin(t * 5.2));
        for (let i = 0; i < BARS; i += 1) {
          const a = Math.abs(Math.sin(i * 0.29 + t * 3.3));
          const b = 0.5 + 0.5 * Math.sin(i * 0.71 - t * 5.1);
          targets[i] = clamp01(0.2 + a * 0.36 + b * 0.22);
        }
      } else if (st === 'thinking') {
        rawEnergy = clamp01(0.32 + 0.08 * Math.sin(t * 3.3));
        for (let i = 0; i < BARS; i += 1) {
          const sweep = Math.pow(Math.max(0, Math.sin((i / BARS) * TAU * 2 - t * 4.4)), 6);
          targets[i] = clamp01(0.1 + sweep * 0.72 + 0.05 * Math.sin(i * 0.9 + t * 2));
        }
      } else {
        rawEnergy = clamp01(0.12 + 0.04 * Math.sin(t * 1.5));
        for (let i = 0; i < BARS; i += 1) {
          targets[i] = clamp01(0.12 + 0.1 * (0.5 + 0.5 * Math.sin(i * 0.18 + t * 1.2)));
        }
      }
      const smoothing = st === 'speaking' ? (spectrumMode ? 0.34 : 0.2) : 0.1;
      for (let i = 0; i < BARS; i += 1) smooth[i] += (targets[i] - smooth[i]) * smoothing;
      energyBox.energy += (rawEnergy - energyBox.energy) * 0.18;
      const energy = clamp01(energyBox.energy);

      ctx.save();
      ctx.translate(half, half);

      /* 2. Soft blue halo behind the plate. */
      const halo = ctx.createRadialGradient(0, 0, R * 0.3, 0, 0, R * 1.03);
      halo.addColorStop(0, rgba(blue, 0.1 + energy * 0.12));
      halo.addColorStop(0.62, rgba(blue, 0.05 + energy * 0.05));
      halo.addColorStop(1, rgba(blue, 0));
      ctx.fillStyle = halo;
      ctx.beginPath();
      ctx.arc(0, 0, R * 1.03, 0, TAU);
      ctx.fill();

      /* 3. Outer calibrated tick ring. */
      ctx.save();
      const tickRot = st === 'thinking' ? -t * 0.36 : st === 'listening' ? t * 0.12 : t * 0.025;
      ctx.rotate(tickRot);
      for (let i = 0; i < 120; i += 1) {
        const a = (i / 120) * TAU;
        const major = i % 10 === 0;
        const mid = i % 5 === 0;
        const r1 = R * (major ? 0.94 : mid ? 0.957 : 0.968);
        const r2 = R * 0.995;
        ctx.strokeStyle = major ? 'rgba(205,218,230,0.72)' : mid ? 'rgba(150,170,190,0.42)' : 'rgba(120,140,160,0.24)';
        ctx.lineWidth = major ? 1.5 : 0.8;
        ctx.beginPath();
        ctx.moveTo(Math.cos(a) * r1, Math.sin(a) * r1);
        ctx.lineTo(Math.cos(a) * r2, Math.sin(a) * r2);
        ctx.stroke();
      }
      ctx.strokeStyle = 'rgba(170,188,206,0.34)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.arc(0, 0, R * 0.997, 0, TAU);
      ctx.stroke();
      ctx.restore();

      /* 4. Heavy dark mechanical arc plates with gaps. */
      ctx.save();
      ctx.rotate(Math.sin(t * 0.12) * 0.018 + (st === 'thinking' ? -t * 0.1 : 0));
      const plates = [
        [-2.92, -2.38], [-2.28, -1.72], [-1.62, -0.96], [-0.86, -0.42],
        [-0.32, 0.18], [0.28, 0.74], [0.84, 1.32], [1.42, 1.86],
        [1.96, 2.38], [2.48, 2.82],
      ];
      ctx.lineCap = 'butt';
      for (const [a0, a1] of plates) {
        ctx.strokeStyle = 'rgba(24,28,33,0.94)';
        ctx.lineWidth = R * 0.082;
        arcPath(R * 0.885, a0, a1);
        ctx.stroke();
        ctx.strokeStyle = 'rgba(86,98,110,0.62)';
        ctx.lineWidth = 1.2;
        arcPath(R * 0.926, a0, a1);
        ctx.stroke();
        ctx.strokeStyle = 'rgba(8,10,12,0.9)';
        ctx.lineWidth = 1;
        arcPath(R * 0.844, a0, a1);
        ctx.stroke();
        const midA = (a0 + a1) / 2;
        ctx.fillStyle = 'rgba(130,146,162,0.6)';
        ctx.beginPath();
        ctx.arc(Math.cos(midA) * R * 0.885, Math.sin(midA) * R * 0.885, Math.max(1, R * 0.005), 0, TAU);
        ctx.fill();
      }
      ctx.restore();

      /* 5. Thin rotating measurement arcs. */
      const arcSpeed = st === 'thinking' ? 0.9 : st === 'listening' ? 0.34 : st === 'speaking' ? 0.26 : 0.08;
      ctx.save();
      ctx.rotate(t * arcSpeed);
      ctx.lineCap = 'butt';
      const outerArcs = [[0.05, 0.72], [1.02, 0.42], [2.22, 0.86], [3.78, 0.5], [4.86, 0.64]];
      for (const [a0, span] of outerArcs) {
        ctx.strokeStyle = rgba(light, 0.72);
        ctx.lineWidth = Math.max(1.4, R * 0.012);
        arcPath(R * 0.808, a0, a0 + span);
        ctx.stroke();
        ctx.strokeStyle = rgba(blue, 0.85);
        ctx.lineWidth = Math.max(1, R * 0.006);
        arcPath(R * 0.79, a0, a0 + span);
        ctx.stroke();
      }
      ctx.restore();

      ctx.save();
      ctx.rotate(-t * (arcSpeed * 0.62 + 0.02) + 0.4);
      ctx.strokeStyle = rgba(amber, st === 'idle' ? 0.62 : 0.95);
      ctx.lineWidth = Math.max(1.6, R * 0.013);
      ctx.lineCap = 'butt';
      arcPath(R * 0.955, 0, 0.36);
      ctx.stroke();
      arcPath(R * 0.955, Math.PI, Math.PI + 0.2);
      ctx.stroke();
      ctx.strokeStyle = rgba(light, 0.9);
      arcPath(R * 0.955, Math.PI * 0.5, Math.PI * 0.5 + 0.14);
      ctx.stroke();
      ctx.restore();

      /* 6. Radial blue / white / yellow bar meter band. */
      const baseR = R * 0.6;
      const bandR = R * 0.79;
      ctx.strokeStyle = 'rgba(150,172,194,0.28)';
      ctx.lineWidth = 1;
      arcPath(baseR - R * 0.016, 0, TAU);
      ctx.stroke();
      ctx.strokeStyle = 'rgba(84,160,255,0.5)';
      ctx.lineWidth = Math.max(1.2, R * 0.008);
      arcPath(baseR - R * 0.016, -1.15, 1.9);
      ctx.stroke();
      ctx.strokeStyle = 'rgba(130,150,170,0.24)';
      ctx.lineWidth = 1;
      arcPath(bandR + R * 0.016, 0, TAU);
      ctx.stroke();
      ctx.strokeStyle = 'rgba(50,130,240,0.28)';
      ctx.lineWidth = Math.max(1, R * 0.006);
      arcPath(bandR + R * 0.016, -1.3, 2.1);
      ctx.stroke();

      const barWidth = Math.max(1.7, R * 0.024);
      ctx.lineCap = 'butt';
      for (let i = 0; i < BARS; i += 1) {
        const a = -Math.PI * 0.5 + (i / BARS) * TAU;
        const cosA = Math.cos(a);
        const sinA = Math.sin(a);
        const upperLeft = sinA < -0.4 && cosA < -0.15 && cosA > -0.82;
        const active = cosA > -0.3 || upperLeft;
        if (!active) {
          ctx.strokeStyle = 'rgba(120,140,162,0.3)';
          ctx.lineWidth = Math.max(1, R * 0.007);
          ctx.beginPath();
          ctx.moveTo(cosA * (baseR + R * 0.012), sinA * (baseR + R * 0.012));
          ctx.lineTo(cosA * (baseR + R * 0.034), sinA * (baseR + R * 0.034));
          ctx.stroke();
          continue;
        }
        const waveA = 0.5 + 0.5 * Math.sin(i * 0.43 + t * (st === 'idle' ? 0.7 : 2) + st.length);
        const waveB = 0.5 + 0.5 * Math.sin(i * 1.37 - t * 1.1);
        const live = 0.55 + 0.45 * Math.sin(i * 2.1 + t * 6.2);
        const baseLevel = st === 'idle' ? 0.22 + waveA * 0.24 + waveB * 0.16 : 0.3 + waveA * 0.34 + waveB * 0.2 + live * energy * 0.2;
        const level = clamp01(0.45 * baseLevel + 0.55 * smooth[i]);
        const maxLen = (bandR - baseR) * (0.6 + 0.4 * energy);
        const len = R * 0.018 + level * maxLen;
        const isAmber = i % 9 === 4 || (st === 'thinking' && i % 5 === 1);
        const isWhite = !isAmber && (i % 13 === 9 || level > 0.78);
        const color = isAmber ? amber : isWhite ? [226, 242, 255] : blue;
        const alpha = isAmber ? 0.95 : isWhite ? 0.92 : 0.5 + level * 0.45;
        ctx.strokeStyle = rgba(color, alpha);
        ctx.lineWidth = barWidth;
        if (isAmber || isWhite) {
          ctx.shadowColor = rgba(color, 0.7);
          ctx.shadowBlur = 6;
        }
        ctx.beginPath();
        ctx.moveTo(cosA * (baseR + R * 0.004), sinA * (baseR + R * 0.004));
        ctx.lineTo(cosA * (baseR + len), sinA * (baseR + len));
        ctx.stroke();
        ctx.shadowBlur = 0;
      }

      /* 7. Inner mechanical rings. */
      ctx.strokeStyle = 'rgba(186,204,222,0.5)';
      ctx.lineWidth = 1.2;
      arcPath(R * 0.555, 0, TAU);
      ctx.stroke();
      ctx.strokeStyle = 'rgba(72,150,245,0.52)';
      ctx.lineWidth = Math.max(1.2, R * 0.011);
      arcPath(R * 0.53, 0, TAU);
      ctx.stroke();

      ctx.save();
      ctx.rotate(-t * (0.12 + arcSpeed * 0.3));
      ctx.setLineDash([R * 0.024, R * 0.03]);
      ctx.strokeStyle = 'rgba(190,210,230,0.62)';
      ctx.lineWidth = Math.max(1.4, R * 0.014);
      arcPath(R * 0.49, 0, TAU);
      ctx.stroke();
      ctx.restore();

      ctx.save();
      ctx.rotate(t * (st === 'thinking' ? 0.8 : 0.2));
      ctx.strokeStyle = rgba(blue, 0.78);
      ctx.lineWidth = Math.max(1.6, R * 0.014);
      ctx.lineCap = 'butt';
      const midArcs = [[0, 0.5], [1.45, 0.85], [2.8, 0.4], [3.85, 0.9], [5.2, 0.34]];
      for (const [a0, span] of midArcs) {
        arcPath(R * 0.455, a0, a0 + span);
        ctx.stroke();
      }
      ctx.restore();

      ctx.strokeStyle = 'rgba(200,216,232,0.42)';
      ctx.lineWidth = 1;
      arcPath(R * 0.415, 0, TAU);
      ctx.stroke();

      for (let i = 0; i < 48; i += 1) {
        const a = (i / 48) * TAU + t * 0.02;
        const major = i % 4 === 0;
        ctx.strokeStyle = major ? 'rgba(196,214,232,0.62)' : 'rgba(140,160,182,0.34)';
        ctx.lineWidth = major ? 1.2 : 0.7;
        ctx.beginPath();
        ctx.moveTo(Math.cos(a) * R * 0.385, Math.sin(a) * R * 0.385);
        ctx.lineTo(Math.cos(a) * R * (major ? 0.406 : 0.398), Math.sin(a) * R * (major ? 0.406 : 0.398));
        ctx.stroke();
      }

      for (let i = 0; i < 4; i += 1) {
        const dir = i % 2 === 0 ? 1 : -1;
        const a = t * dir * (0.22 + i * 0.06) + i * 1.7;
        const rr = R * (0.362 + (i % 2) * 0.02);
        ctx.fillStyle = i === 1 ? rgba(amber, 0.95) : rgba(light, 0.92);
        ctx.shadowColor = i === 1 ? rgba(amber, 0.9) : rgba(light, 0.9);
        ctx.shadowBlur = 8;
        ctx.beginPath();
        ctx.arc(Math.cos(a) * rr, Math.sin(a) * rr, Math.max(1.6, R * 0.009), 0, TAU);
        ctx.fill();
        ctx.shadowBlur = 0;
      }

      /* 8. Reactor core: dark hub, amber coil ring and cyan-white iris. */
      const core = R * (0.285 + energy * 0.012);
      const coreGlow = ctx.createRadialGradient(0, 0, core * 0.2, 0, 0, core * 1.6);
      coreGlow.addColorStop(0, rgba(blue, 0.22 + energy * 0.2));
      coreGlow.addColorStop(0.55, rgba(amber, 0.14 + energy * 0.12));
      coreGlow.addColorStop(1, rgba(blue, 0));
      ctx.fillStyle = coreGlow;
      ctx.beginPath();
      ctx.arc(0, 0, core * 1.6, 0, TAU);
      ctx.fill();

      const hub = ctx.createRadialGradient(-core * 0.25, -core * 0.3, core * 0.05, 0, 0, core);
      hub.addColorStop(0, '#2c3238');
      hub.addColorStop(0.55, '#15181c');
      hub.addColorStop(1, '#060708');
      ctx.fillStyle = hub;
      ctx.beginPath();
      ctx.arc(0, 0, core, 0, TAU);
      ctx.fill();
      ctx.strokeStyle = 'rgba(196,212,228,0.6)';
      ctx.lineWidth = Math.max(1.2, R * 0.01);
      ctx.beginPath();
      ctx.arc(0, 0, core, 0, TAU);
      ctx.stroke();

      ctx.save();
      ctx.rotate(t * (st === 'thinking' ? 1.1 : 0.16) - Math.PI / 2);
      const coils = 12;
      for (let i = 0; i < coils; i += 1) {
        const a0 = (i / coils) * TAU;
        const gap = 0.085;
        ctx.strokeStyle = rgba(amber, 0.86 + energy * 0.14);
        ctx.lineWidth = Math.max(3.4, core * 0.21);
        ctx.lineCap = 'butt';
        ctx.shadowColor = rgba(amber, 0.75);
        ctx.shadowBlur = 8 + energy * 14;
        arcPath(core * 0.82, a0 + gap, a0 + TAU / coils - gap);
        ctx.stroke();
      }
      ctx.restore();
      ctx.shadowBlur = 0;

      ctx.fillStyle = '#090b0e';
      ctx.beginPath();
      ctx.arc(0, 0, core * 0.64, 0, TAU);
      ctx.fill();
      ctx.strokeStyle = 'rgba(190,208,226,0.46)';
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.arc(0, 0, core * 0.64, 0, TAU);
      ctx.stroke();

      for (let i = 0; i < 8; i += 1) {
        const a = (i / 8) * TAU + Math.PI / 8;
        ctx.fillStyle = 'rgba(210,222,234,0.78)';
        ctx.beginPath();
        ctx.arc(Math.cos(a) * core * 0.54, Math.sin(a) * core * 0.54, Math.max(1, core * 0.035), 0, TAU);
        ctx.fill();
      }

      const irisR = core * (0.43 + energy * 0.06);
      const iris = ctx.createRadialGradient(0, 0, 0, 0, 0, irisR);
      iris.addColorStop(0, 'rgba(255,255,255,1)');
      iris.addColorStop(0.26, rgba(light, 0.98));
      iris.addColorStop(0.58, rgba(blue, 0.9));
      iris.addColorStop(0.86, 'rgba(20,68,150,0.92)');
      iris.addColorStop(1, 'rgba(6,14,28,0.95)');
      ctx.shadowColor = rgba(light, 0.95);
      ctx.shadowBlur = 22 + energy * 26;
      ctx.fillStyle = iris;
      ctx.beginPath();
      ctx.arc(0, 0, irisR, 0, TAU);
      ctx.fill();
      ctx.shadowBlur = 0;

      ctx.strokeStyle = 'rgba(8,24,48,0.55)';
      ctx.lineWidth = Math.max(1, core * 0.035);
      for (let i = 0; i < 6; i += 1) {
        const a = (i / 6) * TAU + t * 0.2;
        ctx.beginPath();
        ctx.moveTo(Math.cos(a) * irisR * 0.42, Math.sin(a) * irisR * 0.42);
        ctx.lineTo(Math.cos(a) * irisR * 0.9, Math.sin(a) * irisR * 0.9);
        ctx.stroke();
      }
      ctx.strokeStyle = 'rgba(230,248,255,0.9)';
      ctx.lineWidth = Math.max(1.4, core * 0.045);
      ctx.beginPath();
      ctx.arc(0, 0, irisR * 0.98, 0, TAU);
      ctx.stroke();

      /* 9. Crisp notch markers on the outer plate. */
      const notches = [
        { a: -Math.PI / 2, len: 0.075, w: 0.014, color: 'rgba(240,246,252,0.95)' },
        { a: Math.PI * 0.04, len: 0.055, w: 0.011, color: rgba(light, 0.9) },
        { a: Math.PI * 0.56, len: 0.045, w: 0.01, color: rgba(amber, 0.92) },
        { a: Math.PI * 1.16, len: 0.05, w: 0.011, color: 'rgba(236,244,250,0.86)' },
      ];
      for (const n of notches) {
        const cosN = Math.cos(n.a);
        const sinN = Math.sin(n.a);
        const rOut = R * 0.985;
        const rIn = rOut - R * n.len;
        ctx.strokeStyle = n.color;
        ctx.lineWidth = Math.max(2, R * n.w);
        ctx.lineCap = 'butt';
        ctx.beginPath();
        ctx.moveTo(cosN * rIn, sinN * rIn);
        ctx.lineTo(cosN * rOut, sinN * rOut);
        ctx.stroke();
      }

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
