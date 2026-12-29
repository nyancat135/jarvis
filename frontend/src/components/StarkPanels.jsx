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
      <svg className="suit-frame" viewBox="0 0 340 520" preserveAspectRatio="none" aria-hidden="true">
        <defs>
          <linearGradient id="suitEdge" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor="#e4edf5" stopOpacity="0.82" />
            <stop offset="0.4" stopColor="#7da9d8" stopOpacity="0.55" />
            <stop offset="0.75" stopColor="#dfe9f2" stopOpacity="0.7" />
            <stop offset="1" stopColor="#6f9dca" stopOpacity="0.45" />
          </linearGradient>
          <linearGradient id="suitGlass" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor="#1a2634" stopOpacity="0.78" />
            <stop offset="0.45" stopColor="#070d15" stopOpacity="0.86" />
            <stop offset="1" stopColor="#03070c" stopOpacity="0.92" />
          </linearGradient>
          <linearGradient id="bodyFill" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor="#8ed8ff" stopOpacity="0.38" />
            <stop offset="0.5" stopColor="#2b82de" stopOpacity="0.18" />
            <stop offset="1" stopColor="#113f7c" stopOpacity="0.05" />
          </linearGradient>
          <radialGradient id="bodyGlow" cx="50%" cy="42%" r="58%">
            <stop offset="0" stopColor="#3d9dff" stopOpacity="0.36" />
            <stop offset="1" stopColor="#3d9dff" stopOpacity="0" />
          </radialGradient>
          <linearGradient id="armorFill" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#9fe2ff" stopOpacity="0.3" />
            <stop offset="1" stopColor="#1f6fd0" stopOpacity="0.08" />
          </linearGradient>
        </defs>
        <polygon points="66,2 338,2 338,428 302,518 16,518 2,474 2,286 20,128 54,42" fill="url(#suitGlass)" stroke="url(#suitEdge)" strokeWidth="1.6" />
        <polyline points="20,128 2,286 2,474 16,518 302,518 338,428" fill="none" stroke="#8ec8ff" strokeOpacity="0.28" strokeWidth="1" />
        <path d="M18 132 L60 46 L70 6" fill="none" stroke="#dce8f3" strokeOpacity="0.65" strokeWidth="1" />
        <path d="M4 470 L18 514 L302 514" fill="none" stroke="#63b2ff" strokeOpacity="0.5" strokeWidth="1.2" />
      </svg>

      <div className="diag-rail" aria-hidden="true"><span>SUIT DIAGNOSTICS</span></div>

      <div className="suit-inner">
        <div className="suit-eyebrow"><span>MARK VII // BIO TELEMETRY</span><span>LIVE</span></div>

        <div className="suit-main">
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

            <svg className="body-wire" viewBox="0 0 140 190" aria-hidden="true">
              <ellipse cx="70" cy="88" rx="60" ry="88" fill="url(#bodyGlow)" />
              <g className="bw-fill">
                <path d="M58 48l12-5 12 5 11 2 9 8 8 20 7 24-7 6-7-14 2 34-4 22H39l-4-22 2-34-7 14-7-6 7-24 8-20 9-8z" />
                <path d="M42 100h56l-3 24-7 28-5 28h-9l-5-27-5 27h-9l-5-28-7-28z" />
                <path d="M53 76l17 6 17-6-3 22-14 8-14-8z" fill="url(#armorFill)" />
                <path d="M56 112l14 5 14-5-3 14-11 5-11-5z" fill="url(#armorFill)" />
              </g>
              <g className="bw-frame">
                <path d="M56 31c0-13 6-21 14-21s14 8 14 21l3 8-4 10-3 7-10 4-10-4-3-7-4-10z" />
                <path d="M57 30l6-4 7 2 7-2 6 4M59 27h22M63 23v9M77 23v9M64 37l6 3 6-3M62 43l8 4 8-4M70 40v11" />
                <path d="M60 53l10 5 10-5" />
                <path d="M54 55l16 6 16-6M48 61l10-2 12 2 12-2 10 2 10 11 6 17 7 24-8 6-8-15-1-1-2 17 2 19-2 12-14 4-14-5H56l-14-9-3-12 2-19-2-17-1 1-8 15-8-6 7-24 6-17z" />
                <path d="M49 69l21 7 21-7M46 80l24 7 24-7M45 92l25 7 25-7M47 103l23 6 23-6" />
                <path d="M70 64v45M57 72l13 6 13-6M55 83l15 6 15-6M55 95l15 5 15-5" />
                <path d="M58 68c5 2 8 2 12 0s7-2 12 0M62 75h16M63 86h14M63 97h14" />
                <path d="M35 68l-9 11-8 25-4 19 3 10 8-1 6-22 6-17" />
                <path d="M105 68l9 11 8 25 4 19-3 10-8-1-6-22-6-17" />
                <path d="M28 86l10 4M112 86l-10 4M21 103l11 4M119 103l-11 4M18 115l10 3M122 115l-10 3" />
                <circle cx="17" cy="126" r="4" /><circle cx="123" cy="126" r="4" />
                <path d="M50 105h40l4 11-5 11H51l-5-11z" />
                <path d="M58 109v14M70 108v17M82 109v14M52 117h36M60 122l10 7 10-7" />
                <path d="M37 124l18 4 15-5 15 5 18-4-6 13-27 5-27-5z" />
                <path d="M44 130l-4 26-2 32h14l3-24 4-24-1-12zM96 130l4 26 2 32H88l-3-24-4-24 1-12z" />
                <path d="M70 134v25M57 136l13 4 13-4M49 148l21 4 21-4M56 156l14 4 14-4" />
                <path d="M44 157l-3 10 6 3 11-1-1-10zM96 157l3 10-6 3-11-1 1-10z" />
                <path d="M38 186h18l1-8-10-3-11 3zM102 186H84l-1-8 10-3 11 3z" />
                <path d="M40 170h12M100 170H88M40 178h12M100 178H88" />
                <path d="M51 138l5 22M89 138l-5 22" />
              </g>
              <g className="bw-grid">
                <path d="M50 76h40M48 88h44M49 100h42M46 110l6 4M94 110l-6 4" />
                <path d="M70 69v12M60 72l10 6 10-6M62 93l8 5 8-5" />
                <path d="M38 84l6 14M102 84l-6 14M29 112l5 10M111 112l-5 10" />
                <path d="M42 140l10 6M98 140l-10 6M48 168h8M92 168h-8" />
                <circle cx="43" cy="65" r="2.2" /><circle cx="97" cy="65" r="2.2" />
                <circle cx="45" cy="129" r="1.6" /><circle cx="95" cy="129" r="1.6" />
                <circle cx="42" cy="151" r="1.4" /><circle cx="98" cy="151" r="1.4" />
              </g>
              <g className="bw-core">
                <circle cx="70" cy="85" r="7.4" />
                <circle cx="70" cy="85" r="4" />
                <circle cx="70" cy="85" r="1.8" />
                <path d="M70 73v5M70 92v5M58 85h5M77 85h5" />
              </g>
              <line className="bw-scan" x1="26" y1="18" x2="114" y2="18" />
            </svg>
          </div>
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
