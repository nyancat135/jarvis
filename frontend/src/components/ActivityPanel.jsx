import { useMemo } from 'react';
import {
  Activity,
  AlertTriangle,
  AppWindow,
  Brain,
  Clipboard,
  FolderSearch,
  Mail,
  Monitor,
  RefreshCw,
  ShieldAlert,
  Sparkles,
  Terminal,
  Volume2,
  X,
} from 'lucide-react';

const TYPE_META = {
  app: { icon: AppWindow },
  email: { icon: Mail },
  system: { icon: Monitor },
  shell: { icon: Terminal },
  files: { icon: FolderSearch },
  clipboard: { icon: Clipboard },
  memory: { icon: Brain },
  voice: { icon: Volume2 },
  safety: { icon: ShieldAlert },
  assistant: { icon: Sparkles },
  error: { icon: AlertTriangle },
};

function formatTime(iso) {
  try {
    return new Date(iso).toLocaleTimeString('en-US', { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false });
  } catch {
    return '';
  }
}

export default function ActivityPanel({ activities, health, voiceChannel, onRescan, onClose, scanning, onOpenSettings }) {
  const stats = useMemo(() => {
    const apps = health?.apps?.indexed ?? 0;
    const emailOk = !!health?.email?.configured;
    const memory = health?.memory?.count ?? 0;
    const ttsOn = health?.tts?.enabled !== false;
    const ttsReady = !!health?.tts?.configured;
    const usingBrowser = ttsOn && voiceChannel === 'browser';
    const voiceValue = !ttsOn ? 'Muted' : usingBrowser ? 'Browser voice' : ttsReady ? 'Fish Audio' : 'Fallback';
    return [
      { label: 'Apps indexed', value: apps, tone: 'cyan', hint: 'Auto-scanned locally' },
      { label: 'Mailbox', value: emailOk ? 'Linked' : 'Not linked', tone: emailOk ? 'ok' : 'dim', small: true },
      { label: 'Voice engine', value: voiceValue, tone: ttsOn && ttsReady && !usingBrowser ? 'ok' : 'amber', small: true },
      { label: 'Memory', value: `${memory} note${memory === 1 ? '' : 's'}`, tone: 'cyan', small: true },
    ];
  }, [health, voiceChannel]);

  return (
    <aside id="statusPanel" className="hud-panel panel-right status-drawer" aria-label="Activity feed">
      <div className="panel-head">
        <div className="panel-title">
          <Activity size={13} strokeWidth={1.8} />
          <span>Activity Feed</span>
          <span className="live-tag">LIVE</span>
        </div>
        <div className="panel-head-actions">
          <button
            type="button"
            className="icon-ghost"
            onClick={onRescan}
            disabled={scanning}
            title="Rescan apps and games"
            aria-label="Rescan apps and games"
          >
            <RefreshCw size={13} className={scanning ? 'spin' : ''} />
          </button>
          <button type="button" className="icon-ghost" onClick={onClose} title="Close activity feed" aria-label="Close activity feed">
            <X size={14} />
          </button>
        </div>
      </div>
      <div className="panel-rule" />

      <div className="stats-grid">
        {stats.map((stat) => (
          <button
            type="button"
            key={stat.label}
            className={`stat-card tone-${stat.tone}`}
            onClick={onOpenSettings}
            title="Open settings"
          >
            <span className="stat-label">{stat.label}</span>
            <span className={`stat-value ${stat.small ? 'is-small' : ''}`}>{stat.value}</span>
          </button>
        ))}
      </div>

      <div className="feed-section-label">
        <span>Action stream</span>
        <span className="feed-count">{activities.length}</span>
      </div>

      <div className="feed-list">
        {activities.length === 0 && (
          <div className="empty-feed">
            <div className="empty-ring" />
            <p>No actions yet.</p>
            <span>Apps launched, emails drafted, and tools executed will appear here in real time.</span>
          </div>
        )}
        {activities.map((item) => {
          const meta = TYPE_META[item.type] || TYPE_META.system;
          const Icon = meta.icon;
          const image = item.meta?.imageUrl;
          return (
            <article key={item.id} className={`feed-item status-${item.status} type-${item.type}`}>
              <div className="feed-icon">
                <Icon size={13} strokeWidth={1.8} />
              </div>
              <div className="feed-body">
                <div className="feed-title-row">
                  <h4>{item.title}</h4>
                  <time>{formatTime(item.created_at)}</time>
                </div>
                {item.detail && <p className="feed-detail">{item.detail}</p>}
                {image && (
                  <a className="feed-thumb" href={image} target="_blank" rel="noreferrer" title="Open screenshot">
                    <img src={image} alt={item.title} loading="lazy" />
                  </a>
                )}
              </div>
            </article>
          );
        })}
      </div>
    </aside>
  );
}
