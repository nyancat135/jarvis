/**
 * J.A.R.V.I.S. Stark Industries diagnostic dial.
 * Dark segmented outer ring, blue/white/amber radial bar bank, curved
 * SAVING SHIELD label, machined inner rings and an amber segmented core.
 * Usage: const orb = createOrb(canvas); orb.setState('idle' | 'listening' | 'thinking' | 'speaking');
 */

const TAU = Math.PI * 2;
const BARS = 84;
const TWO_PI = Math.PI * 2;

const PALETTES = {
  idle: { blue: [42, 150, 255], light: [176, 224, 255], amber: [255, 166, 58], glow: 0.34, speed: 1 },
  listening: { blue: [68, 174, 255], light: [206, 240, 255], amber: [255, 182, 84], glow: 0.52, speed: 1.45 },
  thinking: { blue: [76, 164, 255], light: [190, 230, 255], amber: [255, 176, 68], glow: 0.5, speed: 1.9 },
  speaking: { blue: [58, 168, 255], light: [208, 242, 255], amber: [255, 172, 72], glow: 0.7, speed: 1.3 },
};

const rgba = (rgb, alpha) => `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${alpha})`;
const clamp01 = (v) => (v < 0 ? 0 : v > 1 ? 1 : v);

export function createOrb(canvas) {
  const ctx = canvas.getContext('2d');
  const reduceMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;
  const smooth = new Float32Array(BARS);
  const levels = new Float32Array(BARS);
  const energyBox = { energy: 0 };
  let state = 'idle';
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
  const observer = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(resize) : null;
  observer?.observe(canvas);
  resize();

  const start = performance.now();

  const arcPath = (radius, a0, a1, ccw = false) => {
    ctx.beginPath();
    ctx.arc(0, 0, radius, a0, a1, ccw);
  };

  const drawArcText = (text, radius, centerAngle, fontSize, spacing) => {
    const chars = [...text];
    const widths = chars.map((ch) => (ch === ' ' ? spacing * 0.7 : spacing));
    const total = widths.reduce((a, b) => a + b, 0);
    let cursor = centerAngle - total / radius / 2;
    ctx.save();
    ctx.font = `800 ${fontSize}px Orbitron, Rajdhani, sans-serif`;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillStyle = 'rgba(238, 244, 250, 0.94)';
    ctx.shadowColor = 'rgba(120, 190, 255, 0.7)';
    ctx.shadowBlur = Math.max(3, fontSize * 0.35);
    for (let i = 0; i < chars.length; i += 1) {
      const w = widths[i];
      const angle = cursor + w / radius / 2;
      cursor += w / radius;
      if (chars[i] === ' ') continue;
      ctx.save();
      ctx.rotate(angle + Math.PI / 2);
      ctx.translate(0, -radius);
      ctx.fillText(chars[i], 0, 0);
      ctx.restore();
    }
    ctx.restore();
  };

  const frame = (now) => {
    if (!alive) return;
    const t = ((now - start) / 1000) * (reduceMotion ? 0.22 : 1);
    const st = state || 'idle';
    const palette = PALETTES[st] || PALETTES.idle;
    const blue = palette.blue;
    const light = palette.light;
    const amber = palette.amber;
    const half = size / 2;
    const R = size * 0.475;

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, size, size);

    /* 1. Energy targets for each radial bar. */
    let rawEnergy = 0;
    if (st === 'speaking') {
      const syllable = 0.55 + 0.45 * Math.sin(t * 8.4 + Math.sin(t * 2.3) * 2.1);
      const phrase = 0.7 + 0.3 * Math.sin(t * 1.35 + 0.6);
      rawEnergy = clamp01(0.24 + syllable * phrase * 0.52);
      for (let i = 0; i < BARS; i += 1) {
        const v =
          0.28 +
          (Math.sin(i * 0.57 + t * 8.8) * 0.5 + 0.5) * 0.46 * syllable +
          (Math.sin(i * 1.41 - t * 5.1) * 0.5 + 0.5) * 0.24 * phrase;
        levels[i] = clamp01(v);
      }
    } else if (st === 'listening') {
      rawEnergy = clamp01(0.44 + 0.15 * Math.sin(t * 2.7) + 0.08 * Math.sin(t * 5.2));
      for (let i = 0; i < BARS; i += 1) {
        const a = Math.abs(Math.sin(i * 0.29 + t * 3.3));
        const b = 0.5 + 0.5 * Math.sin(i * 0.71 - t * 5.1);
        levels[i] = clamp01(0.24 + a * 0.34 + b * 0.2);
      }
    } else if (st === 'thinking') {
      rawEnergy = clamp01(0.32 + 0.08 * Math.sin(t * 3.3));
      for (let i = 0; i < BARS; i += 1) {
        const sweep = Math.pow(Math.max(0, Math.sin((i / BARS) * TWO_PI * 2 - t * 4.4)), 6);
        levels[i] = clamp01(0.16 + sweep * 0.68 + 0.05 * Math.sin(i * 0.9 + t * 2));
      }
    } else {
      rawEnergy = clamp01(0.14 + 0.04 * Math.sin(t * 1.5));
      for (let i = 0; i < BARS; i += 1) {
        levels[i] = clamp01(0.18 + 0.18 * (0.5 + 0.5 * Math.sin(i * 0.21 + t * 1.05)) + 0.08 * (0.5 + 0.5 * Math.sin(i * 0.63 - t * 0.6)));
      }
    }
    const smoothing = 0.14;
    for (let i = 0; i < BARS; i += 1) smooth[i] += (levels[i] - smooth[i]) * smoothing;
    energyBox.energy += (rawEnergy - energyBox.energy) * 0.16;
    const energy = clamp01(energyBox.energy);

    ctx.save();
    ctx.translate(half, half);

    /* 2. Soft blue halo. */
    const halo = ctx.createRadialGradient(0, 0, R * 0.28, 0, 0, R * 1.02);
    halo.addColorStop(0, rgba(blue, 0.13 + energy * 0.1));
    halo.addColorStop(0.6, rgba(blue, 0.05 + energy * 0.04));
    halo.addColorStop(1, rgba(blue, 0));
    ctx.fillStyle = halo;
    ctx.beginPath();
    ctx.arc(0, 0, R * 1.02, 0, TAU);
    ctx.fill();

    /* 3. Outer calibration ticks and dark segmented drum. */
    ctx.save();
    ctx.rotate(t * (st === 'thinking' ? -0.14 : 0.012));
    ctx.strokeStyle = 'rgba(160, 178, 196, 0.32)';
    ctx.lineWidth = 1;
    arcPath(R * 0.976, 0, TAU);
    ctx.stroke();
    for (let i = 0; i < 144; i += 1) {
      const a = (i / 144) * TAU;
      const major = i % 12 === 0;
      const mid = i % 6 === 0;
      const r1 = R * (major ? 0.925 : mid ? 0.945 : 0.958);
      const r2 = R * 0.985;
      ctx.strokeStyle = major ? 'rgba(232, 238, 244, 0.82)' : mid ? 'rgba(160, 176, 192, 0.46)' : 'rgba(125, 142, 160, 0.24)';
      ctx.lineWidth = major ? 1.5 : 0.75;
      ctx.beginPath();
      ctx.moveTo(Math.cos(a) * r1, Math.sin(a) * r1);
      ctx.lineTo(Math.cos(a) * r2, Math.sin(a) * r2);
      ctx.stroke();
    }

    /* Dark segmented outer drum. */
    const segments = 16;
    const gap = 0.045;
    const drumOuter = R * 0.93;
    const drumInner = R * 0.855;
    const drumMid = (drumOuter + drumInner) / 2;
    const drumWidth = drumOuter - drumInner;
    ctx.lineCap = 'butt';
    for (let i = 0; i < segments; i += 1) {
      const a0 = (i / segments) * TAU + gap;
      const a1 = ((i + 1) / segments) * TAU - gap;
      ctx.strokeStyle = i % 3 === 0 ? '#1d2126' : '#171a1e';
      ctx.lineWidth = drumWidth;
      arcPath(drumMid, a0, a1);
      ctx.stroke();
      ctx.strokeStyle = 'rgba(104, 114, 126, 0.62)';
      ctx.lineWidth = 1;
      arcPath(drumOuter, a0, a1);
      ctx.stroke();
      ctx.strokeStyle = 'rgba(6, 8, 10, 0.92)';
      arcPath(drumInner, a0, a1);
      ctx.stroke();
      const midA = (a0 + a1) / 2;
      ctx.fillStyle = 'rgba(150, 162, 176, 0.55)';
      ctx.beginPath();
      ctx.arc(Math.cos(midA) * drumMid, Math.sin(midA) * drumMid, Math.max(1, R * 0.005), 0, TAU);
      ctx.fill();
    }
    ctx.restore();

    /* White notch blocks on the outer rim (matching the reference). */
    const notches = [
      { a: -Math.PI / 2, len: 0.08, color: 'rgba(244, 248, 252, 0.96)' },
      { a: -Math.PI * 0.32, len: 0.052, color: rgba(light, 0.9) },
      { a: Math.PI * 0.12, len: 0.048, color: 'rgba(236, 244, 250, 0.84)' },
      { a: Math.PI * 0.62, len: 0.044, color: rgba(amber, 0.9) },
      { a: Math.PI * 1.18, len: 0.05, color: 'rgba(232, 240, 248, 0.78)' },
    ];
    for (const n of notches) {
      const c = Math.cos(n.a);
      const s = Math.sin(n.a);
      ctx.strokeStyle = n.color;
      ctx.lineWidth = Math.max(2.2, R * 0.016);
      ctx.beginPath();
      ctx.moveTo(c * R * (0.995 - n.len), s * R * (0.995 - n.len));
      ctx.lineTo(c * R, s * R);
      ctx.stroke();
    }

    /* 4. Curved SAVING SHIELD label along the upper-left arc. */
    drawArcText('SAVING SHIELD', R * 0.8, -1.8, Math.max(8, R * 0.068), Math.max(6.8, R * 0.066));

    /* 5. Radial bar bank (blue / white / amber) on the right side. */
    const baseR = R * 0.555;
    const bandR = R * 0.805;
    ctx.strokeStyle = 'rgba(130, 148, 166, 0.3)';
    ctx.lineWidth = 1;
    arcPath(baseR - R * 0.022, 0, TAU);
    ctx.stroke();
    ctx.strokeStyle = 'rgba(64, 145, 235, 0.55)';
    ctx.lineWidth = Math.max(1.4, R * 0.01);
    ctx.lineCap = 'butt';
    arcPath(baseR - R * 0.022, -1.32, 2.12);
    ctx.stroke();
    ctx.strokeStyle = 'rgba(120, 138, 156, 0.26)';
    ctx.lineWidth = 1;
    arcPath(bandR + R * 0.02, 0, TAU);
    ctx.stroke();
    ctx.strokeStyle = 'rgba(50, 132, 240, 0.3)';
    ctx.lineWidth = Math.max(1, R * 0.006);
    arcPath(bandR + R * 0.02, -1.3, 2.2);
    ctx.stroke();

    const barWidth = Math.max(1.7, R * 0.029);
    const startAngle = -Math.PI * 0.5;
    const rotation = t * (st === 'thinking' ? 0.3 : st === 'idle' ? 0.045 : 0.1);
    for (let i = 0; i < BARS; i += 1) {
      const a = startAngle + (i / BARS) * TAU + rotation;
      const norm = ((a - startAngle) % TAU + TAU) % TAU;
      const active = norm > 0.12 && norm < 3.98+ 0.32; /* right + lower arc */
      const cosA = Math.cos(a);
      const sinA = Math.sin(a);
      if (!active) {
        const len = R * 0.034;
        ctx.strokeStyle = 'rgba(120, 140, 162, 0.34)';
        ctx.lineWidth = Math.max(1.3, R * 0.011);
        ctx.beginPath();
        ctx.moveTo(cosA * (baseR + R * 0.01), sinA * (baseR + R * 0.01));
        ctx.lineTo(cosA * (baseR + R * 0.01 + len), sinA * (baseR + R * 0.01 + len));
        ctx.stroke();
        continue;
      }
      const level = clamp01(0.42 * smooth[i] + 0.58 * (0.46 + 0.42 * energy));
      const len = R * 0.022 + level * (bandR - baseR) * 0.96;
      const idx = i % BARS;
      const isAmber = idx % 13 === 5 || (idx % 29 === 11);
      const isWhite = !isAmber && (idx % 9 === 4 || level > 0.9);
      const color = isAmber ? amber : isWhite ? [228, 244, 255] : blue;
      ctx.strokeStyle = rgba(color, isAmber ? 0.95 : isWhite ? 0.94 : 0.56 + level * 0.38);
      ctx.lineWidth = barWidth;
      if (isAmber || isWhite) {
        ctx.shadowColor = rgba(color, 0.72);
        ctx.shadowBlur = 5;
      }
      ctx.beginPath();
      ctx.moveTo(cosA * (baseR + R * 0.004), sinA * (baseR + R * 0.004));
      ctx.lineTo(cosA * (baseR + len), sinA * (baseR + len));
      ctx.stroke();
      ctx.shadowBlur = 0;
    }

    /* 5b. Small rim tags like the reference (STATUS / POWER / OUTPUT). */
    const rimTags = [
      { text: 'STATUS', x: -R * 0.6, y: -R * 0.03 },
      { text: 'POWER', x: -R * 0.4, y: R * 0.4 },
      { text: 'OUTPUT', x: R * 0.34, y: R * 0.44 },
    ];
    for (const tag of rimTags) {
      const fs = Math.max(6, R * 0.037);
      ctx.font = `600 ${fs}px Orbitron, Rajdhani, sans-serif`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      const w = ctx.measureText(tag.text).width;
      const padX = fs * 0.55;
      const padY = fs * 0.6;
      ctx.fillStyle = 'rgba(2, 8, 18, 0.72)';
      ctx.strokeStyle = 'rgba(110, 170, 235, 0.32)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.rect(tag.x - w / 2 - padX, tag.y - fs * 0.5 - padY, w + padX * 2, fs + padY * 2);
      ctx.fill();
      ctx.stroke();
      ctx.fillStyle = 'rgba(208, 228, 246, 0.86)';
      ctx.fillText(tag.text, tag.x, tag.y);
    }

    /* 6. Inner machined rings and spokes. */
    ctx.strokeStyle = 'rgba(205, 220, 234, 0.5)';
    ctx.lineWidth = 1.2;
    arcPath(R * 0.52, 0, TAU);
    ctx.stroke();
    ctx.strokeStyle = 'rgba(80, 152, 238, 0.5)';
    ctx.lineWidth = Math.max(1.2, R * 0.009);
    arcPath(R * 0.498, 0, TAU);
    ctx.stroke();

    ctx.save();
    ctx.rotate(-t * (0.1 + (st === 'thinking' ? 0.45 : 0.03)));
    ctx.setLineDash([R * 0.026, R * 0.03]);
    ctx.strokeStyle = 'rgba(210, 224, 238, 0.62)';
    ctx.lineWidth = Math.max(1.4, R * 0.014);
    arcPath(R * 0.462, 0, TAU);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.restore();

    ctx.save();
    ctx.rotate(t * (st === 'thinking' ? 0.55 : 0.05) + 0.3);
    ctx.strokeStyle = rgba(blue, 0.78);
    ctx.lineWidth = Math.max(1.6, R * 0.013);
    ctx.lineCap = 'butt';
    const midArcs = [[0, 0.48], [1.5, 0.72], [2.75, 0.38], [3.8, 0.58], [5.15, 0.34]];
    for (const [a0, span] of midArcs) {
      arcPath(R * 0.428, a0, a0 + span);
      ctx.stroke();
    }
    ctx.restore();

    ctx.strokeStyle = 'rgba(200, 216, 232, 0.42)';
    ctx.lineWidth = 1;
    arcPath(R * 0.392, 0, TAU);
    ctx.stroke();
    ctx.strokeStyle = 'rgba(150, 168, 186, 0.28)';
    ctx.setLineDash([R * 0.02, R * 0.03]);
    arcPath(R * 0.35, 0, TAU);
    ctx.stroke();
    ctx.setLineDash([]);

    for (let i = 0; i < 64; i += 1) {
      const a = (i / 64) * TAU + t * 0.015;
      const major = i % 4 === 0;
      ctx.strokeStyle = major ? 'rgba(204, 220, 236, 0.6)' : 'rgba(140, 158, 178, 0.34)';
      ctx.lineWidth = major ? 1.2 : 0.7;
      ctx.beginPath();
      ctx.moveTo(Math.cos(a) * R * 0.366, Math.sin(a) * R * 0.366);
      ctx.lineTo(Math.cos(a) * R * (major ? 0.388 : 0.378), Math.sin(a) * R * (major ? 0.388 : 0.378));
      ctx.stroke();
    }

    /* Inner white brackets left and right of the core. */
    for (const side of [-1, 1]) {
      ctx.save();
      ctx.translate(side * R * 0.275, R * 0.005);
      ctx.rotate(side * 0.12);
      ctx.strokeStyle = 'rgba(238, 244, 250, 0.92)';
      ctx.lineWidth = Math.max(2, R * 0.017);
      ctx.lineCap = 'butt';
      ctx.beginPath();
      ctx.moveTo(0, -R * 0.045);
      ctx.lineTo(0, R * 0.045);
      ctx.moveTo(0, -R * 0.045);
      ctx.lineTo(side * R * 0.032, -R * 0.028);
      ctx.moveTo(0, R * 0.045);
      ctx.lineTo(side * R * 0.032, R * 0.028);
      ctx.stroke();
      ctx.restore();
    }

    /* Arc segments inside the inner ring. */
    ctx.save();
    ctx.rotate(t * 0.08);
    ctx.strokeStyle = 'rgba(220, 234, 248, 0.62)';
    ctx.lineWidth = 1.2;
    const innerArcs = [[-2.6, -2.15], [-1.72, -1.35], [0.35, 0.78], [1.55, 2.02], [2.55, 2.95]];
    for (const [a0, a1] of innerArcs) {
      arcPath(R * 0.31, a0, a1);
      ctx.stroke();
    }
    ctx.restore();

    /* 7. Amber segmented core. */
    const core = R * 0.245;
    ctx.fillStyle = 'rgba(4, 8, 12, 0.72)';
    ctx.beginPath();
    ctx.arc(0, 0, core * 1.2, 0, TAU);
    ctx.fill();
    ctx.strokeStyle = 'rgba(130, 150, 170, 0.42)';
    ctx.lineWidth = 1;
    arcPath(core * 1.16, 0, TAU);
    ctx.stroke();

    ctx.save();
    ctx.rotate(-t * (0.06 + (st === 'thinking' ? 0.5 : st === 'speaking' ? 0.12 : 0.02)));
    const coils = 6;
    const a0 = -Math.PI * 0.72;
    const gapC = 0.075;
    for (let i = 0; i < coils; i += 1) {
      const start = a0 + (i / coils) * TAU + gapC;
      const end = a0 + ((i + 1) / coils) * TAU - gapC;
      ctx.strokeStyle = 'rgba(32, 26, 16, 0.96)';
      ctx.lineWidth = Math.max(5.2, core * 0.32);
      ctx.lineCap = 'butt';
      arcPath(core * 0.86, start, end);
      ctx.stroke();
      ctx.strokeStyle = rgba(amber, 0.88 + energy * 0.12);
      ctx.lineWidth = Math.max(2.8, core * 0.145);
      ctx.shadowColor = rgba(amber, 0.8);
      ctx.shadowBlur = 8 + energy * 10;
      arcPath(core * 0.88, start, end);
      ctx.stroke();
      ctx.strokeStyle = 'rgba(255, 224, 160, 0.85)';
      ctx.lineWidth = Math.max(1, core * 0.045);
      arcPath(core * 0.95, start + 0.035, end - 0.035);
      ctx.stroke();
      ctx.shadowBlur = 0;
    }
    ctx.restore();

    /* Dark glass hub. */
    ctx.fillStyle = '#070a0d';
    ctx.beginPath();
    ctx.arc(0, 0, core * 0.63, 0, TAU);
    ctx.fill();
    ctx.strokeStyle = 'rgba(190, 208, 226, 0.46)';
    ctx.lineWidth = 1.2;
    arcPath(core * 0.63, 0, TAU);
    ctx.stroke();
    ctx.strokeStyle = rgba(amber, 0.62);
    ctx.lineWidth = 1.4;
    arcPath(core * 0.48, -2.1, -0.4);
    ctx.stroke();
    ctx.strokeStyle = 'rgba(100, 170, 255, 0.45)';
    arcPath(core * 0.48, 0.3, 1.6);
    ctx.stroke();
    for (let i = 0; i < 6; i += 1) {
      const a = (i / 6) * TAU + Math.PI / 6;
      ctx.fillStyle = i % 2 === 0 ? rgba(amber, 0.9) : 'rgba(200, 220, 238, 0.72)';
      ctx.beginPath();
      ctx.arc(Math.cos(a) * core * 0.33, Math.sin(a) * core * 0.33, Math.max(1, core * 0.05), 0, TAU);
      ctx.fill();
    }
    const hubGlow = ctx.createRadialGradient(0, 0, 0, 0, 0, core * 0.28);
    hubGlow.addColorStop(0, 'rgba(255, 214, 140, 0.85)');
    hubGlow.addColorStop(0.5, rgba(amber, 0.38));
    hubGlow.addColorStop(1, 'rgba(10, 10, 12, 0)');
    ctx.fillStyle = hubGlow;
    ctx.beginPath();
    ctx.arc(0, 0, core * 0.28, 0, TAU);
    ctx.fill();
    ctx.fillStyle = 'rgba(255, 244, 214, 0.95)';
    ctx.beginPath();
    ctx.arc(0, 0, Math.max(1.2, core * 0.055), 0, TAU);
    ctx.fill();

    /* White pointer wedge aimed at the core. */
    ctx.save();
    ctx.translate(-R * 0.13, -R * 0.115);
    ctx.rotate(-2.28);
    ctx.fillStyle = 'rgba(244, 248, 252, 0.96)';
    ctx.shadowColor = 'rgba(160, 210, 255, 0.6)';
    ctx.shadowBlur = 4;
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(-R * 0.062, -R * 0.024);
    ctx.lineTo(-R * 0.062, R * 0.024);
    ctx.closePath();
    ctx.fill();
    ctx.shadowBlur = 0;
    ctx.strokeStyle = 'rgba(236, 244, 252, 0.9)';
    ctx.lineWidth = Math.max(2, R * 0.014);
    ctx.beginPath();
    ctx.moveTo(-R * 0.075, 0);
    ctx.lineTo(-R * 0.19, 0);
    ctx.stroke();
    ctx.restore();

    /* Small status nodes to the lower-left of the core. */
    const nodes = [
      { x: -R * 0.235, y: R * 0.075, r: R * 0.042, fill: '#3b2420', stroke: 'rgba(255, 170, 100, 0.78)' },
      { x: -R * 0.17, y: R * 0.155, r: R * 0.036, fill: '#4b2a10', stroke: rgba(amber, 0.9) },
      { x: -R * 0.292, y: R * 0.145, r: R * 0.026, fill: '#3f1b1b', stroke: 'rgba(255, 130, 110, 0.72)' },
    ];
    for (const n of nodes) {
      ctx.fillStyle = n.fill;
      ctx.strokeStyle = n.stroke;
      ctx.lineWidth = Math.max(1.2, R * 0.01);
      ctx.beginPath();
      ctx.arc(n.x, n.y, n.r, 0, TAU);
      ctx.fill();
      ctx.stroke();
    }
    ctx.fillStyle = 'rgba(255, 168, 70, 0.92)';
    ctx.fillRect(-R * 0.255, R * 0.265, R * 0.036, R * 0.036);
    ctx.strokeStyle = 'rgba(255, 220, 170, 0.7)';
    ctx.lineWidth = 1;
    ctx.strokeRect(-R * 0.255, R * 0.265, R * 0.036, R * 0.036);

    ctx.restore();
    raf = requestAnimationFrame(frame);
  };

  raf = requestAnimationFrame(frame);

  return {
    setState(next) {
      state = next || 'idle';
    },
    destroy() {
      alive = false;
      cancelAnimationFrame(raf);
      observer?.disconnect();
    },
  };
}
