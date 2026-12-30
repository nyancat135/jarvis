import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  CornerDownLeft,
  Cpu,
  Loader2,
  PanelLeft,
  PanelRight,
  Power,
  Radio,
  RefreshCw,
  Settings,
  ShieldAlert,
  Volume2,
  VolumeX,
  Wifi,
  WifiOff,
  X,
} from 'lucide-react';
import { api, loadMailto, wsUrl } from './api.js';
import { useHudAudio } from './hooks/useHudAudio.js';
import { useVoice } from './hooks/useVoice.js';
import { useDesktopVoice } from './hooks/useDesktopVoice.js';
import Orb from './components/Orb.jsx';
import LogPanel from './components/LogPanel.jsx';
import ActivityPanel from './components/ActivityPanel.jsx';
import Composer from './components/Composer.jsx';
import SettingsPanel from './components/SettingsPanel.jsx';
import { DiagnosticsPanel, GpuRack, DiagnosticStrip } from './components/StarkPanels.jsx';

// Set by the Electron preload script. Normal browsers do not have it.
const DESKTOP_BRIDGE = typeof window !== 'undefined' ? window.jarvisDesktop || null : null;

const QUICK_COMMANDS = [
  { label: "What's playing?", command: "What's playing?", title: 'Show the current track' },
  { label: 'Skip track', command: 'Skip', title: 'Send the next-track media key' },
  { label: 'Pause music', command: 'Pause music', title: 'Pause the current track' },
  { label: 'Check inbox', command: 'Check my inbox', title: 'Read recent email' },
  { label: 'Take screenshot', command: 'Take a screenshot', title: 'Capture the current screen' },
  { label: 'What time is it?', command: 'What time is it?', title: 'Ask a quick question' },
];

function timeGreeting() {
  const hour = new Date().getHours();
  if (hour < 5) return 'Good evening';
  if (hour < 12) return 'Good morning';
  if (hour < 18) return 'Good afternoon';
  return 'Good evening';
}

function greetingMessage() {
  return {
    id: 'greeting',
    role: 'assistant',
    content: `${timeGreeting()}, sir. All systems are online. How may I help?`,
    steps: [],
    greeting: true,
    created_at: new Date().toISOString(),
  };
}

function formatClock(date) {
  const hh = String(date.getHours()).padStart(2, '0');
  const mm = String(date.getMinutes()).padStart(2, '0');
  const ss = String(date.getSeconds()).padStart(2, '0');
  return { time: `${hh}:${mm}`, seconds: ss };
}

function formatDate(date) {
  return date
    .toLocaleDateString('en-GB', { day: '2-digit', month: 'short', year: 'numeric' })
    .replace(/,/g, '')
    .toUpperCase();
}

function formatDuration(totalSeconds) {
  const s = Math.max(0, Math.floor(totalSeconds));
  const h = String(Math.floor(s / 3600)).padStart(2, '0');
  const m = String(Math.floor((s % 3600) / 60)).padStart(2, '0');
  const sec = String(s % 60).padStart(2, '0');
  return `${h}:${m}:${sec}`;
}

function ReactorMark({ size = 38 }) {
  return (
    <svg className="reactor-mark" width={size} height={size} viewBox="0 0 64 64" fill="none" aria-hidden="true">
      <defs>
        <radialGradient id="reactorCore" cx="50%" cy="50%" r="50%">
          <stop offset="0%" stopColor="#ffffff" />
          <stop offset="38%" stopColor="#8ff4ff" />
          <stop offset="100%" stopColor="#22c7e8" stopOpacity="0.15" />
        </radialGradient>
      </defs>
      <path d="M32 3 56 17v30L32 61 8 47V17L32 3Z" stroke="rgba(105,232,255,0.5)" strokeWidth="1.2" fill="rgba(6,20,32,0.65)" />
      <path d="M32 9 51 20v24L32 55 13 44V20L32 9Z" stroke="rgba(105,232,255,0.28)" strokeWidth="1" strokeDasharray="3 4" />
      <circle cx="32" cy="32" r="13" stroke="rgba(105,232,255,0.5)" strokeWidth="1.3" />
      <circle cx="32" cy="32" r="9.5" stroke="rgba(255,180,84,0.8)" strokeWidth="1.6" strokeDasharray="22 12" strokeLinecap="round" />
      <circle cx="32" cy="32" r="5.5" fill="url(#reactorCore)" />
      <circle cx="32" cy="32" r="2" fill="#ffffff" />
      <path d="M32 18v4M32 42v4M18 32h4M42 32h4" stroke="rgba(140,240,255,0.65)" strokeWidth="1.2" strokeLinecap="round" />
    </svg>
  );
}

export default function App() {
  const [booting, setBooting] = useState(true);
  const [loadError, setLoadError] = useState(null);
  const [health, setHealth] = useState(null);
  const [settings, setSettings] = useState(null);
  const [messages, setMessages] = useState([]);
  const [activities, setActivities] = useState([]);
  const [pendingActions, setPendingActions] = useState([]);
  const [wsConnected, setWsConnected] = useState(false);

  const [orbState, setOrbState] = useState('idle');
  const [interim, setInterim] = useState('');
  const [voiceChannel, setVoiceChannel] = useState(null);
  const [voiceIssue, setVoiceIssue] = useState('');
  const [ttsBusy, setTtsBusy] = useState(false);
  const [input, setInput] = useState('');
  const [toast, setToast] = useState(null);
  const [clock, setClock] = useState(() => new Date());
  const [media, setMedia] = useState({ supported: true, active: false, playing: false });
  const [mediaBusy, setMediaBusy] = useState(false);
  const [sessionStart] = useState(() => Date.now());

  const [leftOpen, setLeftOpen] = useState(false);
  const [rightOpen, setRightOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [scanning, setScanning] = useState(false);
  const [clearing, setClearing] = useState(false);
  const [actionBusy, setActionBusy] = useState(null);

  const settingsRef = useRef(null);
  settingsRef.current = settings;
  const pendingRef = useRef([]);
  pendingRef.current = pendingActions;
  const busyRef = useRef(false);
  const commandSeqRef = useRef(0);
  const toastTimerRef = useRef(null);
  const refreshTimerRef = useRef(null);

  useEffect(() => {
    const fit = () => {
      const stage = document.querySelector('.hud-stage');
      if (!stage) return;
      const wide = window.innerWidth > 1100;
      if (wide) {
        stage.style.setProperty('--stage-k', String(Math.min(window.innerWidth / 1600, window.innerHeight / 900)));
      } else {
        stage.style.removeProperty('--stage-k');
      }
      const panel = document.querySelector('.ref-suit');
      const scale = panel?.querySelector('.suit-scale');
      if (!panel || !scale) return;
      if (wide) {
        panel.style.height = '';
        scale.style.transform = '';
      } else {
        const k = (panel.clientWidth || 365) / 400;
        scale.style.transform = `scale(${k})`;
        panel.style.height = `${Math.round(594 * k)}px`;
      }
    };
    fit();
    window.addEventListener('resize', fit);
    window.addEventListener('orientationchange', fit);
    return () => {
      window.removeEventListener('resize', fit);
      window.removeEventListener('orientationchange', fit);
    };
  }, [booting, health]);

  const pushToast = useCallback((text, tone = 'info') => {
    setToast({ id: Date.now() + Math.random(), text, tone });
    if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    toastTimerRef.current = setTimeout(() => setToast(null), 4400);
  }, []);

  /* ── Audio & voice output ─────────────────────────────────────────────── */
  // Wake-word listening pauses while Jarvis speaks so he does not trigger on
  // his own voice. Push-to-talk and the orb still work for barge-in.
  const reportPlayback = useCallback((active) => {
    fetch('/api/voice/playback', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ active }),
    }).catch(() => {});
  }, []);
  const handleAudioStart = useCallback((provider) => {
    setVoiceIssue('');
    setOrbState('speaking');
    setVoiceChannel(provider === 'fish' ? 'fish' : provider === 'local' ? 'local' : 'browser');
    reportPlayback(true);
  }, [reportPlayback]);
  const handleAudioEnd = useCallback(() => {
    setOrbState((prev) => (prev === 'speaking' ? 'idle' : prev));
    reportPlayback(false);
  }, [reportPlayback]);
  const handleAudioFallback = useCallback(
    (reason) => {
      setVoiceChannel('browser');
      pushToast(reason || 'Using the browser voice.', 'warn');
    },
    [pushToast]
  );
  const handleAudioError = useCallback(
    (message) => {
      const text = message || 'Voice playback failed.';
      setVoiceIssue(text);
      setOrbState((prev) => (prev === 'speaking' ? 'idle' : prev));
      pushToast(text, 'error');
    },
    [pushToast]
  );

  const audio = useHudAudio({
    onSpeakingStart: handleAudioStart,
    onSpeakingEnd: handleAudioEnd,
    onFallback: handleAudioFallback,
    onError: handleAudioError,
  });

  useEffect(() => {
    if (audio.unlocked) return undefined;
    const unlock = () => {
      audio.unlock().catch(() => {});
    };
    window.addEventListener('pointerdown', unlock);
    window.addEventListener('keydown', unlock);
    return () => {
      window.removeEventListener('pointerdown', unlock);
      window.removeEventListener('keydown', unlock);
    };
  }, [audio.unlocked, audio.unlock]);

  /* ── State helpers ────────────────────────────────────────────────────── */
  const upsertMessage = useCallback((message) => {
    if (!message) return;
    setMessages((prev) => {
      const id = String(message.id);
      const index = prev.findIndex((item) => String(item.id) === id);
      if (index >= 0) {
        const next = [...prev];
        next[index] = { ...next[index], ...message };
        return next;
      }
      return [...prev, message];
    });
  }, []);

  const upsertActivity = useCallback((activity) => {
    if (!activity) return;
    setActivities((prev) => {
      if (prev.some((item) => item.id === activity.id)) return prev;
      return [activity, ...prev].slice(0, 80);
    });
  }, []);

  const refreshHealth = useCallback(async () => {
    try {
      const data = await api.health();
      setHealth(data);
      return data;
    } catch {
      return null;
    }
  }, []);

  const refreshMedia = useCallback(async () => {
    try {
      const data = await api.media();
      if (data && typeof data === 'object') setMedia(data);
      return data;
    } catch {
      return null;
    }
  }, []);

  const handleMediaControl = useCallback(
    async (action) => {
      if (mediaBusy) return;
      setMediaBusy(true);
      try {
        const data = await api.mediaControl(action);
        if (data?.status && typeof data.status === 'object') setMedia(data.status);
        if (data?.speech) pushToast(data.speech, data.ok === false ? 'warn' : 'info');
      } catch (error) {
        pushToast(error.message || 'Could not control the music, sir.', 'warn');
      } finally {
        setMediaBusy(false);
        setTimeout(() => { refreshMedia(); }, 700);
      }
    },
    [mediaBusy, pushToast, refreshMedia]
  );

  useEffect(() => {
    if (!health) return undefined;
    refreshMedia();
    const timer = setInterval(refreshMedia, 2600);
    const onVisible = () => {
      if (document.visibilityState === 'visible') refreshMedia();
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisible);
    };
  }, [health, refreshMedia]);

  const loadBootstrap = useCallback(async () => {
    setBooting(true);
    setLoadError(null);
    try {
      const data = await api.bootstrap();
      setHealth(data.health);
      setSettings(data.settings);
      setMessages([greetingMessage(), ...(data.messages || [])]);
      setActivities(data.activities || []);
      setPendingActions(data.pendingActions || []);
    } catch (error) {
      setLoadError(error.message || 'Could not reach the local backend.');
    } finally {
      setBooting(false);
    }
  }, []);

  useEffect(() => {
    loadBootstrap();
  }, [loadBootstrap]);

  useEffect(() => {
    const timer = setInterval(() => setClock(new Date()), 1000);
    return () => clearInterval(timer);
  }, []);

  /* ── WebSocket live feed ──────────────────────────────────────────────── */
  useEffect(() => {
    let socket = null;
    let disposed = false;
    let retryTimer = null;
    let attempts = 0;

    const connect = () => {
      if (disposed) return;
      try {
        socket = new WebSocket(wsUrl());
      } catch {
        scheduleRetry();
        return;
      }
      socket.onopen = () => {
        attempts = 0;
        setWsConnected(true);
        api.health().then(setHealth).catch(() => {});
      };
      socket.onmessage = (event) => {
        let payload;
        try {
          payload = JSON.parse(event.data);
        } catch {
          return;
        }
        switch (payload.type) {
          case 'activity':
            upsertActivity(payload.activity);
            break;
          case 'message':
            upsertMessage(payload.message);
            break;
          case 'pending':
            if (payload.action) {
              setPendingActions((prev) => [payload.action, ...prev.filter((item) => item.id !== payload.action.id)]);
            }
            break;
          case 'pending_resolved':
            setPendingActions((prev) => prev.filter((item) => item.id !== payload.id));
            break;
          case 'history_cleared':
            setMessages([greetingMessage()]);
            break;
          case 'settings_changed':
          case 'gmail_status':
            if (!refreshTimerRef.current) {
              refreshTimerRef.current = setTimeout(() => {
                refreshTimerRef.current = null;
                refreshHealth();
              }, 250);
            }
            break;
          case 'voice_status':
            if (!refreshTimerRef.current) {
              refreshTimerRef.current = setTimeout(() => {
                refreshTimerRef.current = null;
                refreshHealth();
              }, 350);
            }
            break;
          default:
            break;
        }
      };
      socket.onclose = () => {
        setWsConnected(false);
        if (!disposed) scheduleRetry();
      };
      socket.onerror = () => {
        try {
          socket.close();
        } catch {
          // Ignore.
        }
      };
    };

    const scheduleRetry = () => {
      if (retryTimer) clearTimeout(retryTimer);
      attempts += 1;
      retryTimer = setTimeout(connect, Math.min(5000, 700 * attempts));
    };

    connect();
    return () => {
      disposed = true;
      if (retryTimer) clearTimeout(retryTimer);
      if (refreshTimerRef.current) {
        clearTimeout(refreshTimerRef.current);
        refreshTimerRef.current = null;
      }
      try {
        socket?.close();
      } catch {
        // Ignore.
      }
    };
  }, [refreshHealth, upsertActivity, upsertMessage]);

  useEffect(() => () => {
    if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    if (refreshTimerRef.current) clearTimeout(refreshTimerRef.current);
  }, []);

  /* ── Command execution ────────────────────────────────────────────────── */
  const handleCommand = useCallback(
    async (rawText, source = 'text') => {
      const text = String(rawText || '').trim();
      if (!text) return;
      if (busyRef.current) {
        pushToast('Still working on the previous request, sir.', 'info');
        return;
      }
      busyRef.current = true;
      const seq = commandSeqRef.current + 1;
      commandSeqRef.current = seq;
      audio.stopSpeaking();
      setVoiceIssue('');
      setInput('');
      setInterim('');
      setOrbState('thinking');

      let reply = null;
      try {
        const data = await api.chat(text, source);
        if (seq !== commandSeqRef.current) return;
        upsertMessage(data.userMessage);
        upsertMessage(data.message);
        if (Array.isArray(data.pendingActions)) setPendingActions(data.pendingActions);
        else if (data.pendingAction) {
          setPendingActions((prev) => [data.pendingAction, ...prev.filter((item) => item.id !== data.pendingAction.id)]);
        }
        if (data.warning) pushToast(data.warning, 'warn');
        if (data.mailtoUrl) loadMailto(data.mailtoUrl);
        refreshHealth();
        setTimeout(() => { refreshMedia(); }, 650);
        reply = data.message;
      } catch (error) {
        if (seq === commandSeqRef.current) {
          pushToast(error.message || 'The command failed.', 'error');
          setOrbState('idle');
        }
        return;
      } finally {
        busyRef.current = false;
      }

      if (!reply) return;
      const ttsEnabled = settingsRef.current?.ttsEnabled !== false;
      if (ttsEnabled && reply.content) {
        try {
          const provider = await audio.speak(reply.content, { messageId: reply.id });
          if (seq !== commandSeqRef.current) return;
          if (provider === 'browser') setVoiceChannel('browser');
          else if (provider === 'fish') setVoiceChannel('fish');
          else if (provider === 'local') setVoiceChannel('local');
          if (provider === null || provider === 'none' || provider === 'blocked') {
            setOrbState((prev) => (prev === 'thinking' ? 'idle' : prev));
          }
        } catch {
          if (seq === commandSeqRef.current) setOrbState((prev) => (prev === 'thinking' ? 'idle' : prev));
        }
      } else if (seq === commandSeqRef.current) {
        setOrbState((prev) => (prev === 'thinking' ? 'idle' : prev));
      }
    },
    [audio, pushToast, refreshHealth, refreshMedia, upsertMessage]
  );

  const handleSubmitInput = useCallback(
    (value) => {
      audio.unlock().catch(() => {});
      handleCommand(value, 'text');
    },
    [audio, handleCommand]
  );

  const handleQuick = useCallback(
    (command) => {
      audio.unlock().catch(() => {});
      handleCommand(command, 'quick');
    },
    [audio, handleCommand]
  );

  /* ── Voice input (wake word + push-to-talk + barge-in) ────────────────── */
  const handleBargeIn = useCallback(() => {
    audio.stopSpeaking();
    setOrbState((prev) => (prev === 'speaking' ? 'idle' : prev));
  }, [audio]);

  const handleFinalCommand = useCallback(
    (text) => {
      handleCommand(text, 'voice');
    },
    [handleCommand]
  );

  const handleInterim = useCallback((text) => {
    setInterim(text || '');
  }, []);

  const handleListeningChange = useCallback((isListening) => {
    setInterim('');
    if (isListening) setOrbState('listening');
    else setOrbState((prev) => (prev === 'listening' ? 'idle' : prev));
  }, []);

  const handleVoiceFatal = useCallback(
    async (message) => {
      pushToast(message, 'error');
      const current = settingsRef.current;
      if (current?.wakeEnabled) {
        try {
          const updated = await api.updateSettings({ wakeEnabled: false });
          setSettings(updated);
          settingsRef.current = updated;
        } catch {
          // Ignore; the hook already stopped the engine.
        }
      }
    },
    [pushToast]
  );

  const handleVoiceError = useCallback(
    (message) => {
      pushToast(message, 'warn');
    },
    [pushToast]
  );

  // In the desktop app the backend does local speech-to-text (works while the
  // HUD is hidden or unfocused). Normal browsers keep the Web Speech API.
  const voiceHandlers = {
    onCommand: handleFinalCommand,
    onInterim: handleInterim,
    onListeningChange: handleListeningChange,
    onBargeIn: handleBargeIn,
    onFatalError: handleVoiceFatal,
    onError: handleVoiceError,
  };
  const browserVoice = useVoice({
    ...voiceHandlers,
    enabled: !DESKTOP_BRIDGE,
    wakeWord: settings?.wakeWord || 'Jarvis',
    wakeArmed: !DESKTOP_BRIDGE && !!settings?.wakeEnabled,
    pttHotkey: settings?.pttHotkey || 'Ctrl+Shift+Space',
  });
  const desktopVoice = useDesktopVoice({
    ...voiceHandlers,
    enabled: !!DESKTOP_BRIDGE,
  });
  const voice = DESKTOP_BRIDGE ? desktopVoice : browserVoice;

  const toggleWake = useCallback(async () => {
    if (!voice.supported) {
      pushToast('Voice input needs Chrome or Edge. You can still type commands.', 'warn');
      return;
    }
    const current = !!settingsRef.current?.wakeEnabled;
    audio.unlock().catch(() => {});
    try {
      const updated = await api.updateSettings({ wakeEnabled: !current });
      setSettings(updated);
      settingsRef.current = updated;
      pushToast(
        !current
          ? `Wake word armed. Say "${updated.wakeWord}" followed by a command.`
          : 'Wake word disarmed.',
        !current ? 'ok' : 'info'
      );
    } catch (error) {
      pushToast(error.message || 'Could not update the wake word setting.', 'error');
    }
  }, [audio, pushToast, voice.supported]);

  const handleToggleMic = useCallback(() => {
    audio.unlock().catch(() => {});
    if (orbState === 'speaking') handleBargeIn();
    voice.toggleSingle();
  }, [audio, handleBargeIn, orbState, voice]);

  const handleToggleTts = useCallback(async () => {
    if (ttsBusy) return;
    const current = settingsRef.current?.ttsEnabled !== false;
    const next = !current;
    setTtsBusy(true);
    audio.unlock().catch(() => {});
    try {
      const updated = await api.updateSettings({ ttsEnabled: next });
      setSettings(updated);
      settingsRef.current = updated;
      setVoiceIssue('');
      if (!next) {
        audio.stopSpeaking();
        setOrbState((prev) => (prev === 'speaking' ? 'idle' : prev));
        pushToast('Spoken replies are off, sir.', 'info');
      } else {
        setVoiceChannel(null);
        pushToast('Spoken replies are on, sir.', 'ok');
        try {
          const provider = await audio.speak('Spoken replies are on, sir.');
          if (provider === 'fish') setVoiceChannel('fish');
          else if (provider === 'local') setVoiceChannel('local');
          else if (provider === 'browser') setVoiceChannel('browser');
        } catch {
          // The voice pipeline reports its own errors.
        }
      }
    } catch (error) {
      pushToast(error.message || 'Could not update spoken replies.', 'error');
    } finally {
      setTtsBusy(false);
    }
  }, [audio, pushToast, ttsBusy]);

  const handleVoiceNoteClick = useCallback(() => {
    const ttsOnNow = settingsRef.current?.ttsEnabled !== false;
    if (!ttsOnNow) {
      handleToggleTts();
      return;
    }
    setVoiceIssue('');
    let last = null;
    for (let i = messages.length - 1; i >= 0; i -= 1) {
      const item = messages[i];
      if (item.role === 'assistant' && !item.greeting && item.content) {
        last = item;
        break;
      }
    }
    if (!last) return;
    audio.unlock().catch(() => {});
    audio.speak(last.content, { messageId: last.id }).then((provider) => {
      if (provider === 'browser') setVoiceChannel('browser');
      else if (provider === 'fish') setVoiceChannel('fish');
      else if (provider === 'local') setVoiceChannel('local');
    }).catch(() => {});
  }, [audio, handleToggleTts, messages]);

  /* ── Confirmations ────────────────────────────────────────────────────── */
  const handleConfirm = useCallback(async () => {
    const action = pendingRef.current[0];
    if (!action || actionBusy) return;
    setActionBusy(action.id);
    const seq = commandSeqRef.current + 1;
    commandSeqRef.current = seq;
    audio.stopSpeaking();
    try {
      const data = await api.confirmAction(action.id);
      if (Array.isArray(data.pendingActions)) setPendingActions(data.pendingActions);
      if (data.message) upsertMessage(data.message);
      if (data.mailtoUrl) loadMailto(data.mailtoUrl);
      refreshHealth();
      if (!data.ok) {
        pushToast(data.error || data.speech || 'The action could not be completed.', 'error');
        return;
      }
      if (data.message?.content && settingsRef.current?.ttsEnabled !== false) {
        const provider = await audio.speak(data.message.content, { messageId: data.message.id });
        if (seq === commandSeqRef.current) {
          if (provider === 'browser') setVoiceChannel('browser');
          else if (provider === 'fish') setVoiceChannel('fish');
          else if (provider === 'local') setVoiceChannel('local');
        }
      }
    } catch (error) {
      pushToast(error.message || 'The confirmation failed.', 'error');
    } finally {
      setActionBusy(null);
    }
  }, [actionBusy, audio, pushToast, refreshHealth, upsertMessage]);

  const handleCancel = useCallback(async () => {
    const action = pendingRef.current[0];
    if (!action || actionBusy) return;
    setActionBusy(action.id);
    try {
      const data = await api.cancelAction(action.id);
      if (Array.isArray(data.pendingActions)) setPendingActions(data.pendingActions);
      if (data.message) upsertMessage(data.message);
      refreshHealth();
    } catch (error) {
      pushToast(error.message || 'Could not cancel the action.', 'error');
    } finally {
      setActionBusy(null);
    }
  }, [actionBusy, pushToast, refreshHealth, upsertMessage]);

  /* ── Other actions ────────────────────────────────────────────────────── */
  const handleClear = useCallback(async () => {
    setClearing(true);
    try {
      await api.clearHistory();
      setMessages([greetingMessage()]);
    } catch (error) {
      pushToast(error.message || 'Could not clear the command log.', 'error');
    } finally {
      setClearing(false);
    }
  }, [pushToast]);

  const handleSettingsSaved = useCallback(
    (updated) => {
      setSettings(updated);
      settingsRef.current = updated;
      setVoiceChannel(null);
      setVoiceIssue('');
      if (updated?.ttsEnabled === false) {
        audio.stopSpeaking();
        setOrbState((prev) => (prev === 'speaking' ? 'idle' : prev));
      }
      DESKTOP_BRIDGE?.settingsChanged?.(updated);
      refreshHealth();
    },
    [audio, refreshHealth]
  );

  const handleRescan = useCallback(async () => {
    setScanning(true);
    try {
      const data = await api.scanApps();
      const count = data.count ?? data.apps?.length ?? 0;
      setHealth((prev) =>
        prev
          ? {
              ...prev,
              apps: {
                indexed: count,
                lastScan: data.lastScan || prev.apps.lastScan,
                scanning: false,
                lastError: data.lastError || null,
              },
            }
          : prev
      );
      if (data.ok === false) pushToast(data.error || 'The app scan ran into a problem.', 'warn');
      else pushToast(`App index refreshed. ${count} apps and games available.`, 'ok');
      refreshHealth();
      return data;
    } catch (error) {
      pushToast(error.message || 'The app scan failed.', 'error');
      throw error;
    } finally {
      setScanning(false);
    }
  }, [pushToast, refreshHealth]);

  const handleTestVoice = useCallback(
    (text) => {
      audio.unlock().catch(() => {});
      if (settingsRef.current?.ttsEnabled === false) {
        pushToast('Voice replies are turned off in Settings.', 'info');
        return;
      }
      audio.speak(text);
    },
    [audio, pushToast]
  );

  const toggleLeft = () => {
    setLeftOpen((prev) => {
      const next = !prev;
      if (next && window.innerWidth <= 1100) setRightOpen(false);
      return next;
    });
  };
  const toggleRight = () => {
    setRightOpen((prev) => {
      const next = !prev;
      if (next && window.innerWidth <= 1100) setLeftOpen(false);
      return next;
    });
  };

  const { time: clockTime, seconds: clockSeconds } = useMemo(() => formatClock(clock), [clock]);
  const lastAssistant = useMemo(() => {
    for (let i = messages.length - 1; i >= 0; i -= 1) {
      if (messages[i].role === 'assistant' && !messages[i].greeting) return messages[i];
    }
    return null;
  }, [messages]);

  if (booting) {
    return (
      <div className="boot-screen">
        <div className="boot-grid" />
        <div className="boot-core">
          <ReactorMark size={74} />
          <span className="eyebrow">Stark Industries · Local Node</span>
          <h1>J.A.R.V.I.S.</h1>
          <p>Initializing local core</p>
          <div className="boot-bar"><span /></div>
          <div className="boot-meta">
            <span>SQLITE MEMORY</span>
            <span>FISH AUDIO STREAM</span>
            <span>LOCAL TOOLS</span>
          </div>
        </div>
      </div>
    );
  }

  if (!health) {
    return (
      <div className="boot-screen">
        <div className="boot-grid" />
        <div className="boot-core offline-core">
          <ReactorMark size={70} />
          <span className="eyebrow">Connection Lost</span>
          <h1>Core Offline</h1>
          <p>{loadError || 'The local backend is not reachable.'}</p>
          <button type="button" className="btn primary" onClick={loadBootstrap}>
            <RefreshCw size={14} /> Retry connection
          </button>
          <div className="boot-meta">
            <span>Run "npm run dev" in the project folder</span>
          </div>
        </div>
      </div>
    );
  }

  const assistantTitle = settings?.assistantTitle || 'sir';
  const wakeArmed = !!settings?.wakeEnabled;
  const wakeActive = wakeArmed && voice.engineActive;
  const stateLabel = voice.listening || orbState === 'listening'
    ? 'Listening'
    : orbState === 'thinking'
      ? 'Processing'
      : orbState === 'speaking'
        ? 'Speaking'
        : wakeActive
          ? 'System online · Wake armed'
          : 'System online';
  const stateClass = orbState === 'thinking' ? 'is-thinking' : orbState === 'speaking' ? 'is-speaking' : orbState === 'listening' || voice.listening ? 'is-listening' : 'is-idle';

  let caption;
  if (voice.listening || orbState === 'listening') {
    caption = interim || 'Listening, sir…';
  } else if (orbState === 'thinking') {
    caption = 'Working on it, sir…';
  } else if (lastAssistant && orbState === 'speaking') {
    caption = lastAssistant.content;
  } else if (lastAssistant) {
    caption = lastAssistant.content;
  } else {
    caption = 'Awaiting your command, sir.';
  }

  const ttsOn = settings?.ttsEnabled !== false;
  const ttsChip = !ttsOn
    ? { label: 'Voice off', tone: 'dim', icon: VolumeX, title: 'Spoken replies are turned off.' }
    : voiceChannel === 'local'
      ? { label: 'System voice', tone: 'cyan', icon: Volume2, title: 'Spoken replies use the installed system voice on this PC.' }
      : voiceChannel === 'browser'
        ? { label: 'Browser voice', tone: 'amber', icon: Volume2, title: 'Fish Audio was unavailable. Browser speech fallback is active.' }
        : health.tts?.configured
          ? { label: 'Fish Audio', tone: 'cyan', icon: Volume2, title: `Fish Audio streaming · ${health.tts.model}` }
          : { label: 'Voice fallback', tone: 'amber', icon: Volume2, title: 'Add a Fish Audio key in Settings to stream natural voice. The browser or system voice is used.' };
  const TtsIcon = ttsChip.icon;
  const voiceNote = !ttsOn
    ? { text: 'Voice replies are off. Tap the speaker button to turn them on.', tone: 'is-off' }
    : orbState === 'speaking'
      ? { text: 'Speaking…', tone: 'is-speaking' }
      : voiceIssue
        ? { text: voiceIssue, tone: 'is-error' }
        : null;

  const activeAction = pendingActions[0] || null;
  const confirmLabel = activeAction?.type === 'send_email' ? 'Send email' : activeAction?.type === 'run_shell' ? 'Run command' : 'Confirm';
  const actionHeading =
    activeAction?.type === 'send_email'
      ? 'Awaiting confirmation · Email'
      : activeAction?.type === 'run_shell'
        ? 'Awaiting confirmation · Destructive command'
        : 'Awaiting confirmation';
  const pttHotkeyDisplay = (settings?.pttHotkey || 'Ctrl+Shift+Space').replace(/\+/g, ' + ').toUpperCase();
  const placeholder =
    orbState === 'thinking'
      ? 'Processing your request, sir...'
      : voice.listening
        ? 'Listening, sir...'
        : wakeActive
          ? `Say "${settings?.wakeWord || 'Jarvis'}" or type a command...`
          : 'Type a command, sir...';
  const sessionSeconds = (clock.getTime() - sessionStart) / 1000;
  const llmLabel = (health.llm?.provider || 'offline').toUpperCase();
  const greetingLine = `${timeGreeting()}, ${assistantTitle}`.toUpperCase();


  return (
    <div className="app ref-app">
      <div className="hud-stage">
      <div className="ambient" aria-hidden="true">
        <div className="ambient-glow glow-cyan" />
        <div className="ambient-glow glow-amber" />
        <div className="ambient-grid" />
        <div className="ambient-scan" />
        <div className="frame-corner tl" />
        <div className="frame-corner tr" />
        <div className="frame-corner bl" />
        <div className="frame-corner br" />
      </div>
      <svg className="chrome-arcs" viewBox="0 0 1600 900" preserveAspectRatio="none" aria-hidden="true">
        <defs>
          <linearGradient id="bezelBody" x1="0" y1="0" x2="1" y2="0">
            <stop offset="0" stopColor="#05070a" />
            <stop offset="0.45" stopColor="#151b22" />
            <stop offset="0.72" stopColor="#090c10" />
            <stop offset="1" stopColor="#020304" />
          </linearGradient>
          <linearGradient id="bezelEdge" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#aab6c2" stopOpacity="0" />
            <stop offset="0.16" stopColor="#98a5b1" stopOpacity="0.55" />
            <stop offset="0.5" stopColor="#e1e9ef" stopOpacity="0.75" />
            <stop offset="0.84" stopColor="#8b98a4" stopOpacity="0.5" />
            <stop offset="1" stopColor="#8b98a4" stopOpacity="0" />
          </linearGradient>
          <linearGradient id="bezelBare" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#161c23" stopOpacity="0" />
            <stop offset="0.2" stopColor="#3a444f" stopOpacity="0.9" />
            <stop offset="0.5" stopColor="#566370" stopOpacity="0.95" />
            <stop offset="0.8" stopColor="#39434d" stopOpacity="0.85" />
            <stop offset="1" stopColor="#161c23" stopOpacity="0" />
          </linearGradient>
        </defs>
        <path d="M96 -30 C 44 120, 18 300, 20 450 C 18 600, 44 780, 96 930" fill="none" stroke="url(#bezelBody)" strokeWidth="46" />
        <path d="M118 -30 C 66 122, 40 300, 42 450 C 40 600, 66 778, 118 930" fill="none" stroke="url(#bezelEdge)" strokeWidth="1.8" />
        <path d="M144 -30 C 94 124, 68 302, 70 450 C 68 598, 94 776, 144 930" fill="none" stroke="url(#bezelBare)" strokeWidth="2.4" />
        <path d="M170 -30 C 122 126, 98 304, 100 450 C 98 596, 122 774, 170 930" fill="none" stroke="rgba(120,150,182,0.28)" strokeWidth="1" />
        <path d="M1504 -30 C 1556 120, 1582 300, 1580 450 C 1582 600, 1556 780, 1504 930" fill="none" stroke="url(#bezelBody)" strokeWidth="46" />
        <path d="M1482 -30 C 1534 122, 1560 300, 1558 450 C 1560 600, 1534 778, 1482 930" fill="none" stroke="url(#bezelEdge)" strokeWidth="1.8" />
        <path d="M1456 -30 C 1506 124, 1532 302, 1530 450 C 1532 598, 1506 776, 1456 930" fill="none" stroke="url(#bezelBare)" strokeWidth="2.4" />
        <path d="M1430 -30 C 1478 126, 1502 304, 1500 450 C 1502 596, 1478 774, 1430 930" fill="none" stroke="rgba(120,150,182,0.28)" strokeWidth="1" />
      </svg>

      <header className="topbar ref-topbar">
        <div className="brand">
          <ReactorMark size={34} />
          <div className="brand-copy">
            <h1>J.A.R.V.I.S.</h1>
            <p>Diagnostic link <span>//</span> Mark VII</p>
          </div>
        </div>

        <div className="topbar-controls">
          <div className={`link-chip ${wsConnected ? 'is-online' : 'is-offline'}`} title={wsConnected ? 'WebSocket live link active' : 'Reconnecting to the local backend'}>
            {wsConnected ? <Wifi size={12} /> : <WifiOff size={12} />}
            <span className="chip-long">{wsConnected ? 'Core online' : 'Reconnecting'}</span>
            <span className="chip-short">{wsConnected ? 'Online' : 'Sync'}</span>
          </div>

          <button
            type="button"
            className={`wake-btn voice-btn ${ttsOn ? 'is-armed' : 'is-off'}`}
            onClick={handleToggleTts}
            disabled={ttsBusy}
            title={ttsOn ? 'Spoken replies are on. Tap to turn them off.' : 'Spoken replies are off. Tap to turn them on.'}
            aria-label={ttsOn ? 'Turn spoken replies off' : 'Turn spoken replies on'}
            aria-pressed={ttsOn}
          >
            {ttsOn ? <Volume2 size={14} /> : <VolumeX size={14} />}
            <span className="wake-label">Speak</span>
            <span className="wake-state">{ttsOn ? 'ON' : 'OFF'}</span>
          </button>

          <div className={`tts-chip tone-${ttsChip.tone}`} title={ttsChip.title}>
            <TtsIcon size={12} />
            <span>{ttsChip.label}</span>
          </div>

          <button
            type="button"
            className={`wake-btn ${wakeActive ? 'is-armed' : wakeArmed ? 'is-pending' : ''}`}
            onClick={toggleWake}
            title={wakeArmed ? `Wake word armed. Say "${settings?.wakeWord}" or click to disarm.` : 'Arm continuous listening with your wake word.'}
            aria-pressed={wakeArmed}
          >
            {wakeArmed ? <Radio size={13} /> : <Power size={13} />}
            <span className="wake-label">Wake</span>
            <span className="wake-state">{wakeActive ? 'ON' : wakeArmed ? '···' : 'OFF'}</span>
          </button>

          <div className="topbar-divider" />

          <button type="button" className={`panel-toggle ${leftOpen ? 'is-active' : ''}`} onClick={toggleLeft} title="Toggle command log" aria-pressed={leftOpen}>
            <PanelLeft size={15} />
            <span>Log</span>
          </button>
          <button type="button" className={`panel-toggle ${rightOpen ? 'is-active' : ''}`} onClick={toggleRight} title="Toggle activity feed" aria-pressed={rightOpen}>
            <PanelRight size={15} />
            <span>Feed</span>
          </button>
          <button type="button" className={`panel-toggle settings-btn ${settingsOpen ? 'is-active' : ''}`} onClick={() => setSettingsOpen(true)} title="Open settings" aria-label="Open settings">
            <Settings size={15} />
            <span>Settings</span>
          </button>

          <div className="topbar-clock" title={clock.toLocaleString()}>
            <span className="clock-time">{clockTime}<i>:{clockSeconds}</i></span>
            <span className="clock-date">{formatDate(clock)}</span>
          </div>
        </div>
      </header>

      <div className="stark-title" aria-label="Stark Industries">
        <h1>STARK INDUSTRIES</h1>
        <svg className="stark-rule" viewBox="0 0 840 46" preserveAspectRatio="none" aria-hidden="true">
          <defs>
            <linearGradient id="swooshMetal" x1="0" y1="0" x2="1" y2="0">
              <stop offset="0" stopColor="#2b3036" />
              <stop offset="0.16" stopColor="#8c959d" />
              <stop offset="0.42" stopColor="#eef2f5" />
              <stop offset="0.62" stopColor="#8e979f" />
              <stop offset="0.82" stopColor="#f3f6f9" />
              <stop offset="1" stopColor="#7e878f" />
            </linearGradient>
            <linearGradient id="swooshShade" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor="#ffffff" stopOpacity="0.5" />
              <stop offset="0.45" stopColor="#ffffff" stopOpacity="0.05" />
              <stop offset="1" stopColor="#000000" stopOpacity="0.5" />
            </linearGradient>
          </defs>
          <rect x="64" y="31" width="480" height="3.4" fill="url(#swooshMetal)" />
          <path d="M300 37 L764 2 L796 3 L812 12 L564 30 L346 39 Z" fill="url(#swooshMetal)" />
          <path d="M300 37 L764 2 L796 3 L812 12 L564 30 L346 39 Z" fill="url(#swooshShade)" />
          <path d="M560 39 L820 18 L828 21 L566 44 Z" fill="#8b959e" opacity="0.82" />
          <path d="M760 4 L796 3 L806 8 L780 10 Z" fill="#ffffff" opacity="0.5" />
          <rect x="64" y="31" width="480" height="1.1" fill="#ffffff" opacity="0.35" />
        </svg>
        <span>J.A.R.V.I.S. Diagnostic Interface</span>
      </div>


      <main className={`workspace ref-workspace ${leftOpen ? '' : 'left-closed'} ${rightOpen ? '' : 'right-closed'}`}>
        <DiagnosticsPanel stateLabel={stateLabel} stateClass={stateClass} voiceNote={voiceNote} onVoiceNote={handleVoiceNoteClick} />

        <section className="center-stage ref-center" aria-label="Jarvis interface">
          <div className="stage-topline">
            <span>{greetingLine}</span>
            <span className="stage-topline-right">
              <span className={`link-dot ${wsConnected ? 'is-on' : ''}`} /> {voice.listening || orbState === 'listening' ? 'Voice link active' : 'Secure local channel'}
            </span>
          </div>

          <div className="reactor-wrap">
            <div className="orb-area">
              <div className={`orb-backdrop ${stateClass}`} aria-hidden="true" />
              <button
                type="button"
                className={`orb-shell ${stateClass}`}
                onClick={handleToggleMic}
                aria-label={voice.listening ? 'Stop listening' : 'Talk to Jarvis'}
                title={voice.supported ? 'Tap to talk. Or hold the push-to-talk hotkey.' : 'Voice input needs Chrome or Edge. Type your command instead.'}
              >
                <Orb state={orbState} getSpectrum={audio.getSpectrum} />
              </button>
              <div className="dial-tags" aria-hidden="true">
                <span className="t-status">STATUS</span>
                <span className="t-power">POWER</span>
                <span className="t-output">OUTPUT</span>
              </div>
            </div>
          </div>
        </section>

        <div className="stage-bottom">
          <div className={`stage-caption ${orbState === 'listening' || voice.listening ? 'is-interim' : ''} ${caption.length > 150 ? 'is-long' : ''}`} aria-live="polite">
            {caption}
          </div>
            {activeAction && (
              <div className="confirm-bar" role="alertdialog" aria-label="Action awaiting confirmation">
                <div className="confirm-icon">
                  <ShieldAlert size={17} />
                </div>
                <div className="confirm-copy">
                  <span className="confirm-eyebrow">{actionHeading}</span>
                  <strong>{activeAction.summary}</strong>
                  {activeAction.detail && <p>{activeAction.detail}</p>}
                </div>
                <div className="confirm-actions">
                  <button type="button" className="btn confirm-yes" onClick={handleConfirm} disabled={actionBusy === activeAction.id}>
                    {actionBusy === activeAction.id ? <Loader2 size={13} className="spin" /> : <CheckCircle2 size={13} />}
                    {confirmLabel}
                  </button>
                  <button type="button" className="btn confirm-no" onClick={handleCancel} disabled={actionBusy === activeAction.id}>
                    <X size={13} /> Dismiss
                  </button>
                </div>
              </div>
            )}

            <div className="quick-row" aria-label="Quick commands">
              {QUICK_COMMANDS.map((item) => (
                <button
                  key={item.command}
                  type="button"
                  className="quick-chip"
                  onClick={() => handleQuick(item.command)}
                  title={item.title}
                  disabled={orbState === 'thinking'}
                >
                  <CornerDownLeft size={10} />
                  <span>{item.label}</span>
                </button>
              ))}
            </div>

            <Composer
              value={input}
              onChange={setInput}
              onSubmit={handleSubmitInput}
              onToggleMic={handleToggleMic}
              listening={voice.listening}
              thinking={orbState === 'thinking'}
              voiceSupported={voice.supported}
              wakeArmed={wakeActive}
              wakeWord={settings?.wakeWord || 'Jarvis'}
              placeholder={placeholder}
            />

            <div className="composer-hints">
              <span className="hint-left">
                <kbd>Hold</kbd> <span className="hint-hotkey">{pttHotkeyDisplay}</span> to talk
              </span>
              <span className="hint-mid">
                <span className={`hint-dot ${voice.supported ? 'is-ok' : 'is-off'}`} />
                {voice.supported ? 'Voice input ready' : 'Type-only browser'}
              </span>
              <span className="hint-right">
                Wake <strong>“{settings?.wakeWord || 'Jarvis'}”</strong>
              </span>
            </div>
        </div>

        <GpuRack />

        <LogPanel messages={messages} interim={interim} listening={voice.listening || orbState === 'listening'} onClear={handleClear} onClose={() => setLeftOpen(false)} clearing={clearing} />
        <ActivityPanel
          activities={activities}
          health={health}
          voiceChannel={voiceChannel}
          onClose={() => setRightOpen(false)}
          scanning={scanning || !!health.apps?.scanning}
          onRescan={() => {
            handleRescan().catch(() => {});
          }}
          onOpenSettings={() => setSettingsOpen(true)}
        />
      </main>

      <DiagnosticStrip health={health} media={media} online={wsConnected} onMusicControl={handleMediaControl} musicBusy={mediaBusy} />

      <div className="corner-dial" aria-hidden="true">
        <svg viewBox="0 0 120 120">
          <circle cx="0" cy="120" r="78" className="cd-ring" />
          <circle cx="0" cy="120" r="62" className="cd-ring is-dash" />
          <circle cx="0" cy="120" r="44" className="cd-ring is-bright" strokeDasharray="70 206" />
          <path d="M0 76 L54 118" className="cd-hand" />
        </svg>
      </div>

      <footer className="telemetry">
        <div className="telemetry-group">
          <span className={`telemetry-dot ${wsConnected ? 'is-ok' : 'is-warn'}`} />
          <span>Local node 0x7F</span>
          <span className="telemetry-sep">//</span>
          <span>{health.hostname || 'workstation'}</span>
          <span className="telemetry-sep hide-sm">//</span>
          <span className="hide-sm">{health.platform} · {health.backend?.port ? `:${health.backend.port}` : 'local'}</span>
        </div>
        <div className="telemetry-group telemetry-center">
          <Cpu size={11} />
          <span>Session {formatDuration(sessionSeconds)}</span>
          <span className="telemetry-sep">//</span>
          <span>LLM {llmLabel}</span>
        </div>
        <div className="telemetry-group">
          <span>Apps {health.apps?.indexed ?? 0}</span>
          <span className="telemetry-sep">//</span>
          <span>Memory {health.memory?.count ?? 0}</span>
          <span className="telemetry-sep hide-sm">//</span>
          <span className="hide-sm">v{health.version || '1.0.0'}</span>
        </div>
      </footer>
      </div>

      <SettingsPanel
        open={settingsOpen}
        settings={settings}
        health={health}
        onClose={() => setSettingsOpen(false)}
        onSaved={handleSettingsSaved}
        onRefresh={refreshHealth}
        onTestVoice={handleTestVoice}
        pushToast={pushToast}
        onRescan={handleRescan}
      />

      {toast && (
        <div key={toast.id} className={`toast tone-${toast.tone || 'info'}`} role="status" aria-live="polite">
          {toast.tone === 'error' || toast.tone === 'warn' ? <AlertTriangle size={15} /> : <CheckCircle2 size={15} />}
          <span>{toast.text}</span>
          <button type="button" className="toast-close" onClick={() => setToast(null)} aria-label="Dismiss notification">
            <X size={13} />
          </button>
        </div>
      )}
    </div>
  );
}
