import { useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  Music,
  Pause,
  Play,
  Radio,
  SkipBack,
  SkipForward,
  Square,
  Trash2,
  Wifi,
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
    const y = 34 - (wave(seed + i * 0.31, t, base, amp, 2.2) / 100) * 30;
    pts.push(`${x.toFixed(1)},${y.toFixed(1)}`);
  }
  return pts.join(' ');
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
            <svg className="body-wire" viewBox="0 0 64 108" aria-hidden="true">
              <g className="bw-frame">
                <circle cx="32" cy="12" r="7.5" />
                <path d="M32 20v24M32 25 17 36M32 25l15 11M20 30l-4 15M44 30l4 15" />
                <path d="M22 44h20l3 14H19z" />
                <path d="M32 44v14" />
                <path d="M25 58l-2 25 4 16M39 58l2 25-4 16" />
                <path d="M12 26l8-3M52 26l-8-3" />
                <path d="M22 12h5M37 12h5M32 5v5" />
              </g>
              <g className="bw-core">
                <circle cx="32" cy="34" r="4.6" />
                <circle cx="32" cy="34" r="1.6" />
                <path d="M32 26v3M32 39v3M24 34h3M37 34h3" />
              </g>
            </svg>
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
                    {value}
                    <small>{unit}</small>
                  </span>
                </div>
              ))}
            </div>
          </div>
          <div className="suit-foot">
            <span>SUIT INTEGRITY</span>
            <strong>{Math.min(99, 94 + (tick % 3))}%</strong>
          </div>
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
    <section className="gpu-rack" aria-label="Compute diagnostics">
      {Array.from({ length: 8 }).map((_, i) => {
        const idx = i + 1;
        const pct = Math.round(wave(idx * 3.1, t, i % 3 === 0 ? 46 : 28, 34, 2.4));
        const temp = 42 + Math.round(wave(idx * 1.3, t, 44, 14, 1.2) * 0.25);
        return (
          <div className={`gpu-box ${pct > 70 ? 'is-hot' : ''}`} key={idx}>
            <span className="gpu-tag">GPU{idx}</span>
            <svg viewBox="0 0 100 26" preserveAspectRatio="none" aria-hidden="true">
              <polyline points={sparkPoints(idx * 5.3, t, 22, 40, 40)} className="gpu-spark" />
            </svg>
            <div className="gpu-read">
              <strong>{pct}%</strong>
              <span>{temp}°C</span>
            </div>
          </div>
        );
      })}
    </section>
  );
}

/* ── Bottom strip: world map, network traffic, status panels, bin ───────── */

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

  return (
    <section className="diag-strip" aria-label="System telemetry">
      <div className="world-panel">
        <div className="strip-head">
          <span>GLOBAL NETWORK</span>
          <span className="strip-tag">{online ? 'LINKED' : 'OFFLINE'}</span>
        </div>
        <div className="world-body">
          <svg className="world-map" viewBox="0 0 150 68" aria-hidden="true">
            <defs>
              <pattern id="worldDots" width="4" height="4" patternUnits="userSpaceOnUse">
                <circle cx="1.2" cy="1.2" r="0.75" fill="rgba(94,190,255,0.55)" />
              </pattern>
              <mask id="worldMask">
                <g fill="#fff">
                  <path d="M12 14c8-7 26-9 38-4 5 2 10 1 12 6 2 4-5 8-10 8-4 0-7 4-11 6-6 3-10-2-15-4-6-3-19-5-14-12z" />
                  <path d="M30 36c5-2 11 2 10 8-1 7-3 14-5 18-2 4-5 0-5-6 0-7-6-17 0-20z" />
                  <path d="M65 12c10-5 26-4 34 2 4 3 12 2 16 8 3 5-6 8-12 7-7-1-10 5-16 5-6 1-11-4-17-5-8-1-15-11-5-17z" />
                  <path d="M70 34c6-3 14 0 15 7 1 7-3 15-6 20-3 5-8-2-9-8-1-7-6-15 0-19z" />
                  <path d="M112 8c6-3 16-2 21 2 5 4 8 10 3 13-5 3-11 0-16-1-6-1-13-10-8-14z" />
                  <path d="M120 46c7-4 17-2 19 4 2 5-5 10-11 10-6 0-15-10-8-14z" />
                </g>
              </mask>
            </defs>
            <rect width="150" height="68" fill="url(#worldDots)" mask="url(#worldMask)" />
            <g className="map-nodes">
              <circle cx="27" cy="26" r="1.6" />
              <circle cx="69" cy="22" r="1.6" />
              <circle cx="116" cy="24" r="1.6" />
              <circle cx="127" cy="51" r="1.6" />
              <circle cx="80" cy="35" r="1.3" />
            </g>
          </svg>
          <div className="places-table">
            {PLACES.map(([name, status]) => (
              <div className="place-row" key={name}>
                <span>{name}</span>
                <i className={status === 'ONLINE' ? 'is-on' : ''} />
                <em>{status === 'ONLINE' ? 'ONLINE' : 'IDLE'}</em>
              </div>
            ))}
            <div className="place-row is-meta">
              <span>{String(host).toUpperCase().slice(0, 12)}</span>
              <i className={online ? 'is-on' : ''} />
              <em>{apps} APPS</em>
            </div>
          </div>
        </div>
      </div>

      <div className="net-panel">
        <div className="strip-head">
          <span>NETWORK TRAFFIC</span>
          <span className="strip-tag">{online ? 'ACTIVE' : 'DOWN'}</span>
        </div>
        <div className="net-chart">
          <svg viewBox="0 0 140 26" preserveAspectRatio="none" aria-hidden="true">
            <polyline points={sparkPoints(21, t, 28, 42, 42)} className="net-area is-down" />
            <polyline points={sparkPoints(29, t, 28, 22, 26)} className="net-area is-up" />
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

      <div className="status-panels">
        <div className="status-box">
          <div className="bar-line">
            <span>ARC OUTPUT</span>
            <strong>{power}%</strong>
          </div>
          <div className="hud-bar">
            <i style={{ width: `${power}%` }} />
          </div>
          <div className="bar-line">
            <span>THERMAL LOAD</span>
            <strong>{thermal}%</strong>
          </div>
          <div className="hud-bar is-warm">
            <i style={{ width: `${thermal}%` }} />
          </div>
        </div>
        <div className="bin-box">
          <Trash2 size={14} />
          <div>
            <span>RECYCLE BIN</span>
            <strong>{media?.playing ? 'AUDIO ACTIVE' : 'STANDBY'}</strong>
          </div>
          <Activity size={13} className="bin-pulse" />
        </div>
        <div className="net-reads status-foot">
          <span>
            <Wifi size={10} /> NODE <strong>{online ? '0x7F' : 'OFFLINE'}</strong>
          </span>
          <span>
            FEED <strong>{String(health?.platform || 'local').toUpperCase()}</strong>
          </span>
        </div>
      </div>
    </section>
  );
}
