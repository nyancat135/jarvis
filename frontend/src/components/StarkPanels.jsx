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

/* ── Left: RUNNING gauge + SUIT DIAGNOSTICS ─────────────────────────────── */

export function DiagnosticsPanel({ stateLabel = 'System online', caption = '' }) {
  const [tick, setTick] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => setTick((v) => v + 1), 900);
    return () => clearInterval(timer);
  }, []);

  const t = Date.now();
  const heart = Math.round(wave(1, t, 84, 10, 1.4));
  const o2 = 97;
  const power = Math.round(wave(2, t, 88, 6, 0.6));
  const core = Math.round(wave(3, t, 62, 8, 0.5));
  const sync = Math.round(wave(4, t, 93, 5, 0.8));
  const running = /listening|processing|speaking/i.test(stateLabel);
  const gaugePct = running ? 88 : 74;

  return (
    <section className="diag-panel" aria-label="Suit diagnostics">
      <div className="diag-rail" aria-hidden="true">
        <span>SUIT DIAGNOSTICS</span>
      </div>
      <div className="diag-top">
        <div className={`run-gauge ${running ? 'is-hot' : ''}`} aria-hidden="true">
          <svg viewBox="0 0 120 120">
            <circle cx="60" cy="60" r="54" className="rg-track" />
            <circle cx="60" cy="60" r="46" className="rg-track-dash" />
            <circle
              cx="60"
              cy="60"
              r="54"
              className="rg-arc"
              strokeDasharray={`${(gaugePct / 100) * 339.3} 339.3`}
            />
            {Array.from({ length: 36 }).map((_, i) => {
              const a = (i / 36) * Math.PI * 2;
              const r1 = i % 3 === 0 ? 41 : 43.5;
              return (
                <line
                  key={i}
                  x1={60 + Math.cos(a) * r1}
                  y1={60 + Math.sin(a) * r1}
                  x2={60 + Math.cos(a) * 45}
                  y2={60 + Math.sin(a) * 45}
                  className="rg-tick"
                />
              );
            })}
          </svg>
          <div className="rg-copy">
            <strong>{running ? 'ACTIVE' : 'RUNNING'}</strong>
            <span>{gaugePct}%</span>
          </div>
        </div>

        <div className="suit-panel">
          <div className="mini-head">
            <span>SUIT DIAGNOSTICS</span>
            <span className="mini-dot" />
          </div>
          <div className="suit-body">
            <svg className="body-wire" viewBox="0 0 100 112" aria-hidden="true">
              <defs>
                <linearGradient id="bodyFill" x1="0" y1="0" x2="1" y2="1">
                  <stop offset="0" stopColor="#5cb8ff" stopOpacity="0.26" />
                  <stop offset="1" stopColor="#1b5fb8" stopOpacity="0.05" />
                </linearGradient>
              </defs>
              <g className="bw-fill">
                <path d="M42 24h16l12 5 12 16-8 5-7-9v15l-4 15H39l-4-15V41l-7 9-8-5 12-16z" />
                <path d="M40 26h20l6 18-8 19H42l-8-19z" />
                <path d="M39 71h22l-2 15-4 21h-4l-2-17-2 17h-4l-4-21z" />
              </g>
              <g className="bw-frame">
                <circle cx="50" cy="13" r="8.5" />
                <path d="M42 22h16l11 4 12 17-6 15-7-10 1 18-4 12H35l-4-12 1-18-7 10-6-15 12-17z" />
                <path d="M50 24v42M35 35l15 5 15-5M35 47l15 4 15-4M36 58l14 3 14-3" />
                <path d="M29 42l-5 15M71 42l5 15" />
                <path d="M35 74h30l-2 17-5 18h-5l-3-19-3 19h-5l-5-18z" />
                <path d="M50 74v18" />
                <path d="M42 13h16M50 4v3" />
              </g>
              <g className="bw-grid">
                <path d="M42 30h16M40 38h20M39 46h22M40 54h20M42 62h16" />
                <path d="M50 28v40M42 36l8 6 8-6M42 52l8 5 8-5" />
                <circle cx="43" cy="13" r="1" />
                <circle cx="57" cy="13" r="1" />
                <path d="M46 16c2 2 6 2 8 0" />
              </g>
              <g className="bw-core">
                <circle cx="50" cy="42" r="5.4" />
                <circle cx="50" cy="42" r="2.1" />
                <path d="M50 33v4M50 47v4M41 42h4M55 42h4" />
              </g>
              <line className="bw-scan" x1="26" y1="10" x2="74" y2="10" />
            </svg>
            <div className="suit-overlay">
              <span className="online-badge">ONLINE</span>
              <strong className="online-state">SYSTEM ONLINE</strong>
            </div>
          </div>
        </div>
      </div>

      <div className="meter-deck">
        <div className="meters">
          {[
            ['HEART', heart, 'bpm'],
            ['O2', o2, '%'],
            ['PWR', power, '%'],
            ['CORE', core, '°'],
            ['SYNC', sync, '%'],
          ].map(([label, value, unit]) => (
            <div className="meter" key={label}>
              <span className="meter-label">{label}</span>
              <div className="meter-bars" aria-hidden="true">
                {Array.from({ length: 4 }).map((_, i) => (
                  <i key={i} className={i < Math.round((value / 100) * 4) ? 'is-on' : ''} />
                ))}
              </div>
              <span className="meter-value">
                <b>{value}</b>
                <small>{unit}</small>
              </span>
            </div>
          ))}
        </div>
        <div className="suit-foot">
          <span>SUIT INTEGRITY</span>
          <strong>{Math.min(99, 94 + (tick % 3))}%</strong>
          <i className="suit-ticks" aria-hidden="true" />
        </div>
      </div>

      <div className="wave-row">
        <div className="wave-box">
          <span className="wave-label">EKG</span>
          <svg viewBox="0 0 120 30" preserveAspectRatio="none" aria-hidden="true">
            <path
              className="wave-line"
              d="M0 18h14l3-6 3 12 4-18 4 22 4-14 4 4h10l3-5 3 9 4-13 4 16 4-10 4 3h12l3-4 3 8 4-11 4 13 4-8 4 2h14"
            />
          </svg>
        </div>
        <div className="wave-box">
          <span className="wave-label">EEG</span>
          <svg viewBox="0 0 120 30" preserveAspectRatio="none" aria-hidden="true">
            <path
              className="wave-line is-slow"
              d="M0 16c6-8 10 8 16 0s10 6 16 0 10-7 16 0 10 7 16 0 10-6 16 0 10 7 16 0 10-6 16 0"
            />
          </svg>
        </div>
      </div>
      {caption ? <span className="sr-only">{caption}</span> : null}
    </section>
  );
}

/* ── Music panel ────────────────────────────────────────────────────────── */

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
    <section className={`music-panel ${playing ? 'is-playing' : ''} ${active ? 'is-active' : ''}`} aria-label="Now playing">
      <div className="mini-head">
        <span className="music-heading">
          <Music size={11} /> NOW PLAYING
        </span>
        <span className={`eq-bars ${playing ? 'is-on' : ''}`} aria-hidden="true">
          <i />
          <i />
          <i />
          <i />
          <i />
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
                <SkipBack size={13} />
              </button>
              <button
                type="button"
                className="track-main"
                onClick={() => press(playing ? 'pause' : 'play')}
                title={playing ? 'Pause music' : 'Play music'}
                aria-label={playing ? 'Pause music' : 'Play music'}
                disabled={busy}
              >
                {playing ? <Pause size={14} /> : <Play size={14} />}
              </button>
              <button type="button" onClick={() => press('next')} title="Next track" aria-label="Next track" disabled={busy}>
                <SkipForward size={13} />
              </button>
              <button type="button" onClick={() => press('stop')} title="Stop music" aria-label="Stop music" disabled={busy}>
                <Square size={11} />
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
            <span>
              {supported
                ? 'Say "skip", "pause", or "stop the music".'
                : 'Music control is not available on this system yet.'}
            </span>
          </div>
          <Radio size={14} className="idle-wave" />
        </div>
      )}
    </section>
  );
}

/* ── Right: GPU1..GPU8 rack ─────────────────────────────────────────────── */

export function GpuRack() {
  const [t, setT] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setT(Date.now()), 1500);
    return () => clearInterval(timer);
  }, []);

  return (
    <section className="gpu-panel" aria-label="Compute diagnostics">
      <div className="rack-head">
        <span className="rack-title">GPU ARRAY</span>
        <span className="rack-sub">TELEMETRY</span>
        <span className="rack-live">
          <i /> LIVE
        </span>
      </div>
      <div className="gpu-rack">
        {Array.from({ length: 8 }).map((_, i) => {
          const idx = i + 1;
          const pct = Math.round(wave(idx * 3.1, t, i % 3 === 0 ? 46 : 28, 34, 2.4));
          const mem = Math.min(98, Math.round(32 + pct * 0.42));
          const temp = 42 + Math.round(wave(idx * 1.3, t, 44, 14, 1.2) * 0.25);
          const clk = (1.05 + pct * 0.008).toFixed(2);
          const pts = sparkPoints(idx * 5.3, t, 26, 40, 40);
          return (
            <div className={`gpu-box ${pct > 70 ? 'is-hot' : ''}`} key={idx}>
              <div className="gpu-main">
                <span className="gpu-name">
                  GPU{idx}
                  <i>TELEMETRY</i>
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
                  <small>MEM</small>
                  <b>{mem}%</b>
                </span>
                <span className="gpu-stat">
                  <small>TEMP</small>
                  <b>{temp}°C</b>
                </span>
                <span className="gpu-stat">
                  <small>CLK</small>
                  <b>{clk}G</b>
                </span>
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}

/* ── Bottom strip: world map, traffic, recycle bin and performance cards ── */

const PLACES = [
  ['NEW YORK', 'ONLINE'],
  ['LONDON', 'ONLINE'],
  ['TOKYO', 'ONLINE'],
  ['SYDNEY', 'STANDBY'],
  ['DUBAI', 'ONLINE'],
];

export function DiagnosticStrip({ health, media, online = true }) {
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
  const memCount = health?.memory?.count ?? 0;

  const downMain = sparkPoints(21, t, 28, 42, 42);
  const upMain = sparkPoints(29, t, 28, 22, 26);
  const downSide = sparkPoints(41, t, 26, 40, 36);
  const upSide = sparkPoints(47, t, 26, 20, 24);

  return (
    <section className="diag-strip" aria-label="System telemetry">
      <div className="strip-col">
        <div className="world-panel">
          <div className="strip-head">
            <span>GLOBAL NETWORK</span>
            <span className="strip-tag">{online ? 'LINKED' : 'OFFLINE'}</span>
          </div>
          <div className="world-body">
            <svg className="world-map" viewBox="0 0 150 68" aria-hidden="true">
              <defs>
                <linearGradient id="worldFill" x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0" stopColor="#7fd0ff" />
                  <stop offset="1" stopColor="#1c66cf" />
                </linearGradient>
                <pattern id="worldDots" width="3" height="3" patternUnits="userSpaceOnUse">
                  <circle cx="1" cy="1" r="0.62" fill="rgba(190,230,255,0.55)" />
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
                <use href="#worldShapes" fill="url(#worldFill)" fillOpacity="0.72" />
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
        <div className="net-panel traffic-box">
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
            <span>
              DOWN <strong>{down} KB/S</strong>
            </span>
            <span>
              TOTAL <strong>4.8 GB</strong>
            </span>
          </div>
        </div>
      </div>

      <div className="strip-col">
        <div className="bin-panel">
          <svg className="bin-cube" viewBox="0 0 44 44" aria-hidden="true">
            <path d="M22 4 38 13v18L22 40 6 31V13z" fill="none" stroke="rgba(140,190,255,0.55)" strokeWidth="1.2" />
            <path d="M6 13l16 9 16-9M22 22v18" fill="none" stroke="rgba(140,190,255,0.45)" strokeWidth="1" />
            <path d="M13 17.5l16-9M13 26.5l16-9" fill="none" stroke="rgba(70,155,255,0.8)" strokeWidth="2.2" />
          </svg>
          <div className="bin-copy">
            <span className="bin-eyebrow">RECYCLE BIN</span>
            <span className="bin-line">
              CAPACITY <b>104 GB</b>
            </span>
            <strong>{media?.playing ? 'AUDIO ACTIVE' : 'STANDBY'}</strong>
          </div>
          <span className="bin-size">
            129.8 <small>KB</small>
          </span>
        </div>
        <div className="net-panel traffic-box is-tall">
          <div className="strip-head">
            <span>NETWORK TRAFFIC</span>
            <span className="strip-tag">{online ? 'ACTIVE' : 'DOWN'}</span>
          </div>
          <div className="net-chart">
            <svg viewBox="0 0 140 26" preserveAspectRatio="none" aria-hidden="true">
              <polyline points={downMain} className="net-area is-down" />
              <polyline points={upMain} className="net-area is-up" />
            </svg>
          </div>
          <div className="net-reads">
            <span>
              DOWN <strong>{down} KB/S</strong>
            </span>
            <span>
              UP <strong>{up} KB/S</strong>
            </span>
            <span>
              MEM <strong>{memCount}</strong>
            </span>
          </div>
        </div>
      </div>

      <div className="strip-col">
        <div className="status-panels">
          <div className="perf-card">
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
              <div className="hud-bar">
                <i style={{ width: `${power}%` }} />
              </div>
              <span className="perf-note">REACTOR STABLE</span>
            </div>
          </div>
          <div className="perf-card">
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
              <div className="hud-bar is-warm">
                <i style={{ width: `${thermal}%` }} />
              </div>
              <span className="perf-note">COOLANT NOMINAL</span>
            </div>
          </div>
        </div>
        <div className="net-panel traffic-box">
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
            <span>
              UP <strong>{up} KB/S</strong>
            </span>
            <span>
              NODE <strong>{online ? '0x7F' : 'OFFLINE'}</strong>
            </span>
          </div>
        </div>
      </div>
    </section>
  );
}
