import { useEffect, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  Cpu,
  Key,
  Loader2,
  Mail,
  Mic,
  Plus,
  RefreshCw,
  Save,
  ShieldCheck,
  SlidersHorizontal,
  Trash2,
  Volume2,
  Wrench,
  X,
  XCircle,
} from 'lucide-react';
import { api } from '../api.js';
import { probeMicrophone } from '../micProbe.js';

const TABS = [
  { id: 'setup', label: 'Setup check', icon: ShieldCheck },
  { id: 'voice', label: 'Voice & Wake', icon: Volume2 },
  { id: 'assistant', label: 'Assistant', icon: SlidersHorizontal },
  { id: 'email', label: 'Email', icon: Mail },
  { id: 'system', label: 'System', icon: Cpu },
];

function Toggle({ checked, onChange, label, description, disabled = false }) {
  return (
    <label className={`toggle-row ${disabled ? 'is-disabled' : ''}`}>
      <span className="toggle-copy">
        <span className="toggle-label">{label}</span>
        {description && <span className="toggle-desc">{description}</span>}
      </span>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        className={`switch ${checked ? 'is-on' : ''}`}
        disabled={disabled}
        onClick={() => onChange(!checked)}
      >
        <span className="switch-knob" />
      </button>
    </label>
  );
}

function Field({ label, hint, children, className = '' }) {
  return (
    <label className={`field ${className}`}>
      <span className="field-label">{label}</span>
      {children}
      {hint && <span className="field-hint">{hint}</span>}
    </label>
  );
}

const EMPTY_EMAIL = {
  name: '',
  address: '',
  imapHost: '',
  imapPort: 993,
  imapSecure: true,
  smtpHost: '',
  smtpPort: 465,
  smtpSecure: true,
  username: '',
  password: '',
};

// Set by the Electron preload script. Normal browsers do not have it.
const DESKTOP_BRIDGE = typeof window !== 'undefined' ? window.jarvisDesktop || null : null;

export default function SettingsPanel({ open, settings, health, onClose, onSaved, onRefresh, onTestVoice, pushToast, onRescan }) {
  const [tab, setTab] = useState('voice');
  const [desktopInfo, setDesktopInfo] = useState(null);
  const [form, setForm] = useState(null);
  const [newApp, setNewApp] = useState({ name: '', path: '' });
  const [saving, setSaving] = useState(false);
  const [savedFlash, setSavedFlash] = useState(false);
  const [error, setError] = useState('');
  const [testState, setTestState] = useState(null);
  const [rescanState, setRescanState] = useState(null);
  const [gmailBusy, setGmailBusy] = useState('');
  const [gmailError, setGmailError] = useState('');
  const [gmailNote, setGmailNote] = useState('');
  const [setupReport, setSetupReport] = useState(null);
  const [setupBusy, setSetupBusy] = useState('');
  const [setupError, setSetupError] = useState('');

  useEffect(() => {
    if (!open || !settings) return;
    setForm({
      ttsEnabled: settings.ttsEnabled !== false,
      fishVoiceId: settings.fishVoiceId || '',
      fishModel: settings.fishModel || 's3-pro-free',
      fishApiKey: '',
      wakeWord: settings.wakeWord || 'Jarvis',
      pttHotkey: settings.pttHotkey || 'Ctrl+Shift+Space',
      assistantTitle: settings.assistantTitle || 'sir',
      llmProvider: settings.llmProvider || 'offline',
      llmBaseUrl: settings.llmBaseUrl || '',
      llmModel: settings.llmModel || '',
      llmApiKey: '',
      confirmDestructive: settings.confirmDestructive !== false,
      autoSendEmails: !!settings.autoSendEmails,
      email: { ...EMPTY_EMAIL, ...(settings.email || {}), password: '' },
      customApps: Array.isArray(settings.customApps) ? settings.customApps.map((a) => ({ ...a })) : [],
      searchRootsText: (settings.searchRoots || []).join(', '),
      googleClientId: settings.googleClientId || '',
      googleClientSecret: '',
      micDeviceId: settings.micDeviceId || '',
    });
    setNewApp({ name: '', path: '' });
    setTab('voice');
    setSavedFlash(false);
    setError('');
    setTestState(null);
    setRescanState(null);
    setGmailError('');
    setGmailNote('');
    setGmailBusy('');
    setSetupReport(null);
    setSetupBusy('');
    setSetupError('');
    // Only re-seed the form when the drawer opens; saving updates the settings prop
    // while the drawer stays open and must not reset the current tab.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  useEffect(() => {
    if (!open) return undefined;
    const onKey = (event) => {
      if (event.key === 'Escape') onClose?.();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  useEffect(() => {
    if (!open || !DESKTOP_BRIDGE?.getDesktopSettings) return undefined;
    let cancelled = false;
    DESKTOP_BRIDGE.getDesktopSettings()
      .then((info) => {
        if (!cancelled) setDesktopInfo(info);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [open]);

  const handleLaunchToggle = async (value) => {
    if (!DESKTOP_BRIDGE?.setLaunchAtLogin) return;
    try {
      const result = await DESKTOP_BRIDGE.setLaunchAtLogin(value);
      setDesktopInfo((prev) => ({ ...(prev || {}), ...result }));
      if (result?.ok === false) {
        pushToast?.(result.error || 'Could not update the start-on-login setting.', 'error');
      } else {
        pushToast?.(
          result?.launchAtLogin ? 'J.A.R.V.I.S. will start when you log in.' : 'Start on login turned off.',
          result?.launchAtLogin ? 'ok' : 'info'
        );
      }
    } catch (error) {
      pushToast?.(error.message || 'Could not update the start-on-login setting.', 'error');
    }
  };

  if (!open || !form) return null;

  const setField = (key, value) => {
    setSavedFlash(false);
    setForm((prev) => ({ ...prev, [key]: value }));
  };
  const setEmail = (key, value) => {
    setSavedFlash(false);
    setTestState(null);
    setForm((prev) => ({ ...prev, email: { ...prev.email, [key]: value } }));
  };

  const applyEmailPreset = (preset) => {
    setSavedFlash(false);
    setTestState(null);
    setForm((prev) => {
      if (preset === 'gmail') {
        return { ...prev, email: { ...prev.email, imapHost: 'imap.gmail.com', imapPort: 993, imapSecure: true, smtpHost: 'smtp.gmail.com', smtpPort: 465, smtpSecure: true } };
      }
      if (preset === 'outlook') {
        return { ...prev, email: { ...prev.email, imapHost: 'outlook.office365.com', imapPort: 993, imapSecure: true, smtpHost: 'smtp.office365.com', smtpPort: 587, smtpSecure: false } };
      }
      return prev;
    });
  };

  const changeProvider = (provider) => {
    setSavedFlash(false);
    setForm((prev) => {
      const next = { ...prev, llmProvider: provider };
      if (provider === 'ollama' && !prev.llmBaseUrl) {
        next.llmBaseUrl = 'http://127.0.0.1:11434/v1';
        next.llmModel = prev.llmModel || 'llama3.1';
      }
      if (provider === 'openai' && !prev.llmBaseUrl) {
        next.llmBaseUrl = 'https://api.openai.com/v1';
      }
      return next;
    });
  };

  const addCustomApp = () => {
    const name = newApp.name.trim();
    const path = newApp.path.trim();
    if (!name || !path) {
      pushToast?.('Enter both a name and a path for the shortcut.', 'error');
      return;
    }
    setSavedFlash(false);
    setForm((prev) => ({
      ...prev,
      customApps: [
        ...prev.customApps,
        { id: `custom-${Date.now().toString(36)}`, name, path, args: '', kind: 'app' },
      ],
    }));
    setNewApp({ name: '', path: '' });
  };

  const removeCustomApp = (id) => {
    setSavedFlash(false);
    setForm((prev) => ({ ...prev, customApps: prev.customApps.filter((app) => app.id !== id) }));
  };

  const buildPayload = () => {
    const payload = {
      ttsEnabled: form.ttsEnabled,
      fishVoiceId: form.fishVoiceId.trim(),
      fishModel: form.fishModel.trim() || 's3-pro-free',
      wakeWord: form.wakeWord.trim() || 'Jarvis',
      pttHotkey: form.pttHotkey.trim() || 'Ctrl+Shift+Space',
      assistantTitle: form.assistantTitle.trim() || 'sir',
      llmProvider: form.llmProvider,
      llmBaseUrl: form.llmBaseUrl.trim(),
      llmModel: form.llmModel.trim(),
      confirmDestructive: form.confirmDestructive,
      autoSendEmails: form.autoSendEmails,
      email: {
        name: form.email.name.trim(),
        address: form.email.address.trim(),
        imapHost: form.email.imapHost.trim(),
        imapPort: Number(form.email.imapPort) || 993,
        imapSecure: !!form.email.imapSecure,
        smtpHost: form.email.smtpHost.trim(),
        smtpPort: Number(form.email.smtpPort) || 465,
        smtpSecure: !!form.email.smtpSecure,
        username: form.email.username.trim(),
      },
      customApps: form.customApps,
      searchRoots: form.searchRootsText.split(',').map((p) => p.trim()).filter(Boolean),
      googleClientId: form.googleClientId.trim(),
      micDeviceId: form.micDeviceId || '',
    };
    if (form.fishApiKey.trim()) payload.fishApiKey = form.fishApiKey.trim();
    if (form.llmApiKey.trim()) payload.llmApiKey = form.llmApiKey.trim();
    if (form.googleClientSecret.trim()) payload.googleClientSecret = form.googleClientSecret.trim();
    if (form.email.password.trim()) payload.email.password = form.email.password.trim();
    return payload;
  };

  const handleSave = async () => {
    setSaving(true);
    setError('');
    setSavedFlash(false);
    try {
      const updated = await api.updateSettings(buildPayload());
      onSaved?.(updated);
      setForm((prev) => ({ ...prev, fishApiKey: '', llmApiKey: '', googleClientSecret: '', email: { ...prev.email, password: '' } }));
      setSavedFlash(true);
      pushToast?.('Configuration saved locally.', 'ok');
    } catch (err) {
      setError(err.message || 'Could not save settings.');
    } finally {
      setSaving(false);
    }
  };

  const handleTestEmail = async () => {
    setTestState({ phase: 'loading' });
    try {
      const result = await api.testEmail({
        ...form.email,
        imapPort: Number(form.email.imapPort) || 993,
        smtpPort: Number(form.email.smtpPort) || 465,
        ...(form.email.password.trim() ? { password: form.email.password.trim() } : {}),
      });
      setTestState({ phase: result.ok ? 'ok' : 'error', result });
    } catch (err) {
      setTestState({ phase: 'error', message: err.message || 'Connection test failed.' });
    }
  };

  const saveGoogleCredentials = async () => {
    const clientId = form.googleClientId.trim();
    const secret = form.googleClientSecret.trim();
    if (!clientId) {
      throw new Error('Paste your Google OAuth client ID first. The short setup steps are listed under the fields.');
    }
    const payload = { googleClientId: clientId };
    if (secret) payload.googleClientSecret = secret;
    const updated = await api.updateSettings(payload);
    onSaved?.(updated);
    setForm((prev) => ({ ...prev, googleClientSecret: '' }));
  };

  const handleConnectGmail = async () => {
    setGmailError('');
    setGmailNote('');
    setGmailBusy('connect');
    try {
      await saveGoogleCredentials();
      const result = await api.gmailConnect();
      setGmailNote(result?.speech || 'Gmail is connected.');
      pushToast?.(result?.speech || 'Gmail is connected.', 'ok');
      await onRefresh?.();
    } catch (err) {
      const message = err.message || 'Gmail sign-in failed.';
      setGmailError(message);
      pushToast?.(message, 'error');
    } finally {
      setGmailBusy('');
    }
  };

  const handleDisconnectGmail = async () => {
    setGmailError('');
    setGmailNote('');
    setGmailBusy('disconnect');
    try {
      const result = await api.gmailDisconnect();
      setGmailNote(result?.speech || 'Gmail is disconnected.');
      pushToast?.(result?.speech || 'Gmail is disconnected.', 'info');
      await onRefresh?.();
    } catch (err) {
      const message = err.message || 'Could not disconnect Gmail.';
      setGmailError(message);
      pushToast?.(message, 'error');
    } finally {
      setGmailBusy('');
    }
  };

  const handleRescan = async () => {
    setRescanState({ loading: true });
    try {
      const result = await onRescan?.();
      setRescanState({ loading: false, ok: !!result?.ok, count: result?.count ?? result?.apps?.length ?? 0 });
    } catch (err) {
      setRescanState({ loading: false, ok: false, message: err.message || 'Scan failed.' });
    }
  };

  const refreshSetupReport = async () => {
    const probe = await probeMicrophone(form?.micDeviceId || settings?.micDeviceId || '');
    const report = await api.setupCheck({ desktop: !!DESKTOP_BRIDGE, microphone: probe });
    setSetupReport(report);
    return report;
  };

  const runSetupCheck = async () => {
    if (setupBusy) return;
    setSetupBusy('check');
    setSetupError('');
    try {
      await refreshSetupReport();
      await onRefresh?.();
    } catch (err) {
      setSetupError(err.message || 'The setup check could not run.');
    } finally {
      setSetupBusy('');
    }
  };

  const handleSetupFix = async (fixItem) => {
    if (setupBusy) return;
    const id = fixItem.id;
    setSetupError('');
    if (fixItem.kind === 'app') {
      if (id === 'test_mic') {
        await runSetupCheck();
        return;
      }
      if (id === 'reconnect_mic') {
        setSetupBusy(id);
        try {
          if (DESKTOP_BRIDGE?.reconnectMicrophone) {
            await DESKTOP_BRIDGE.reconnectMicrophone();
            pushToast?.('Reconnected the microphone capture window.', 'info');
          } else {
            const opened = window.open('/voice-capture.html', '_blank');
            if (!opened) {
              throw new Error('The browser blocked the voice capture tab. Allow pop-ups for this page, then try again.');
            }
            pushToast?.('Opened the voice capture page. Keep that tab open, then run the check again.', 'info');
          }
          await new Promise((resolve) => setTimeout(resolve, 1400));
          await refreshSetupReport();
          await onRefresh?.();
        } catch (err) {
          const message = err.message || 'Could not reconnect the microphone.';
          setSetupError(message);
          pushToast?.(message, 'error');
        } finally {
          setSetupBusy('');
        }
        return;
      }
      if (id === 'open_voice_tab') {
        setTab('voice');
        setTimeout(() => document.getElementById('fish-api-key-input')?.focus(), 60);
        return;
      }
      if (id === 'open_email_tab') {
        setTab('email');
        setTimeout(() => document.getElementById('google-client-id-input')?.focus(), 60);
        return;
      }
      return;
    }

    setSetupBusy(id);
    try {
      const result = await api.setupFix(id);
      if (result?.ok === false) {
        const message = result.error || result.message || 'The fix did not work.';
        setSetupError(message);
        pushToast?.(message, 'error');
        return;
      }
      const message = result?.message || result?.speech || 'Fixed.';
      pushToast?.(message, id.startsWith('open_') ? 'info' : 'ok');
      await onRefresh?.();
      if (id === 'download_whisper' || id === 'enable_tts' || id === 'gmail_connect') {
        await refreshSetupReport();
      }
    } catch (err) {
      const message = err.message || 'The fix did not work.';
      setSetupError(message);
      pushToast?.(message, 'error');
    } finally {
      setSetupBusy('');
    }
  };

  const fishSource = settings.fishApiKeySource === 'env' ? '.env' : 'local settings';
  const llmNeedsKey = form.llmProvider === 'openai';
  const lastScan = health?.apps?.lastScan
    ? new Date(health.apps.lastScan).toLocaleString('en-US', { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })
    : 'not yet';
  const presetActive = (preset) => {
    const host = form.email.imapHost.toLowerCase();
    if (preset === 'gmail') return host.includes('gmail.com');
    if (preset === 'outlook') return host.includes('outlook') || host.includes('office365');
    return false;
  };
  const gmailOAuth = health?.gmailOAuth === true;
  const gmail = health?.gmail || settings?.gmail || {};
  const micDevices = Array.isArray(health?.voice?.micDevices) ? health.voice.micDevices : [];
  const micOptions = [];
  const seenMic = new Set(['default']);
  for (const device of micDevices) {
    const id = String(device?.id || '').trim();
    if (!id || seenMic.has(id)) continue;
    seenMic.add(id);
    micOptions.push({ id, label: String(device?.label || id) });
  }
  if (form.micDeviceId && !seenMic.has(form.micDeviceId)) {
    micOptions.push({ id: form.micDeviceId, label: 'Saved microphone (not detected right now)' });
  }

  return (
    <div className="settings-layer" role="presentation">
      <div className="settings-scrim" onClick={onClose} />
      <section className="settings-drawer" role="dialog" aria-modal="true" aria-label="System configuration">
        <header className="settings-head">
          <div>
            <span className="eyebrow">System Configuration</span>
            <h2>J.A.R.V.I.S. Settings</h2>
          </div>
          <button type="button" className="icon-ghost is-large" onClick={onClose} aria-label="Close settings">
            <X size={18} />
          </button>
        </header>

        <nav className="settings-tabs" aria-label="Settings sections">
          {TABS.map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              type="button"
              className={`settings-tab ${tab === id ? 'is-active' : ''}`}
              onClick={() => setTab(id)}
            >
              <Icon size={14} strokeWidth={1.8} />
              <span>{label}</span>
            </button>
          ))}
        </nav>

        <div className="settings-body">
          {tab === 'setup' && (
            <div className="settings-section">
              <div className="settings-banner">
                <ShieldCheck size={15} />
                <div>
                  <strong>Setup check</strong>
                  <span>
                    One test for the microphone, microphone permission, the local Whisper model, WebView2, the Fish Audio
                    key and the Gmail connection. It names what is broken and gives a fix button where one is possible.
                  </span>
                </div>
              </div>
              <div className="setup-run-row">
                <button type="button" className="btn primary" onClick={runSetupCheck} disabled={!!setupBusy}>
                  {setupBusy === 'check' ? <Loader2 size={14} className="spin" /> : <ShieldCheck size={14} />}
                  {setupBusy === 'check' ? 'Checking…' : 'Run setup check'}
                </button>
                <span className="inline-note">
                  {setupBusy === 'check'
                    ? 'Testing the microphone and services. Allow microphone access if your system asks.'
                    : 'Takes about two seconds. The microphone test listens for 1.5 seconds.'}
                </span>
              </div>
              {setupError && (
                <div className="test-result is-error">
                  <AlertTriangle size={14} />
                  <div><strong>{setupError}</strong></div>
                </div>
              )}
              {setupReport && Array.isArray(setupReport.checks) && (
                <>
                  <div className={`settings-banner ${setupReport.summary?.allOk ? 'is-ok' : 'is-warn'}`}>
                    {setupReport.summary?.allOk ? <CheckCircle2 size={15} /> : <AlertTriangle size={15} />}
                    <div>
                      <strong>
                        {setupReport.summary?.allOk
                          ? 'All checks passed.'
                          : `${setupReport.summary?.ok ?? 0} of ${setupReport.summary?.total ?? setupReport.checks.length} checks passed. ${setupReport.summary?.issues ?? 0} need attention.`}
                      </strong>
                      <span>
                        {setupReport.summary?.allOk
                          ? 'Voice input, spoken replies and mail are ready on this PC.'
                          : 'Use the buttons under each item to fix it, then run the check again.'}
                      </span>
                    </div>
                  </div>
                  <div className="setup-list">
                    {setupReport.checks.map((item) => {
                      const status = item.status || 'unknown';
                      const StatusIcon = status === 'ok' ? CheckCircle2 : status === 'warn' ? AlertTriangle : status === 'fail' ? XCircle : AlertTriangle;
                      const stateLabel = status === 'ok' ? 'Ready' : status === 'warn' ? 'Warning' : status === 'fail' ? 'Broken' : 'Not tested';
                      return (
                        <article key={item.id} className={`setup-item is-${status}`}>
                          <span className="setup-item-icon"><StatusIcon size={16} /></span>
                          <div className="setup-item-copy">
                            <div className="setup-item-head">
                              <strong>{item.label}</strong>
                              <span className="setup-item-state">{stateLabel}</span>
                            </div>
                            <p className="setup-item-summary">{item.summary}</p>
                            {item.detail && <p className="setup-item-detail">{item.detail}</p>}
                            {Array.isArray(item.fixes) && item.fixes.length > 0 && (
                              <div className="setup-item-actions">
                                {item.fixes.map((fixItem) => {
                                  const fixBusy = setupBusy === fixItem.id;
                                  const appFix = fixItem.kind === 'app';
                                  return (
                                    <button
                                      key={`${item.id}-${fixItem.id}`}
                                      type="button"
                                      className={`btn small ${appFix ? 'ghost' : 'primary'}`}
                                      onClick={() => handleSetupFix(fixItem)}
                                      disabled={!!setupBusy}
                                    >
                                      {fixBusy ? <Loader2 size={12} className="spin" /> : <Wrench size={12} />}
                                      {fixBusy && fixItem.id === 'gmail_connect' ? 'Waiting for Google sign-in…' : fixItem.label}
                                    </button>
                                  );
                                })}
                              </div>
                            )}
                          </div>
                        </article>
                      );
                    })}
                  </div>
                  <p className="settings-note">
                    Fixes run on this PC only. The Gmail fix opens the normal Google sign-in page in your browser.
                    No password is typed into J.A.R.V.I.S.
                  </p>
                </>
              )}
            </div>
          )}

          {tab === 'voice' && (
            <div className="settings-section">
              <div className={`settings-banner ${settings.fishApiKeySet ? 'is-ok' : 'is-warn'}`}>
                <Key size={15} />
                <div>
                  <strong>
                    {settings.fishApiKeySet ? `Fish Audio key loaded from ${fishSource}` : 'Fish Audio key is missing'}
                  </strong>
                  <span>
                    {settings.fishApiKeySet
                      ? 'Streaming MP3 voice replies are proxied through the local backend.'
                      : 'Jarvis will use the browser voice until a key is added. Add FISH_API_KEY to .env or paste it here.'}
                  </span>
                </div>
              </div>

              <div className="settings-group">
                <h3>Fish Audio synthesis</h3>
                <Field
                  label="Fish Audio API key"
                  hint="Stored only on this PC. Leave blank to keep the current key. Scoped keys need the tts:write scope."
                >
                  <input
                    id="fish-api-key-input"
                    className="input"
                    type="password"
                    autoComplete="new-password"
                    spellCheck="false"
                    value={form.fishApiKey}
                    onChange={(event) => setField('fishApiKey', event.target.value)}
                    placeholder={settings.fishApiKeySet ? '••••••••••••••••  (configured)' : 'Paste your Fish Audio API key'}
                  />
                </Field>
                <div className="field-grid">
                  <Field label="Voice model ID" hint="reference_id sent to Fish Audio">
                    <input
                      className="input mono"
                      type="text"
                      spellCheck="false"
                      value={form.fishVoiceId}
                      onChange={(event) => setField('fishVoiceId', event.target.value)}
                      placeholder="41f0953d7a6b4c078445c7e65d620eeb"
                    />
                  </Field>
                  <Field label="TTS model" hint="s3-pro-free is free but takes 15–25 s to start. s3-pro needs API credit and starts in under a second.">
                    <input
                      className="input mono"
                      type="text"
                      list="fish-models"
                      spellCheck="false"
                      value={form.fishModel}
                      onChange={(event) => setField('fishModel', event.target.value)}
                      placeholder="s3-pro-free"
                    />
                    <datalist id="fish-models">
                      <option value="s3-pro-free" />
                      <option value="s3-pro" />
                      <option value="s2.1-pro" />
                      <option value="s2-pro" />
                      <option value="drama-3" />
                    </datalist>
                  </Field>
                </div>
                <Toggle
                  checked={form.ttsEnabled}
                  onChange={(value) => setField('ttsEnabled', value)}
                  label="Speak replies with Fish Audio"
                  description="Stream audio with low latency, natural pauses, and live waveform sync. Browser voice is the fallback."
                />
                <div className="inline-actions">
                  <button type="button" className="btn ghost small" onClick={() => onTestVoice?.('All systems nominal, sir.')}>
                    <Volume2 size={13} /> Test voice
                  </button>
                  <span className="inline-note">
                    {health?.tts?.configured
                      ? `Active: Fish Audio · ${health.tts.model} · streaming`
                      : 'Saved key required for Fish Audio. Test falls back to browser voice.'}
                  </span>
                </div>
              </div>

              {DESKTOP_BRIDGE && (
                <div className="settings-group">
                  <h3>Local voice input</h3>
                  <div className={`settings-banner ${health?.voice?.stt?.status === 'ready' && health?.voice?.workerConnected ? 'is-ok' : 'is-warn'}`}>
                    <Mic size={15} />
                    <div>
                      <strong>
                        {health?.voice?.stt?.status === 'ready'
                          ? 'Local speech recognition ready'
                          : health?.voice?.stt?.status === 'loading'
                            ? 'Loading the local speech model…'
                            : health?.voice?.stt?.status === 'error'
                              ? 'Local speech model not ready'
                              : 'Preparing local speech model'}
                      </strong>
                      <span>
                        {health?.voice?.stt?.status === 'error'
                          ? health.voice.stt.error
                          : 'Microphone audio is transcribed on this PC with Whisper (tiny, English). No speech service receives it. The model downloads once (about 42 MB).'}
                      </span>
                    </div>
                  </div>
                  <p className="settings-note">
                    Hold <strong>{desktopInfo?.hotkey || form.pttHotkey || 'Ctrl+Shift+Space'}</strong> while speaking, in any app, even when the
                    HUD is hidden in the tray. Release to send. While Jarvis speaks, use the hotkey or tap the orb to interrupt.
                    {desktopInfo?.pttMode === 'toggle'
                      ? ' This system cannot detect key release, so the hotkey starts listening on the first press and sends on the second press.'
                      : ''}
                  </p>
                </div>
              )}

              {health?.voice && (
                <div className="settings-group">
                  <h3>Microphone</h3>
                  {health.voice.micError && (
                    <div className="settings-banner is-warn">
                      <AlertTriangle size={15} />
                      <div>
                        <strong>Microphone problem</strong>
                        <span>{health.voice.micError}</span>
                      </div>
                    </div>
                  )}
                  {!health.voice.workerConnected && (
                    <div className="settings-banner is-warn">
                      <Mic size={15} />
                      <div>
                        <strong>The microphone capture window is not connected</strong>
                        <span>Start the J.A.R.V.I.S. desktop app (not only the browser page) so the microphone can work. If a browser page is open, reload it once.</span>
                      </div>
                    </div>
                  )}
                  <Field
                    label="Input device"
                    hint="Used for push-to-talk, tap-to-talk, and the wake word. Pick a device and save to apply it."
                  >
                    <select
                      className="input select"
                      value={form.micDeviceId || 'default'}
                      onChange={(event) => setField('micDeviceId', event.target.value === 'default' ? '' : event.target.value)}
                    >
                      <option value="default">System default microphone</option>
                      {micOptions.map((device) => (
                        <option key={device.id} value={device.id}>{device.label}</option>
                      ))}
                    </select>
                  </Field>
                  <p className="settings-note">
                    {micOptions.length > 0
                      ? 'Device names appear after Windows allows microphone access. If the selected device is unplugged, Jarvis falls back to the system default microphone.'
                      : 'No extra microphones are listed yet. Allow microphone access when Windows asks, then reopen this panel.'}
                  </p>
                </div>
              )}

              <div className="settings-group">
                <h3>Wake word & push-to-talk</h3>
                <div className="field-grid">
                  <Field label="Wake word" hint="Hands-free listening starts after you say this word">
                    <input
                      className="input"
                      type="text"
                      maxLength={40}
                      value={form.wakeWord}
                      onChange={(event) => setField('wakeWord', event.target.value)}
                      placeholder="Jarvis"
                    />
                  </Field>
                  <Field label="Push-to-talk hotkey" hint="Hold while speaking, release to send">
                    <input
                      className="input mono"
                      type="text"
                      maxLength={40}
                      value={form.pttHotkey}
                      onChange={(event) => setField('pttHotkey', event.target.value)}
                      placeholder="Ctrl+Shift+Space"
                    />
                  </Field>
                </div>
                <p className="settings-note">
                  {DESKTOP_BRIDGE
                    ? 'Arm or disarm the wake word from the top bar. Wake listening runs locally and keeps working when the window is minimized or hidden. While Jarvis speaks, wake-word listening pauses; use the hotkey or tap the orb to interrupt.'
                    : "Arm or disarm the wake word from the top bar. While Jarvis speaks, say the wake word, press the hotkey, or tap the orb to interrupt him. Voice input uses your browser's speech recognition and works best in Chrome or Edge."}
                </p>
              </div>
            </div>
          )}

          {tab === 'assistant' && (
            <div className="settings-section">
              <div className="settings-group">
                <h3>Personality</h3>
                <p className="settings-note">
                  Jarvis is configured as razor-sharp, calm, quietly witty, and concise. Replies are shaped for
                  spoken audio: short sentences, no markdown, no lists, and no raw links.
                </p>
                <Field label="How Jarvis addresses you" hint="Used naturally in replies">
                  <input
                    className="input"
                    type="text"
                    maxLength={30}
                    value={form.assistantTitle}
                    onChange={(event) => setField('assistantTitle', event.target.value)}
                    placeholder="sir"
                  />
                </Field>
              </div>

              <div className="settings-group">
                <h3>Language model & tool calling</h3>
                <Field label="Reasoning engine" hint="All engines can call the local PC tools.">
                  <select
                    className="input select"
                    value={form.llmProvider}
                    onChange={(event) => changeProvider(event.target.value)}
                  >
                    <option value="offline">Built-in local router (no model, no key)</option>
                    <option value="ollama">Ollama (local LLM with function calling)</option>
                    <option value="openai">OpenAI-compatible API (OpenAI, OpenRouter, LM Studio…)</option>
                  </select>
                </Field>
                {form.llmProvider === 'offline' ? (
                  <p className="settings-note">
                    The built-in router runs instantly on this PC with no model download. It handles chained
                    commands like checking mail, drafting a reply, and opening an app. Pick a model above for
                    open-ended conversation.
                  </p>
                ) : (
                  <>
                    <div className="field-grid">
                      <Field label="Base URL" hint={form.llmProvider === 'ollama' ? 'Ollama exposes an OpenAI-compatible endpoint at /v1' : 'Must expose /chat/completions'}>
                        <input
                          className="input mono"
                          type="text"
                          spellCheck="false"
                          value={form.llmBaseUrl}
                          onChange={(event) => setField('llmBaseUrl', event.target.value)}
                          placeholder={form.llmProvider === 'ollama' ? 'http://127.0.0.1:11434/v1' : 'https://api.openai.com/v1'}
                        />
                      </Field>
                      <Field label="Model" hint="A model that supports tool calling">
                        <input
                          className="input mono"
                          type="text"
                          spellCheck="false"
                          value={form.llmModel}
                          onChange={(event) => setField('llmModel', event.target.value)}
                          placeholder={form.llmProvider === 'ollama' ? 'llama3.1' : 'gpt-4o-mini'}
                        />
                      </Field>
                    </div>
                    <Field
                      label="API key"
                      hint={llmNeedsKey ? 'Stored locally. Leave blank to keep the current key.' : 'Local Ollama normally needs no key.'}
                    >
                      <input
                        className="input"
                        type="password"
                        autoComplete="new-password"
                        spellCheck="false"
                        value={form.llmApiKey}
                        onChange={(event) => setField('llmApiKey', event.target.value)}
                        placeholder={
                          settings.llmApiKeySet
                            ? '••••••••••••••••  (configured)'
                            : form.llmProvider === 'ollama'
                              ? 'Not required for local Ollama'
                              : 'Paste API key'
                        }
                      />
                    </Field>
                    <p className="settings-note">
                      Jarvis sends the tool schemas to this model. It can chain several tools in one turn, and
                      falls back to the built-in router if the model is unreachable.
                    </p>
                  </>
                )}
              </div>

              <div className="settings-group">
                <h3>Autonomy & safety</h3>
                <Toggle
                  checked={form.confirmDestructive}
                  onChange={(value) => setField('confirmDestructive', value)}
                  label="Confirm destructive actions"
                  description="Shell commands that can delete files, change disks, or stop processes wait for your approval in the HUD."
                />
                <Toggle
                  checked={form.autoSendEmails}
                  onChange={(value) => setField('autoSendEmails', value)}
                  label="Auto-send drafted emails"
                  description="Off: Jarvis drafts the email and asks for confirmation. On: connected mailboxes send immediately."
                />
              </div>
            </div>
          )}

          {tab === 'email' && (
            <div className="settings-section">
              {gmailOAuth ? (
                <>
                  <div className={`settings-banner ${gmail.connected ? 'is-ok' : 'is-warn'}`}>
                    <Mail size={15} />
                    <div>
                      <strong>
                        {gmail.connected
                          ? `Gmail connected: ${gmail.address || 'Google account'}`
                          : gmail.needsReauth
                            ? 'Gmail needs sign-in again'
                            : 'Gmail is not connected yet'}
                      </strong>
                      <span>
                        {gmail.connected
                          ? 'Jarvis can read your inbox, list unread mail, summarize threads, and draft or send emails after you confirm. The sign-in token stays on this PC, is encrypted with Windows protection, and refreshes by itself.'
                          : 'Connect your own Gmail with the normal Google sign-in page. You never type your Google password into Jarvis.'}
                      </span>
                    </div>
                  </div>

                  {gmail.connected && (
                    <div className="settings-group">
                      <h3>Google account</h3>
                      <div className="inline-actions">
                        <button type="button" className="btn ghost small" onClick={handleDisconnectGmail} disabled={gmailBusy !== ''}>
                          {gmailBusy === 'disconnect' ? <Loader2 size={13} className="spin" /> : <Trash2 size={13} />} Disconnect Gmail
                        </button>
                        <span className="inline-note">Removes the saved sign-in from this PC. Your Gmail account itself is not changed.</span>
                      </div>
                    </div>
                  )}

                  <div className="settings-group">
                    <h3>{gmail.connected ? 'Google OAuth client' : 'Connect Gmail'}</h3>
                    <div className="field-grid">
                      <Field label="Google OAuth client ID" hint="From Google Cloud: Google Auth Platform, Clients, your Desktop app client.">
                        <input
                          id="google-client-id-input"
                          className="input mono"
                          type="text"
                          spellCheck="false"
                          value={form.googleClientId}
                          onChange={(event) => setField('googleClientId', event.target.value)}
                          placeholder="1234567890-xxxx.apps.googleusercontent.com"
                        />
                      </Field>
                      <Field label="Google OAuth client secret" hint={settings.googleClientSecretSet ? 'A secret is saved on this PC. Leave blank to keep it.' : 'Shown once when you create the Desktop app client.'}>
                        <input
                          className="input"
                          type="password"
                          autoComplete="new-password"
                          spellCheck="false"
                          value={form.googleClientSecret}
                          onChange={(event) => setField('googleClientSecret', event.target.value)}
                          placeholder={settings.googleClientSecretSet ? '••••••••••••••••  (configured)' : 'Paste the client secret (starts with GOCSPX-)'}
                        />
                      </Field>
                    </div>
                    <div className="inline-actions">
                      <button type="button" className="btn primary small" onClick={handleConnectGmail} disabled={gmailBusy !== ''}>
                        {gmailBusy === 'connect' ? <Loader2 size={13} className="spin" /> : <Mail size={13} />}
                        {gmailBusy === 'connect' ? 'Waiting for Google sign-in in your browser…' : gmail.connected ? 'Reconnect Gmail' : 'Connect Gmail'}
                      </button>
                      <span className="inline-note">Saves these two fields, opens Google sign-in in your browser, then returns here.</span>
                    </div>
                    {gmailError && (
                      <div className="test-result is-error">
                        <AlertTriangle size={14} />
                        <div><strong>{gmailError}</strong></div>
                      </div>
                    )}
                    {gmailNote && !gmailError && (
                      <div className="test-result is-ok">
                        <CheckCircle2 size={14} /> {gmailNote}
                      </div>
                    )}
                    <p className="settings-note"><strong>One-time setup in Google Cloud (about 5 minutes):</strong></p>
                    <ol className="settings-steps">
                      <li>Open <a href="https://console.cloud.google.com/" target="_blank" rel="noreferrer">Google Cloud Console</a> and create a project (any name).</li>
                      <li>Open <a href="https://console.cloud.google.com/apis/library/gmail.googleapis.com" target="_blank" rel="noreferrer">Gmail API</a> and click <strong>Enable</strong>.</li>
                      <li>Open <a href="https://console.cloud.google.com/auth/audience" target="_blank" rel="noreferrer">Google Auth Platform, Audience</a>. If asked, set User type to <strong>External</strong>, then add your own Gmail address under <strong>Test users</strong>.</li>
                      <li>Open <a href="https://console.cloud.google.com/auth/clients" target="_blank" rel="noreferrer">Google Auth Platform, Clients</a>, click <strong>Create client</strong>, choose <strong>Desktop app</strong>, then copy the <strong>Client ID</strong> and <strong>Client secret</strong> into the two fields above.</li>
                      <li>Click <strong>Connect Gmail</strong> and finish the normal Google sign-in in your browser. If Google says the app is not verified, click <strong>Advanced</strong>, then <strong>Go to (your app)</strong>. That is safe here because you created the app yourself.</li>
                    </ol>
                    <p className="settings-note">
                      Jarvis asks Google only for reading mail and sending mail. It cannot delete mail or use other Google services. Remove access at any time at <a href="https://myaccount.google.com/permissions" target="_blank" rel="noreferrer">myaccount.google.com/permissions</a>.
                    </p>
                  </div>
                </>
              ) : (
                <div className={`settings-banner ${form.email.address ? 'is-ok' : 'is-warn'}`}>
                  <Mail size={15} />
                  <div>
                    <strong>{form.email.address ? `Mailbox: ${form.email.address}` : 'No mailbox connected'}</strong>
                    <span>
                      IMAP is used to read and search; SMTP sends replies. Without a mailbox, drafts open in your
                      default mail app with a mailto: link.
                    </span>
                  </div>
                </div>
              )}

              <div className="settings-group">
                <div className="group-head">
                  <h3>{gmailOAuth ? 'Other mail accounts (IMAP & SMTP)' : 'Connected account'}</h3>
                  <div className="preset-row">
                    <button type="button" className={`preset-btn ${presetActive('gmail') ? 'is-active' : ''}`} onClick={() => applyEmailPreset('gmail')}>Gmail</button>
                    <button type="button" className={`preset-btn ${presetActive('outlook') ? 'is-active' : ''}`} onClick={() => applyEmailPreset('outlook')}>Outlook</button>
                    <button type="button" className={`preset-btn ${!presetActive('gmail') && !presetActive('outlook') ? 'is-active' : ''}`} onClick={() => applyEmailPreset('custom')}>Custom</button>
                  </div>
                </div>
                {gmailOAuth && (
                  <p className="settings-note">
                    Only needed for non-Gmail mailboxes or work accounts. When Gmail is connected above, Gmail is used instead of these settings.
                  </p>
                )}
                <div className="field-grid">
                  <Field label="Display name">
                    <input className="input" type="text" value={form.email.name} onChange={(e) => setEmail('name', e.target.value)} placeholder="Your name" />
                  </Field>
                  <Field label="Email address">
                    <input className="input" type="email" spellCheck="false" value={form.email.address} onChange={(e) => setEmail('address', e.target.value)} placeholder="you@example.com" />
                  </Field>
                  <Field label="Username" hint="Often the same as the email address">
                    <input className="input" type="text" spellCheck="false" value={form.email.username} onChange={(e) => setEmail('username', e.target.value)} placeholder="you@example.com" />
                  </Field>
                  <Field label="Password / app password" hint={settings.email?.passwordSet ? 'Saved password exists. Leave blank to keep it.' : 'Use an app password when 2FA is on.'}>
                    <input className="input" type="password" autoComplete="new-password" value={form.email.password} onChange={(e) => setEmail('password', e.target.value)} placeholder={settings.email?.passwordSet ? '••••••••••••••••  (configured)' : 'App password'} />
                  </Field>
                </div>
              </div>

              <div className="settings-group">
                <h3>Incoming mail · IMAP</h3>
                <div className="field-grid is-three">
                  <Field label="IMAP host" className="span-two">
                    <input className="input mono" type="text" spellCheck="false" value={form.email.imapHost} onChange={(e) => setEmail('imapHost', e.target.value)} placeholder="imap.gmail.com" />
                  </Field>
                  <Field label="Port">
                    <input className="input mono" type="number" value={form.email.imapPort} onChange={(e) => setEmail('imapPort', e.target.value)} />
                  </Field>
                </div>
                <Toggle checked={!!form.email.imapSecure} onChange={(value) => setEmail('imapSecure', value)} label="Use TLS / SSL for IMAP" description="Port 993 is normally secure; port 143 uses STARTTLS." />
              </div>

              <div className="settings-group">
                <h3>Outgoing mail · SMTP</h3>
                <div className="field-grid is-three">
                  <Field label="SMTP host" className="span-two">
                    <input className="input mono" type="text" spellCheck="false" value={form.email.smtpHost} onChange={(e) => setEmail('smtpHost', e.target.value)} placeholder="smtp.gmail.com" />
                  </Field>
                  <Field label="Port">
                    <input className="input mono" type="number" value={form.email.smtpPort} onChange={(e) => setEmail('smtpPort', e.target.value)} />
                  </Field>
                </div>
                <Toggle checked={!!form.email.smtpSecure} onChange={(value) => setEmail('smtpSecure', value)} label="Use implicit SSL for SMTP" description="Port 465 is implicit SSL; port 587 uses STARTTLS (turn this off)." />
              </div>

              <div className="inline-actions">
                <button type="button" className="btn ghost small" onClick={handleTestEmail} disabled={testState?.phase === 'loading'}>
                  {testState?.phase === 'loading' ? <Loader2 size={13} className="spin" /> : <RefreshCw size={13} />}
                  Test connection
                </button>
                <span className="inline-note">Tests the values in this form. Uses the saved password if left blank.</span>
              </div>
              {testState && (
                <div className={`test-result ${testState.phase === 'ok' ? 'is-ok' : testState.phase === 'error' ? 'is-error' : ''}`}>
                  {testState.phase === 'loading' && <><Loader2 size={14} className="spin" /> Checking IMAP and SMTP…</>}
                  {testState.phase === 'ok' && <><CheckCircle2 size={14} /> {testState.result.message}</>}
                  {testState.phase === 'error' && (
                    <>
                      <AlertTriangle size={14} />
                      <div>
                        <strong>{testState.message || testState.result?.message || 'Connection failed.'}</strong>
                        {testState.result?.imap && (
                          <span>IMAP: {testState.result.imap.ok ? 'connected' : testState.result.imap.message}</span>
                        )}
                        {testState.result?.smtp && (
                          <span>SMTP: {testState.result.smtp.ok ? 'connected' : testState.result.smtp.message}</span>
                        )}
                      </div>
                    </>
                  )}
                </div>
              )}
              <p className="settings-note">
                IMAP/SMTP needs a password or app password from your mail provider, and some providers turn it off when
                two-factor authentication is on. For Gmail, the Google sign-in above is simpler and needs no app password.
              </p>
            </div>
          )}

          {tab === 'system' && (
            <div className="settings-section">
              {DESKTOP_BRIDGE && (
                <div className="settings-group">
                  <h3>Desktop app</h3>
                  <Toggle
                    checked={!!desktopInfo?.launchAtLogin}
                    onChange={handleLaunchToggle}
                    label="Start J.A.R.V.I.S. on login"
                    description="Launches hidden in the system tray when you sign in."
                  />
                  <p className="settings-note">
                    Closing the window hides J.A.R.V.I.S. in the tray. Use Quit in the tray menu to stop it. Push-to-talk:{' '}
                    {desktopInfo?.pttMode === 'hold'
                      ? `hold ${desktopInfo?.hotkey || 'Ctrl+Shift+Space'} in any app.`
                      : desktopInfo?.pttMode === 'toggle'
                        ? `press ${desktopInfo?.hotkey || 'Ctrl+Shift+Space'} to start or stop listening.`
                        : 'not available on this system.'}
                  </p>
                </div>
              )}

              <div className="settings-group">
                <h3>Custom apps & shortcuts</h3>
                <p className="settings-note">
                  Add any executable, shortcut, folder, Steam URL, or command that Jarvis should recognize. Use it
                  by voice: “Open Warzone” or “Launch Ableton”.
                </p>
                <div className="custom-app-list">
                  {form.customApps.length === 0 && <div className="empty-inline">No custom shortcuts yet. Built-in apps and games are indexed automatically.</div>}
                  {form.customApps.map((app) => (
                    <div className="custom-app-row" key={app.id}>
                      <span className="custom-app-name">{app.name}</span>
                      <span className="custom-app-path mono" title={app.path}>{app.path}</span>
                      <button type="button" className="icon-ghost is-danger" onClick={() => removeCustomApp(app.id)} aria-label={`Remove ${app.name}`}>
                        <Trash2 size={13} />
                      </button>
                    </div>
                  ))}
                </div>
                <div className="add-app-row">
                  <input className="input" type="text" value={newApp.name} onChange={(e) => setNewApp((prev) => ({ ...prev, name: e.target.value }))} placeholder="Name (e.g. Warzone)" aria-label="Shortcut name" />
                  <input className="input mono" type="text" value={newApp.path} onChange={(e) => setNewApp((prev) => ({ ...prev, path: e.target.value }))} placeholder="C:\Games\Warzone\game.exe or steam://rungameid/…" aria-label="Shortcut path" />
                  <button type="button" className="btn ghost small" onClick={addCustomApp}>
                    <Plus size={13} /> Add
                  </button>
                </div>
              </div>

              <div className="settings-group">
                <h3>Installed app index</h3>
                <div className="scan-card">
                  <div>
                    <span className="scan-number">{health?.apps?.indexed ?? 0}</span>
                    <span className="scan-caption">apps & games indexed · Last scan {lastScan}</span>
                  </div>
                  <button type="button" className="btn ghost small" onClick={handleRescan} disabled={rescanState?.loading || health?.apps?.scanning}>
                    <RefreshCw size={13} className={rescanState?.loading || health?.apps?.scanning ? 'spin' : ''} /> Rescan now
                  </button>
                </div>
                {rescanState && !rescanState.loading && (
                  <div className={`test-result ${rescanState.ok ? 'is-ok' : 'is-error'}`}>
                    {rescanState.ok ? <CheckCircle2 size={14} /> : <AlertTriangle size={14} />}
                    {rescanState.ok ? `Scan complete. ${rescanState.count} apps and games indexed.` : rescanState.message || 'The scan failed.'}
                  </div>
                )}
                <p className="settings-note">
                  Windows scans Start Menu shortcuts, known install paths, Epic Games manifests, and Steam libraries.
                  Linux scans .desktop entries and Steam libraries. macOS scans Applications and Steam.
                </p>
              </div>

              <div className="settings-group">
                <h3>Local file search</h3>
                <Field label="Search folders" hint="Comma separated. Leave empty for Desktop, Documents, Downloads, and Home.">
                  <input
                    className="input mono"
                    type="text"
                    value={form.searchRootsText}
                    onChange={(event) => setField('searchRootsText', event.target.value)}
                    placeholder="C:\Projects, D:\Games"
                  />
                </Field>
              </div>

              <div className="settings-group">
                <h3>Security posture</h3>
                <div className="security-note">
                  <ShieldCheck size={16} />
                  <div>
                    <strong>Local by design.</strong>
                    <span>
                      The backend listens on your machine only, rejects unknown browser origins, and stores settings,
                      memory, drafts, and history in local SQLite. Shell commands and email actions respect the
                      confirmation toggles in the Assistant tab.
                    </span>
                  </div>
                </div>
              </div>
            </div>
          )}
        </div>

        <footer className="settings-foot">
          <div className="settings-foot-status">
            {error && <span className="foot-error"><AlertTriangle size={13} /> {error}</span>}
            {!error && savedFlash && <span className="foot-ok"><CheckCircle2 size={13} /> Configuration saved locally</span>}
            {!error && !savedFlash && <span>Changes are stored on this PC only.</span>}
          </div>
          <div className="settings-foot-actions">
            <button type="button" className="btn ghost" onClick={onClose}>Close</button>
            <button type="button" className="btn primary" onClick={handleSave} disabled={saving}>
              {saving ? <Loader2 size={14} className="spin" /> : <Save size={14} />}
              {saving ? 'Saving…' : 'Save configuration'}
            </button>
          </div>
        </footer>
      </section>
    </div>
  );
}
