import { useEffect, useMemo, useRef, useState } from 'react';
import {
  Music,
  Pause,
  Play,
  Radio,
  SkipBack,
  SkipForward,
  Square,
} from 'lucide-react';

/* ── Shared helpers ─────────────────────────────────────────────────────── */

function formatMs(ms) {
  const total = Math.max(0, Math.floor((Number(ms) || 0) / 1000));
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${m}:${String(s).padStart(2, '0')}`;
}

/** Deterministic pseudo-telemetry values so the HUD looks alive. */
function wave(seed, t, base = 50, amp = 30, speed = 1) {
  const a = Math.sin(t * speed * 0.011 + seed * 1.7);
  const b = Math.sin(t * speed * 0.029 + seed * 0.9);
  const c = Math.sin(t * speed * 0.071 + seed * 2.3);
  return Math.max(4, Math.min(99, base + amp * (a * 0.5 + b * 0.3 + c * 0.2)));
}

function sparkPoints(seed, t, count = 26, base = 50, amp = 30) {
  const pts = [];
  for (let i = 0; i < count; i += 1) {
    const x = (i / (count - 1)) * 100;
    const y = 25 - (wave(seed + i * 0.31, t, base, amp, 2.2) / 100) * 22;
    pts.push(`${x.toFixed(1)},${y.toFixed(1)}`);
  }
  return pts.join(' ');
}

function areaPoints(pts) {
  return `0,26 ${pts} 100,26`;
}

/* ── Left: angular SUIT DIAGNOSTICS panel ───────────────────────────────── */

export function DiagnosticsPanel({ stateLabel = 'System online', stateClass = 'is-idle', voiceNote = null, onVoiceNote }) {
  const [tick, setTick] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => setTick((v) => v + 1), 900);
    return () => clearInterval(timer);
  }, []);

  const t = Date.now();
  const running = /listening|processing|speaking/i.test(stateLabel);
  const gaugePct = Math.round(wave(5, t, running ? 86 : 74, 7, 0.5));
  const power = Math.round(wave(2, t, 88, 6, 0.6));
  const core = Math.round(wave(3, t, 62, 8, 0.5));
  const heart = Math.round(wave(1, t, 127, 8, 1.4));
  const integrity = 95 + (tick % 3);
  const arcLen = 326.7;
  const dash = `${((gaugePct / 100) * arcLen).toFixed(1)} ${arcLen}`;

  const gaugeTicks = [];
  for (let i = 0; i < 40; i += 1) {
    const angle = (i / 40) * Math.PI * 2;
    const major = i % 5 === 0;
    const r1 = major ? 61 : 64;
    gaugeTicks.push(
      <line
        key={i}
        x1={(68 + Math.cos(angle) * r1).toFixed(2)}
        y1={(68 + Math.sin(angle) * r1).toFixed(2)}
        x2={(68 + Math.cos(angle) * 68).toFixed(2)}
        y2={(68 + Math.sin(angle) * 68).toFixed(2)}
        className={major ? 'rg-tick is-major' : 'rg-tick'}
      />
    );
  }

  return (
    <section className="diag-panel ref-suit" aria-label="Suit diagnostics">
      <div className="suit-scale">
        <svg className="suit-frame" viewBox="0 0 400 594" preserveAspectRatio="none" aria-hidden="true">
          <defs>
            <linearGradient id="suitEdge" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0" stopColor="#eef4fa" stopOpacity="0.9" />
              <stop offset="0.4" stopColor="#8bb8e4" stopOpacity="0.62" />
              <stop offset="0.75" stopColor="#e4edf5" stopOpacity="0.78" />
              <stop offset="1" stopColor="#6f9dca" stopOpacity="0.5" />
            </linearGradient>
            <linearGradient id="suitGlass" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0" stopColor="#172433" stopOpacity="0.82" />
              <stop offset="0.42" stopColor="#07101b" stopOpacity="0.86" />
              <stop offset="1" stopColor="#02060b" stopOpacity="0.93" />
            </linearGradient>
            <linearGradient id="bodyFill" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0" stopColor="#a8e4ff" stopOpacity="0.4" />
              <stop offset="0.5" stopColor="#2f86e2" stopOpacity="0.2" />
              <stop offset="1" stopColor="#113f7c" stopOpacity="0.06" />
            </linearGradient>
            <radialGradient id="bodyGlow" cx="50%" cy="42%" r="58%">
              <stop offset="0" stopColor="#3d9dff" stopOpacity="0.4" />
              <stop offset="1" stopColor="#3d9dff" stopOpacity="0" />
            </radialGradient>
            <linearGradient id="armorFill" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor="#b4eaff" stopOpacity="0.4" />
              <stop offset="1" stopColor="#1f6fd0" stopOpacity="0.1" />
            </linearGradient>
          </defs>
          <polygon points="244,2 394,62 394,560 364,592 112,592 4,506 4,322" fill="url(#suitGlass)" stroke="url(#suitEdge)" strokeWidth="1.8" />
          <polyline points="15,334 15,500 118,581 360,581 383,556 383,72" fill="none" stroke="#7cc4ff" strokeOpacity="0.32" strokeWidth="1" />
          <path d="M244 2 L383 58" fill="none" stroke="#ffffff" strokeOpacity="0.22" strokeWidth="1" />
          <path d="M244 2 L4 322" fill="none" stroke="#e4eff9" strokeOpacity="0.7" strokeWidth="1.5" />
          <path d="M219 35 L9 306" fill="none" stroke="#8ec4f4" strokeOpacity="0.25" strokeWidth="1" />
          <circle cx="4" cy="322" r="3.2" fill="#d6ecff" />
          <circle cx="244" cy="2" r="3.2" fill="#d6ecff" />
          <circle cx="394" cy="62" r="2.6" fill="#bfe2ff" />
          <circle cx="364" cy="592" r="2.6" fill="#bfe2ff" />
          <circle cx="112" cy="592" r="2.6" fill="#bfe2ff" />
          <path d="M394 548 L376 586" fill="none" stroke="#8ec8ff" strokeOpacity="0.5" strokeWidth="1.2" />
          <path d="M4 492 L24 514" fill="none" stroke="#63b2ff" strokeOpacity="0.6" strokeWidth="1.2" />
        </svg>

        <div className="diag-rail" aria-hidden="true"><span>SUIT DIAGNOSTICS</span></div>

        <div className="suit-inner">
          <div className="suit-eyebrow"><span>MARK VII // BIO TELEMETRY</span><span>LIVE</span></div>

          <div className="run-gauge" aria-hidden="true">
            <svg viewBox="0 0 136 136">
              <circle cx="68" cy="68" r="52" className="rg-track" />
              <circle cx="68" cy="68" r="52" className="rg-arc" strokeDasharray={dash} />
              <g>{gaugeTicks}</g>
            </svg>
            <div className="rg-copy">
              <span>{gaugePct}%</span>
              <strong>{running ? 'RUNNING' : 'STANDBY'}</strong>
            </div>
          </div>

          <div className="suit-gauges" aria-hidden="true">
            <div className="sg-col">
              <span className="sg-label">HEARTRATE</span>
              <div className="sg-track"><i style={{ height: '72%' }} /></div>
              <span className="sg-unit">86</span>
            </div>
            <div className="sg-col is-blue">
              <span className="sg-label">BLOOD O2</span>
              <div className="sg-track"><i style={{ height: '88%' }} /></div>
              <span className="sg-unit">97</span>
            </div>
            <div className="sg-col is-warm">
              <span className="sg-label">POWER</span>
              <div className="sg-track"><i style={{ height: `${Math.min(92, power)}%` }} /></div>
              <span className="sg-unit">88</span>
            </div>
          </div>

          <div className="suit-figure">
            <svg className="body-wire" viewBox="0 0 200 340" aria-hidden="true">
              <defs>
                <path id="bwHelmet" d="M100 6 C86 6 78 16 78 30 L80 44 L88 55 L100 61 L112 55 L120 44 L122 30 C122 16 114 6 100 6 Z" />
                <path id="bwChest" d="M78 63 L100 69 L122 63 L130 78 L127 96 L122 112 L114 123 L86 123 L78 112 L73 96 L70 78 Z" />
                <path id="bwAbs" d="M86 123 L114 123 L116 136 L112 153 L88 153 L84 136 Z" />
                <path id="bwPelvis" d="M84 153 L116 153 L123 165 L119 177 L108 184 L100 173 L92 184 L81 177 L77 165 Z" />
                <path id="bwUpperArmL" d="M60 76 L47 84 L36 106 L27 125 L40 133 L50 111 L64 94 Z" />
                <path id="bwUpperArmR" d="M140 76 L153 84 L164 106 L173 125 L160 133 L150 111 L136 94 Z" />
                <path id="bwElbowL" d="M27 125 L40 133 L37 146 L23 137 Z" />
                <path id="bwElbowR" d="M173 125 L160 133 L163 146 L177 137 Z" />
                <path id="bwForeL" d="M23 137 L37 146 L33 177 L19 171 Z" />
                <path id="bwForeR" d="M177 137 L163 146 L167 177 L181 171 Z" />
                <path id="bwFistL" d="M19 171 L33 177 L34 192 L25 201 L12 193 L11 179 Z" />
                <path id="bwFistR" d="M181 171 L167 177 L166 192 L175 201 L188 193 L189 179 Z" />
                <path id="bwThighL" d="M78 177 L72 202 L68 234 L89 236 L93 205 L95 181 Z" />
                <path id="bwThighR" d="M122 177 L128 202 L132 234 L111 236 L107 205 L105 181 Z" />
                <path id="bwKneeL" d="M67 234 L90 236 L88 252 L71 252 L64 244 Z" />
                <path id="bwKneeR" d="M133 234 L110 236 L112 252 L129 252 L136 244 Z" />
                <path id="bwShinL" d="M71 252 L88 252 L85 291 L70 294 L66 272 Z" />
                <path id="bwShinR" d="M129 252 L112 252 L115 291 L130 294 L134 272 Z" />
                <path id="bwBootL" d="M70 294 L85 291 L89 312 L96 327 L72 331 L64 318 Z" />
                <path id="bwBootR" d="M130 294 L115 291 L111 312 L104 327 L128 331 L136 318 Z" />
              </defs>
              <ellipse cx="100" cy="165" rx="92" ry="158" fill="url(#bodyGlow)" />
              <g className="bw-fill">
                <use href="#bwHelmet" /><use href="#bwChest" /><use href="#bwAbs" /><use href="#bwPelvis" />
                <use href="#bwUpperArmL" /><use href="#bwUpperArmR" /><use href="#bwElbowL" /><use href="#bwElbowR" />
                <use href="#bwForeL" /><use href="#bwForeR" /><use href="#bwFistL" /><use href="#bwFistR" />
                <use href="#bwThighL" /><use href="#bwThighR" /><use href="#bwKneeL" /><use href="#bwKneeR" />
                <use href="#bwShinL" /><use href="#bwShinR" /><use href="#bwBootL" /><use href="#bwBootR" />
                <path d="M84 26 L116 26 L112 40 L100 46 L88 40 Z" fill="url(#armorFill)" />
                <path d="M80 82 L100 88 L120 82 L124 96 L100 102 L76 96 Z" fill="url(#armorFill)" />
              </g>
              <g className="bw-core">
                <circle cx="100" cy="92" r="10" />
                <circle cx="100" cy="92" r="6.6" />
                <circle cx="100" cy="92" r="3.4" />
                <circle cx="100" cy="92" r="1.4" />
                <path d="M100 80v5M100 99v5M88 92h5M107 92h5" />
              </g>
              <g className="bw-frame">
                <use href="#bwHelmet" /><use href="#bwChest" /><use href="#bwAbs" /><use href="#bwPelvis" />
                <use href="#bwUpperArmL" /><use href="#bwUpperArmR" /><use href="#bwElbowL" /><use href="#bwElbowR" />
                <use href="#bwForeL" /><use href="#bwForeR" /><use href="#bwFistL" /><use href="#bwFistR" />
                <use href="#bwThighL" /><use href="#bwThighR" /><use href="#bwKneeL" /><use href="#bwKneeR" />
                <use href="#bwShinL" /><use href="#bwShinR" /><use href="#bwBootL" /><use href="#bwBootR" />
                <path d="M88 55 L92 64 M112 55 L108 64 M93 62 H107" />
                <path d="M84 26 L116 26 M86 31 L95 32 M114 31 L105 32 M88 41 L94 52 M112 41 L106 52 M100 46 V58" />
                <path d="M100 69 V123 M78 82 L100 88 L122 82 M75 96 L100 102 L125 96 M80 112 L100 106 L120 112 M90 64 L100 68 L110 64" />
              </g>
              <g className="bw-grid">
                <path d="M86 131 H114 M86 139 H114 M87 146 H113 M100 123 V153" />
                <path d="M92 160 L100 171 L108 160 M100 153 V171 M82 168 H92 M118 168 H108" />
                <path d="M52 90 L42 116 M148 90 L158 116 M34 112 L44 104 M166 112 L156 104 M25 152 H35 M165 152 H175" />
                <path d="M15 184 H32 M18 191 H31 M185 184 H168 M182 191 H169" />
                <path d="M76 196 H92 M74 210 H91 M72 224 H90 M124 196 H108 M126 210 H109 M128 224 H110" />
                <path d="M68 243 H86 M132 243 H114 M69 262 H86 M68 276 H85 M131 262 H114 M132 276 H115" />
                <path d="M67 310 H87 M72 320 H91 M113 310 H134 M109 320 H128" />
                <circle cx="54" cy="83" r="1.9" /><circle cx="146" cy="83" r="1.9" />
                <circle cx="31" cy="131" r="1.6" /><circle cx="169" cy="131" r="1.6" />
                <circle cx="25" cy="176" r="1.4" /><circle cx="175" cy="176" r="1.4" />
                <circle cx="80" cy="180" r="1.6" /><circle cx="120" cy="180" r="1.6" />
                <circle cx="79" cy="244" r="1.6" /><circle cx="121" cy="244" r="1.6" />
              </g>
              <line className="bw-scan" x1="14" y1="12" x2="186" y2="12" />
            </svg>
          </div>

          <div className="suit-readrow">
            <span>HEART <b>{heart}</b> <small>BPM</small></span>
            <span>TEMP <b>22.4</b> <small>°C</small></span>
            <span>O2 <b>97</b> <small>%</small></span>
            <span>AUX <b>{core}</b> <small>%</small></span>
          </div>

          <div className="suit-wave-row">
            <div className="wave-box">
              <span className="wave-label">EKG</span>
              <svg viewBox="0 0 140 34" preserveAspectRatio="none" aria-hidden="true">
                <path className="wave-line" d="M0 20h13l3-5 3 11 4-19 4 24 4-16 4 5h10l3-5 3 9 4-15 4 19 4-12 4 4h12l3-4 3 8 4-13 4 16 4-9 4 2h16" />
              </svg>
            </div>
            <div className="wave-box">
              <span className="wave-label">EEG</span>
              <svg viewBox="0 0 140 34" preserveAspectRatio="none" aria-hidden="true">
                <path className="wave-line is-slow" d="M0 18c6-9 10 9 16 0s10 7 16 0 10-8 16 0 10 8 16 0 10-7 16 0 10 8 16 0 10-6 16 0 10 7 16 0" />
              </svg>
            </div>
            <div className="wave-box is-warm">
              <span className="wave-label">PWR</span>
              <div className="power-bars" aria-hidden="true"><i /><i /><i /><i /><i /><i /><i /><i /><i /><i /></div>
            </div>
          </div>

          <div className="suit-footer">
            <div className="online-block">
              <span className="online-cap">SUPPORT SYSTEMS OPERATIONAL</span>
              <div className="online-badge">ONLINE</div>
              <div className={`state-pill ${stateClass}`} role="status" aria-live="polite">
                <span className="state-dot" />
                <span className="state-label">{stateLabel}</span>
                <span className="state-bars" aria-hidden="true"><i /><i /><i /><i /><i /></span>
              </div>
              {voiceNote && (
                <button type="button" className={`voice-note ${voiceNote.tone}`} onClick={onVoiceNote}>
                  {voiceNote.text}
                </button>
              )}
            </div>
            <div className="integrity-chip">
              <span>SUIT INTEGRITY</span>
              <strong>{integrity}%</strong>
              <i className="suit-ticks" aria-hidden="true" />
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}

/* ── Audio feed (now playing) ───────────────────────────────────────────── */

export function MusicPanel({ media, onControl, busy = false }) {
  const [now, setNow] = useState(() => Date.now());
  const mediaRef = useRef(media);
  const stampRef = useRef(Date.now());
  useEffect(() => {
    mediaRef.current = media;
    stampRef.current = Date.now();
    setNow(Date.now());
  }, [media]);

  useEffect(() => {
    if (!media?.playing) return undefined;
    const timer = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(timer);
  }, [media?.playing, media?.title, media?.active]);

  const active = !!media?.active;
  const playing = !!media?.playing;
  const title = media?.title || '';
  const artist = media?.artist || '';
  const supported = media?.supported !== false;
  const duration = Number(media?.durationMs) || 0;
  const elapsed = useMemo(() => {
    const base = Number(mediaRef.current?.positionMs) || 0;
    if (!playing) return base;
    return Math.min(duration || base + 600000, base + Math.max(0, now - stampRef.current));
  }, [now, playing, duration]);
  const pct = duration > 0 ? Math.max(0, Math.min(100, (elapsed / duration) * 100)) : playing ? 62 : 0;

  const press = (action) => {
    if (busy) return;
    onControl(action);
  };

  return (
    <section className={`music-panel ref-audio ${playing ? 'is-playing' : ''} ${active ? 'is-active' : ''}`} aria-label="Now playing">
      <div className="mini-head">
        <span className="music-heading">
          <Music size={10} /> AUDIO FEED
        </span>
        <span className={`eq-bars ${playing ? 'is-on' : ''}`} aria-hidden="true">
          <i /><i /><i /><i /><i />
        </span>
      </div>

      {active ? (
        <>
          <div className="track-row">
            <div className="track-copy">
              <strong title={title}>{title || 'Untitled track'}</strong>
              <span>
                {artist || media?.source || 'Unknown artist'}
                {media?.source && artist ? ` · ${media.source}` : ''}
              </span>
            </div>
            <div className="track-controls">
              <button type="button" onClick={() => press('previous')} title="Previous track" aria-label="Previous track" disabled={busy}>
                <SkipBack size={11} />
              </button>
              <button
                type="button"
                className="track-main"
                onClick={() => press(playing ? 'pause' : 'play')}
                title={playing ? 'Pause music' : 'Play music'}
                aria-label={playing ? 'Pause music' : 'Play music'}
                disabled={busy}
              >
                {playing ? <Pause size={12} /> : <Play size={12} />}
              </button>
              <button type="button" onClick={() => press('next')} title="Next track" aria-label="Next track" disabled={busy}>
                <SkipForward size={11} />
              </button>
              <button type="button" onClick={() => press('stop')} title="Stop music" aria-label="Stop music" disabled={busy}>
                <Square size={9} />
              </button>
            </div>
          </div>
          <div className="track-progress" aria-hidden="true">
            <span style={{ width: `${pct}%` }} />
          </div>
          <div className="track-meta">
            <span>{duration > 0 ? formatMs(elapsed) : playing ? 'LIVE' : 'PAUSED'}</span>
            <span>{duration > 0 ? formatMs(duration) : media?.source || 'MEDIA'}</span>
          </div>
        </>
      ) : (
        <div className="track-idle">
          <div className="track-copy">
            <strong>Nothing playing, sir.</strong>
            <span>{supported ? 'Say "skip", "pause", or "stop the music".' : 'Music control is not available on this system yet.'}</span>
          </div>
          <Radio size={12} className="idle-wave" />
        </div>
      )}
    </section>
  );
}

/* ── Right: stacked CPU monitors ────────────────────────────────────────── */

export function GpuRack() {
  const [t, setT] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setT(Date.now()), 1500);
    return () => clearInterval(timer);
  }, []);

  return (
    <section className="gpu-panel ref-cpu" aria-label="Compute diagnostics">
      <div className="rack-head">
        <span className="rack-title">SYSTEM MONITOR</span>
        <span className="rack-sub">CPU ARRAY</span>
        <span className="rack-live"><i /> LIVE</span>
      </div>
      <div className="gpu-rack">
        {Array.from({ length: 9 }).map((_, i) => {
          const idx = i + 1;
          const pct = Math.round(wave(idx * 3.1, t, i % 3 === 0 ? 46 : 28, 34, 2.4));
          const temp = 42 + Math.round(wave(idx * 1.3, t, 44, 14, 1.2) * 0.25);
          const pts = sparkPoints(idx * 5.3, t, 26, 40, 40);
          return (
            <div className={`gpu-box ${pct > 70 ? 'is-hot' : ''}`} key={idx}>
              <div className="gpu-main">
                <span className="gpu-name">
                  CPU {String(idx).padStart(2, '0')}
                  <i>LIVE</i>
                </span>
                <svg className="gpu-chart" viewBox="0 0 100 26" preserveAspectRatio="none" aria-hidden="true">
                  <polygon points={areaPoints(pts)} className="gpu-area" />
                  <polyline points={pts} className="gpu-line" />
                </svg>
              </div>
              <div className="gpu-stats">
                <span className="gpu-stat">
                  <small>USAGE</small>
                  <b>{pct}%</b>
                </span>
                <span className="gpu-stat">
                  <small>TEMP</small>
                  <b>{temp}°C</b>
                </span>
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}

/* ── Bottom strip: world map, traffic, recycle bin, audio and power cards ─ */

const PLACES = [
  ['NEW YORK', 'ONLINE'],
  ['LONDON', 'ONLINE'],
  ['TOKYO', 'ONLINE'],
  ['SYDNEY', 'STANDBY'],
  ['DUBAI', 'ONLINE'],
];

export function DiagnosticStrip({ health, media, online = true, onMusicControl, musicBusy = false }) {
  const [t, setT] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setT(Date.now()), 1600);
    return () => clearInterval(timer);
  }, []);

  const down = Math.round(wave(7, t, 140, 90, 1.8));
  const up = Math.round(wave(11, t, 48, 36, 2.1));
  const power = Math.round(wave(13, t, 86, 7, 0.5));
  const thermal = Math.round(wave(17, t, 58, 12, 0.7));
  const host = health?.hostname || 'workstation';
  const apps = health?.apps?.indexed ?? 0;

  const downMain = sparkPoints(21, t, 28, 42, 42);
  const upMain = sparkPoints(29, t, 28, 22, 26);
  const downSide = sparkPoints(41, t, 26, 40, 36);
  const upSide = sparkPoints(47, t, 26, 20, 24);

  return (
    <section className="diag-strip ref-bottom" aria-label="System telemetry">
      <div className="strip-col strip-left">
        <div className="world-panel ref-panel">
          <div className="strip-head">
            <span>GLOBAL NETWORK</span>
            <span className="strip-tag">{online ? 'LINKED' : 'OFFLINE'}</span>
          </div>
          <div className="world-body">
            <svg className="world-map" viewBox="0 0 150 68" preserveAspectRatio="xMidYMid meet" aria-hidden="true">
              <defs>
                <linearGradient id="worldFill" x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0" stopColor="#a4ddff" />
                  <stop offset="0.45" stopColor="#3d9cff" />
                  <stop offset="1" stopColor="#1357bf" />
                </linearGradient>
                <pattern id="worldDots" width="3" height="3" patternUnits="userSpaceOnUse">
                  <circle cx="1" cy="1" r="0.6" fill="rgba(210,238,255,0.5)" />
                </pattern>
                <g id="worldShapes">
                  <path d="M7 14 12 9 21 6 31 7 40 6 49 9 46 14 53 15 49 20 42 19 41 25 45 29 43 34 39 32 35 38 31 35 27 31 22 27 18 23 11 19Z" />
                  <path d="M51 3 61 2 66 6 62 11 54 10 49 7Z" />
                  <path d="M42 38 48 39 54 43 53 49 49 56 46 63 42 66 40 60 39 52 37 46 39 41Z" />
                  <path d="M67 16 70 11 76 9 82 10 86 14 82 18 77 21 72 19 68 21Z" />
                  <path d="M76 4 83 3 85 8 80 11 75 8Z" />
                  <path d="M65 12 68 10 69 14 67 17 64 15Z" />
                  <path d="M66 25 72 21 80 22 85 25 87 32 83 39 78 46 74 53 70 57 67 52 64 44 62 36 63 29Z" />
                  <path d="M83 46 85 44 87 50 84 54 82 50Z" />
                  <path d="M84 14 87 8 95 6 104 7 114 5 126 7 136 10 143 15 138 20 132 23 126 22 122 27 116 29 110 27 106 23 100 22 96 25 90 22 84 20Z" />
                  <path d="M100 24 106 24 110 28 108 34 104 40 100 33 98 28Z" />
                  <path d="M112 32 118 34 124 36 130 40 126 42 120 39 114 38 110 35Z" />
                  <path d="M132 22 135 20 137 25 134 29 132 26Z" />
                  <path d="M120 46 128 43 136 45 141 50 138 56 132 59 124 57 119 53Z" />
                  <path d="M142 58 144 56 146 61 143 64Z" />
                  <circle cx="112" cy="30" r="1.1" />
                  <circle cx="118" cy="42" r="1" />
                  <circle cx="128" cy="38" r="1.1" />
                  <circle cx="144" cy="42" r="0.9" />
                </g>
                <clipPath id="worldClip">
                  <use href="#worldShapes" />
                </clipPath>
              </defs>
              <g className="world-land">
                <use href="#worldShapes" fill="url(#worldFill)" fillOpacity="0.92" />
                <rect width="150" height="68" fill="url(#worldDots)" clipPath="url(#worldClip)" />
              </g>
              <g className="map-grid" aria-hidden="true">
                <path d="M0 17h150M0 34h150M0 51h150M30 0v68M60 0v68M90 0v68M120 0v68" />
              </g>
              <g className="map-nodes">
                <circle cx="30" cy="22" r="1.6" />
                <circle cx="71" cy="15" r="1.6" />
                <circle cx="116" cy="18" r="1.6" />
                <circle cx="130" cy="51" r="1.6" />
                <circle cx="74" cy="33" r="1.3" />
              </g>
            </svg>
            <div className="places-table">
              {PLACES.map(([name, status], index) => (
                <div className="place-row" key={name}>
                  <span>{name}</span>
                  <i className={status === 'ONLINE' ? 'is-on' : ''} />
                  <b>{status === 'ONLINE' ? `${[18, 24, 31, 0, 28][index]}MS` : '--'}</b>
                  <em>{status === 'ONLINE' ? 'ONLINE' : 'IDLE'}</em>
                </div>
              ))}
              <div className="place-row is-meta">
                <span>{String(host).toUpperCase().slice(0, 12)}</span>
                <i className={online ? 'is-on' : ''} />
                <b>{apps} APPS</b>
                <em>{online ? 'ACTIVE' : 'OFFLINE'}</em>
              </div>
            </div>
          </div>
        </div>
        <div className="net-panel traffic-box ref-panel">
          <div className="strip-head">
            <span>NETWORK TRAFFIC DOWN</span>
            <span className="strip-tag">LIVE</span>
          </div>
          <div className="net-chart">
            <svg viewBox="0 0 140 26" preserveAspectRatio="none" aria-hidden="true">
              <polyline points={downSide} className="net-area is-down" />
              <polyline points={upSide} className="net-area is-up" />
            </svg>
          </div>
          <div className="net-reads">
            <span>DOWN <strong>{down} KB/S</strong></span>
            <span>TOTAL <strong>4.8 GB</strong></span>
          </div>
        </div>
      </div>

      <div className="strip-col strip-mid">
        <div className="mid-widgets">
          <div className="bin-panel ref-panel">
            <svg className="bin-cube" viewBox="0 0 44 44" aria-hidden="true">
              <path d="M22 4 38 13v18L22 40 6 31V13z" fill="none" stroke="rgba(150,200,255,0.7)" strokeWidth="1.2" />
              <path d="M6 13l16 9 16-9M22 22v18" fill="none" stroke="rgba(140,190,255,0.55)" strokeWidth="1" />
              <path d="M13 17.5l16-9M13 26.5l16-9" fill="none" stroke="rgba(70,155,255,0.9)" strokeWidth="2.2" />
            </svg>
            <div className="bin-copy">
              <span className="bin-eyebrow">RECYCLE BIN</span>
              <span className="bin-line">CAPACITY <b>104 GB</b></span>
              <strong>STANDBY</strong>
            </div>
            <span className="bin-size">129.6 <small>KB</small></span>
          </div>
          <MusicPanel media={media} onControl={onMusicControl || (() => {})} busy={musicBusy} />
        </div>
        <div className="net-panel traffic-box is-tall ref-panel">
          <div className="strip-head">
            <span>NETWORK TRAFFIC</span>
            <span className="strip-tag">ACTIVE</span>
          </div>
          <div className="net-chart">
            <svg viewBox="0 0 140 26" preserveAspectRatio="none" aria-hidden="true">
              <polyline points={downMain} className="net-area is-down" />
              <polyline points={upMain} className="net-area is-up" />
            </svg>
          </div>
          <div className="net-reads">
            <span>DOWN <strong>{down} KB/S</strong></span>
            <span>UP <strong>{up} KB/S</strong></span>
            <span>CORES <strong>{(health?.backend?.cores || 16)} LOGICAL</strong></span>
          </div>
        </div>
      </div>

      <div className="strip-col strip-right">
        <div className="status-panels">
          <div className="perf-card ref-panel">
            <div className="perf-icon" aria-hidden="true">
              <svg viewBox="0 0 36 36">
                <circle cx="18" cy="18" r="14" className="perf-ring" />
                <circle cx="18" cy="18" r="14" className="perf-ring-on" strokeDasharray="66 88" />
                <path d="M18 11v7l5 3" className="perf-hand" />
              </svg>
            </div>
            <div className="perf-body">
              <div className="bar-line">
                <span>ARC OUTPUT</span>
                <strong>{power}%</strong>
              </div>
              <div className="hud-bar"><i style={{ width: `${power}%` }} /></div>
              <span className="perf-note">REACTOR STABLE</span>
            </div>
          </div>
          <div className="perf-card ref-panel">
            <div className="perf-icon" aria-hidden="true">
              <svg viewBox="0 0 36 36">
                <circle cx="18" cy="18" r="14" className="perf-ring" />
                <circle cx="18" cy="18" r="14" className="perf-ring-on is-warm" strokeDasharray="44 88" />
                <path d="M18 11v7l5 3" className="perf-hand" />
              </svg>
            </div>
            <div className="perf-body">
              <div className="bar-line">
                <span>THERMAL LOAD</span>
                <strong>{thermal}%</strong>
              </div>
              <div className="hud-bar is-warm"><i style={{ width: `${thermal}%` }} /></div>
              <span className="perf-note">COOLANT NOMINAL</span>
            </div>
          </div>
        </div>
        <div className="net-panel traffic-box ref-panel">
          <div className="strip-head">
            <span>NETWORK TRAFFIC UP</span>
            <span className="strip-tag">LIVE</span>
          </div>
          <div className="net-chart">
            <svg viewBox="0 0 140 26" preserveAspectRatio="none" aria-hidden="true">
              <polyline points={sparkPoints(53, t, 26, 38, 34)} className="net-area is-down" />
              <polyline points={sparkPoints(59, t, 26, 22, 26)} className="net-area is-up" />
            </svg>
          </div>
          <div className="net-reads">
            <span>UP <strong>{up} KB/S</strong></span>
            <span>NODE <strong>{online ? '0x7F' : 'OFFLINE'}</strong></span>
          </div>
        </div>
      </div>
    </section>
  );
}
