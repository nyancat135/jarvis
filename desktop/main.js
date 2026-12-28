'use strict';

/**
 * J.A.R.V.I.S. desktop shell (Electron main process).
 *  - starts (or reuses) the local backend and loads the HUD in a window
 *  - keeps a tray icon; closing the window hides it to the tray
 *  - global push-to-talk hotkey that records while held, in any app
 *  - "Start on login" (Windows, macOS, Linux)
 *  - a hidden voice-capture window streams the microphone to the local
 *    speech-to-text service, so voice input works when the HUD is not focused
 */

const path = require('node:path');
const {
  app,
  BrowserWindow,
  Tray,
  Menu,
  nativeImage,
  ipcMain,
  globalShortcut,
  Notification,
  session,
  systemPreferences,
  dialog,
  shell,
} = require('electron');
const { ensureBackend } = require('./lib/backend.js');
const { readDesktopSettings, writeDesktopSettings, applyLoginItem } = require('./lib/login.js');
const { createGlobalPtt, parseHotkey, electronAccelerator } = require('./lib/shortcut.js');

const PROJECT_ROOT = path.resolve(__dirname, '..');
const PORT = Number(process.env.PORT || 8787);
const BASE_URL = `http://127.0.0.1:${PORT}`;
const START_HIDDEN = process.argv.includes('--hidden');
const LOG = (message) => console.log(`[desktop] ${message}`);

let mainWindow = null;
let captureWindow = null;
let tray = null;
let backend = null;
let isQuitting = false;
let trayHintShown = false;

let desktopSettings = { launchAtLogin: true };
let currentHotkey = 'Ctrl+Shift+Space';
let pttMode = 'unavailable'; // hold | toggle | unavailable
let ptt = null;
let fallbackShortcut = null;
let pttToggleActive = false;
let fallbackPttTimer = null;
let pttRequestChain = Promise.resolve();
let hotkeyNoticeShown = false;

let lastNotice = { text: '', at: 0 };

if (process.platform === 'win32') app.setAppUserModelId('com.jarvis.local');
// Let the hidden HUD play Fish Audio and browser-voice replies without a click.
app.commandLine.appendSwitch('autoplay-policy', 'no-user-gesture-required');

const gotLock = app.requestSingleInstanceLock();
if (!gotLock) {
  app.quit();
} else {
  app.on('second-instance', () => {
    showMainWindow();
  });
  app.whenReady().then(startDesktop).catch((error) => {
    console.error('[desktop] start failed:', error);
    dialog.showErrorBox('J.A.R.V.I.S. could not start', String(error?.message || error));
    app.quit();
  });
}

/* ── Startup ──────────────────────────────────────────────────────────────── */
async function startDesktop() {
  const userData = app.getPath('userData');
  desktopSettings = readDesktopSettings(userData);
  // Keep the login item in sync with the saved preference on every launch.
  applyLaunchSetting(desktopSettings.launchAtLogin, { save: false });

  backend = await ensureBackend({
    baseUrl: BASE_URL,
    port: PORT,
    projectRoot: PROJECT_ROOT,
    logDir: userData,
    log: LOG,
  });
  if (backend.error) {
    dialog.showErrorBox(
      'J.A.R.V.I.S. backend did not start',
      `${backend.error}\n\nLog file: ${backend.logFile || path.join(userData, 'backend.log')}`
    );
    app.quit();
    return;
  }

  await loadInitialHotkey();
  configurePermissions();
  createMainWindow();
  createCaptureWindow();
  setupTray();
  setupIpc();
  setupPtt();
  watchBackendExit();
}

async function loadInitialHotkey() {
  try {
    const res = await fetch(`${BASE_URL}/api/settings`);
    if (!res.ok) return;
    const settings = await res.json();
    if (settings?.pttHotkey) currentHotkey = String(settings.pttHotkey).trim() || currentHotkey;
  } catch {
    // Keep the default hotkey; the HUD sends updates when settings change.
  }
}

/* ── Permissions (microphone for the hidden capture window) ───────────────── */
function isOwnPage(webContents) {
  try {
    const url = String(webContents?.getURL?.() || '');
    return url.startsWith(BASE_URL) || url.startsWith(`http://localhost:${PORT}`);
  } catch {
    return false;
  }
}

function configurePermissions() {
  const ses = session.defaultSession;
  ses.setPermissionRequestHandler((webContents, permission, callback, details) => {
    if (permission === 'media' && isOwnPage(webContents)) {
      const types = details?.mediaTypes;
      if (!types || types.includes('audio')) {
        callback(true);
        return;
      }
    }
    callback(false);
  });
  ses.setPermissionCheckHandler((webContents, permission) => permission === 'media' && isOwnPage(webContents));

  if (process.platform === 'darwin' && systemPreferences?.askForMediaAccess) {
    systemPreferences.askForMediaAccess('microphone').catch(() => {});
  }
}

/* ── Windows ──────────────────────────────────────────────────────────────── */
function shouldStartHidden() {
  if (START_HIDDEN) return true;
  if (process.platform === 'darwin') {
    try {
      if (app.getLoginItemSettings().wasOpenedAtLogin) return true;
    } catch {
      // Ignore.
    }
  }
  return false;
}

function createMainWindow() {
  mainWindow = new BrowserWindow({
    width: 1440,
    height: 920,
    minWidth: 980,
    minHeight: 680,
    show: false,
    backgroundColor: '#03070d',
    title: 'J.A.R.V.I.S.',
    icon: path.join(__dirname, 'assets', 'icon.png'),
    autoHideMenuBar: true,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      backgroundThrottling: false,
    },
  });
  if (process.platform !== 'darwin') mainWindow.setMenuBarVisibility(false);
  mainWindow.loadURL(BASE_URL);

  mainWindow.once('ready-to-show', () => {
    if (!shouldStartHidden()) showMainWindow();
  });

  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    if (/^(https?:|mailto:)/i.test(url)) shell.openExternal(url).catch(() => {});
    return { action: 'deny' };
  });
  mainWindow.webContents.on('will-navigate', (event, url) => {
    if (url.startsWith(BASE_URL)) return;
    event.preventDefault();
    if (/^(https?:|mailto:)/i.test(url)) shell.openExternal(url).catch(() => {});
  });

  mainWindow.on('close', (event) => {
    if (isQuitting) return;
    event.preventDefault();
    mainWindow.hide();
    if (process.platform === 'darwin') app.dock?.hide();
    if (!trayHintShown) {
      trayHintShown = true;
      showNotification(
        `J.A.R.V.I.S. is still running in the tray. Hold ${currentHotkey} in any app to talk, or click the tray icon to open the HUD.`
      );
    }
  });
  mainWindow.on('closed', () => {
    mainWindow = null;
  });
}

function createCaptureWindow() {
  captureWindow = new BrowserWindow({
    width: 320,
    height: 120,
    show: false,
    skipTaskbar: true,
    focusable: false,
    backgroundColor: '#03070d',
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      backgroundThrottling: false,
    },
  });
  captureWindow.loadURL(`${BASE_URL}/voice-capture.html`);
  captureWindow.on('close', (event) => {
    if (isQuitting) return;
    event.preventDefault();
    captureWindow.hide();
  });
  captureWindow.webContents.on('render-process-gone', (_event, details) => {
    LOG(`capture window stopped (${details?.reason || 'unknown'}); reloading`);
    if (!isQuitting && captureWindow) captureWindow.reload();
  });
  captureWindow.webContents.on('did-fail-load', () => {
    if (isQuitting) return;
    setTimeout(() => {
      if (!isQuitting && captureWindow) captureWindow.loadURL(`${BASE_URL}/voice-capture.html`).catch(() => {});
    }, 1200);
  });
}

function showMainWindow() {
  if (!mainWindow) return;
  if (process.platform === 'darwin') app.dock?.show();
  if (mainWindow.isMinimized()) mainWindow.restore();
  mainWindow.show();
  mainWindow.focus();
}

/* ── Tray ─────────────────────────────────────────────────────────────────── */
function trayImage() {
  const file = process.platform === 'darwin' ? 'trayTemplate.png' : 'tray.png';
  const image = nativeImage.createFromPath(path.join(__dirname, 'assets', file));
  if (process.platform === 'darwin') image.setTemplateImage(true);
  return image;
}

function pttMenuLabel() {
  if (pttMode === 'hold') return `Push-to-talk: hold ${currentHotkey}`;
  if (pttMode === 'toggle') return `Push-to-talk: press ${currentHotkey} to start or stop`;
  return 'Push-to-talk unavailable';
}

function refreshTrayMenu() {
  if (!tray) return;
  const template = [
    { label: 'Show J.A.R.V.I.S. HUD', click: () => showMainWindow() },
    { type: 'separator' },
    {
      label: pttMenuLabel(),
      enabled: pttMode === 'toggle',
      click: pttMode === 'toggle' ? () => toggleFallbackPtt() : undefined,
    },
    {
      label: 'Start on login',
      type: 'checkbox',
      checked: !!desktopSettings.launchAtLogin,
      click: (item) => {
        applyLaunchSetting(item.checked, { save: true });
      },
    },
    { type: 'separator' },
    { label: 'Quit J.A.R.V.I.S.', click: () => quitApp() },
  ];
  tray.setContextMenu(Menu.buildFromTemplate(template));
  tray.setToolTip(`J.A.R.V.I.S. — ${pttMenuLabel()}`);
}

function setupTray() {
  try {
    tray = new Tray(trayImage());
  } catch (error) {
    LOG(`tray icon unavailable: ${error.message}`);
    return;
  }
  refreshTrayMenu();
  tray.on('click', () => {
    if (process.platform !== 'darwin') showMainWindow();
  });
  tray.on('double-click', () => showMainWindow());
}

/* ── Start on login ───────────────────────────────────────────────────────── */
function applyLaunchSetting(enabled, { save = true } = {}) {
  const value = !!enabled;
  const result = applyLoginItem({
    enabled: value,
    platform: process.platform,
    electronApp: app,
    exePath: process.execPath,
    appPath: app.getAppPath(),
    isDefaultApp: !!process.defaultApp,
    homeDir: app.getPath('home'),
  });
  if (result.ok) {
    desktopSettings = save
      ? writeDesktopSettings(app.getPath('userData'), { ...desktopSettings, launchAtLogin: value })
      : { ...desktopSettings, launchAtLogin: value };
  } else {
    LOG(`start on login could not be updated: ${result.error}`);
  }
  refreshTrayMenu();
  return { ok: result.ok, error: result.error || null, ...desktopSettings };
}

/* ── Push-to-talk ─────────────────────────────────────────────────────────── */
function setupPtt() {
  const controller = createGlobalPtt({
    getHotkey: () => currentHotkey,
    onStart: () => {
      notifyBackendPtt(true);
    },
    onStop: () => {
      notifyBackendPtt(false);
    },
    log: LOG,
  });
  const started = controller.start();
  if (started.mode === 'hold') {
    ptt = controller;
    pttMode = 'hold';
    if (process.platform === 'darwin' && systemPreferences?.isTrustedAccessibilityClient) {
      const trusted = systemPreferences.isTrustedAccessibilityClient(false);
      if (!trusted && !hotkeyNoticeShown) {
        hotkeyNoticeShown = true;
        try {
          systemPreferences.isTrustedAccessibilityClient(true);
        } catch {
          // Ignore.
        }
        setTimeout(() => {
          showNotification(
            'Allow J.A.R.V.I.S. in System Settings, Privacy and Security, Accessibility so the global push-to-talk key works.'
          );
        }, 2500);
      }
    }
  } else {
    LOG(`hold-to-talk unavailable: ${started.reason || 'unknown'}`);
    // Fallback: Electron global shortcut that starts and stops listening (toggle).
    if (registerFallbackShortcut(currentHotkey)) {
      pttMode = 'toggle';
    } else {
      pttMode = 'unavailable';
    }
  }
  refreshTrayMenu();
}

function registerFallbackShortcut(hotkey) {
  if (fallbackShortcut) {
    try {
      globalShortcut.unregister(fallbackShortcut);
    } catch {
      // Ignore.
    }
    fallbackShortcut = null;
  }
  const accelerator = electronAccelerator(parseHotkey(hotkey));
  if (!accelerator) return false;
  try {
    const ok = globalShortcut.register(accelerator, () => toggleFallbackPtt());
    if (ok) {
      fallbackShortcut = accelerator;
      return true;
    }
    LOG(`global shortcut ${accelerator} was rejected by the OS`);
  } catch (error) {
    LOG(`global shortcut failed: ${error.message}`);
  }
  return false;
}

function clearFallbackPttTimer() {
  if (fallbackPttTimer) {
    clearTimeout(fallbackPttTimer);
    fallbackPttTimer = null;
  }
}

function toggleFallbackPtt() {
  clearFallbackPttTimer();
  if (!pttToggleActive) {
    pttToggleActive = true;
    // The backend auto-stops a held push-to-talk after 30 s; reset the toggle
    // state too so the next press starts a fresh recording.
    fallbackPttTimer = setTimeout(() => {
      fallbackPttTimer = null;
      pttToggleActive = false;
    }, 31000);
    notifyBackendPtt(true).then((ok) => {
      if (!ok) {
        pttToggleActive = false;
        clearFallbackPttTimer();
      }
    });
  } else {
    pttToggleActive = false;
    notifyBackendPtt(false);
  }
}

// Requests are sent one at a time so a very quick press and release can never
// arrive at the backend out of order.
function notifyBackendPtt(active) {
  const request = pttRequestChain.then(() => sendPttRequest(active));
  pttRequestChain = request.catch(() => false);
  return request;
}

async function sendPttRequest(active) {
  try {
    const res = await fetch(`${BASE_URL}/api/voice/ptt`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ active: !!active }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok || data.ok === false) {
      if (active) notifyVoiceProblem(data.error || 'Voice input is not available.');
      return false;
    }
    return true;
  } catch {
    if (active) notifyVoiceProblem('The local backend is not reachable.');
    return false;
  }
}

/* ── Notifications ────────────────────────────────────────────────────────── */
function showNotification(body, title = 'J.A.R.V.I.S.') {
  try {
    if (Notification.isSupported()) {
      new Notification({ title, body }).show();
    }
  } catch {
    // Notifications are optional.
  }
}

function notifyVoiceProblem(message) {
  const now = Date.now();
  if (lastNotice.text === message && now - lastNotice.at < 15000) return;
  lastNotice = { text: message, at: now };
  showNotification(message);
}

/* ── IPC for the HUD (preload exposes window.jarvisDesktop) ───────────────── */
function setupIpc() {
  ipcMain.handle('jarvis:get-desktop-settings', () => ({
    launchAtLogin: !!desktopSettings.launchAtLogin,
    hotkey: currentHotkey,
    pttMode,
    platform: process.platform,
    port: PORT,
    appVersion: app.getVersion(),
  }));
  ipcMain.handle('jarvis:set-launch-at-login', (_event, enabled) => applyLaunchSetting(!!enabled, { save: true }));
  ipcMain.handle('jarvis:show-window', () => {
    showMainWindow();
    return true;
  });
  ipcMain.on('jarvis:settings-changed', (_event, settings) => {
    const next = String(settings?.pttHotkey || '').trim();
    if (!next || next === currentHotkey) return;
    currentHotkey = next;
    if (ptt?.isActive?.()) ptt.release();
    pttToggleActive = false;
    clearFallbackPttTimer();
    if (pttMode === 'toggle' || pttMode === 'unavailable') {
      if (registerFallbackShortcut(currentHotkey)) pttMode = 'toggle';
    }
    refreshTrayMenu();
    showNotification(`Push-to-talk hotkey is now ${currentHotkey}.`);
  });
}

/* ── Lifecycle ────────────────────────────────────────────────────────────── */
function watchBackendExit() {
  if (!backend?.child) return;
  backend.child.on('exit', (code) => {
    if (isQuitting) return;
    showNotification('The local backend stopped. Quit J.A.R.V.I.S. from the tray and start it again.');
    LOG(`backend exited (${code}); UI requests will fail until the app is restarted`);
  });
}

function quitApp() {
  isQuitting = true;
  app.quit();
}

app.on('before-quit', () => {
  isQuitting = true;
  clearFallbackPttTimer();
  try {
    if (ptt?.isActive?.()) ptt.release();
  } catch {
    // Ignore.
  }
  try {
    ptt?.stop();
  } catch {
    // Ignore.
  }
  try {
    globalShortcut.unregisterAll();
  } catch {
    // Ignore.
  }
  try {
    backend?.stop?.();
  } catch {
    // Ignore.
  }
});

app.on('will-quit', () => {
  try {
    globalShortcut.unregisterAll();
  } catch {
    // Ignore.
  }
});

app.on('window-all-closed', () => {
  if (isQuitting) app.quit();
});

app.on('activate', () => {
  showMainWindow();
});
