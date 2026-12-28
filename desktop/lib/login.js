'use strict';

/**
 * Start-on-login helpers for the J.A.R.V.I.S. desktop shell.
 * Uses the OS login item API on Windows and macOS, and an XDG autostart
 * .desktop file on Linux. Preferences live in userData/desktop-settings.json.
 */

const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');

const DEFAULTS = { launchAtLogin: true };

function settingsFile(userDataDir) {
  return path.join(userDataDir, 'desktop-settings.json');
}

function readDesktopSettings(userDataDir) {
  try {
    const raw = fs.readFileSync(settingsFile(userDataDir), 'utf8');
    const data = JSON.parse(raw);
    return { ...DEFAULTS, ...(data && typeof data === 'object' ? data : {}) };
  } catch {
    return { ...DEFAULTS };
  }
}

function writeDesktopSettings(userDataDir, settings) {
  fs.mkdirSync(userDataDir, { recursive: true });
  const next = { ...DEFAULTS, ...settings };
  fs.writeFileSync(settingsFile(userDataDir), JSON.stringify(next, null, 2));
  return next;
}

function linuxAutostartFile({ homeDir = os.homedir(), env = process.env } = {}) {
  const configHome = env.XDG_CONFIG_HOME || path.join(homeDir, '.config');
  return path.join(configHome, 'autostart', 'jarvis.desktop');
}

function quoteExec(value) {
  return `"${String(value).replace(/(["\\$`])/g, '\\$1')}"`;
}

function applyLinuxAutostart({ enabled, exePath, appPath, isDefaultApp, homeDir = os.homedir(), env = process.env }) {
  const file = linuxAutostartFile({ homeDir, env });
  if (!enabled) {
    try {
      fs.rmSync(file, { force: true });
      return { ok: true, file };
    } catch (error) {
      return { ok: false, error: error.message, file };
    }
  }
  try {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    const args = [];
    if (isDefaultApp && appPath) args.push(quoteExec(appPath));
    args.push('--hidden');
    const content = [
      '[Desktop Entry]',
      'Type=Application',
      'Version=1.0',
      'Name=J.A.R.V.I.S.',
      'Comment=Local desktop AI assistant',
      `Exec=${quoteExec(exePath)} ${args.join(' ')}`,
      'Terminal=false',
      'X-GNOME-Autostart-enabled=true',
      '',
    ].join('\n');
    fs.writeFileSync(file, content);
    return { ok: true, file };
  } catch (error) {
    return { ok: false, error: error.message, file };
  }
}

function applyLoginItem({
  enabled,
  platform = process.platform,
  electronApp,
  exePath,
  appPath,
  isDefaultApp = false,
  homeDir = os.homedir(),
  env = process.env,
}) {
  if (platform === 'linux') {
    return applyLinuxAutostart({ enabled, exePath, appPath, isDefaultApp, homeDir, env });
  }
  const args = [];
  if (isDefaultApp && appPath) args.push(appPath);
  args.push('--hidden');
  const options = { openAtLogin: !!enabled, path: exePath, args };
  if (platform === 'darwin') options.openAsHidden = true;
  try {
    electronApp.setLoginItemSettings(options);
    return { ok: true };
  } catch (error) {
    return { ok: false, error: error.message };
  }
}

module.exports = {
  DEFAULTS,
  readDesktopSettings,
  writeDesktopSettings,
  linuxAutostartFile,
  applyLinuxAutostart,
  applyLoginItem,
};
