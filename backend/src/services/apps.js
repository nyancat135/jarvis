import fs from 'node:fs';
import fsp from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';
import {
  countApps,
  getState,
  listApps,
  recordAppLaunch,
  replaceScannedApps,
  setState,
} from '../db.js';
import { IS_LINUX, IS_MAC, IS_WINDOWS, projectRoot } from '../config.js';
import { logActivity } from '../activity.js';
import { compactProcessError, launchDetached, openWithDefault, runProcess } from './system.js';

const HOME = os.homedir();
const norm = (value = '') =>
  String(value)
    .toLowerCase()
    .replace(/&/g, ' and ')
    .replace(/\.(exe|lnk|url|app)$/i, '')
    .replace(/[^a-z0-9]+/g, ' ')
    .trim();

const ALIASES = {
  epic: 'epic games launcher',
  'epic games': 'epic games launcher',
  'epic launcher': 'epic games launcher',
  epicgames: 'epic games launcher',
  chrome: 'google chrome',
  'google chrome': 'google chrome',
  vscode: 'visual studio code',
  'vs code': 'visual studio code',
  code: 'visual studio code',
  explorer: 'file explorer',
  'file explorer': 'file explorer',
  edge: 'microsoft edge',
  'microsoft edge': 'microsoft edge',
  steam: 'steam',
  spotify: 'spotify',
  discord: 'discord',
  notepad: 'notepad',
  calculator: 'calculator',
  calc: 'calculator',
};

const KNOWN_PROCESS = {
  'google chrome': 'chrome.exe',
  chrome: 'chrome.exe',
  'microsoft edge': 'msedge.exe',
  edge: 'msedge.exe',
  discord: 'Discord.exe',
  'visual studio code': 'Code.exe',
  vscode: 'Code.exe',
  'vs code': 'Code.exe',
  spotify: 'Spotify.exe',
  'epic games launcher': 'EpicGamesLauncher.exe',
  epic: 'EpicGamesLauncher.exe',
  'epic games': 'EpicGamesLauncher.exe',
  steam: 'steam.exe',
};

function splitArgsString(value = '') {
  const input = String(value || '').trim();
  if (!input) return [];
  const args = [];
  let current = '';
  let quote = null;
  for (let i = 0; i < input.length; i += 1) {
    const ch = input[i];
    if (quote) {
      if (ch === quote) quote = null;
      else current += ch;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (/\s/.test(ch)) {
      if (current) {
        args.push(current);
        current = '';
      }
    } else {
      current += ch;
    }
  }
  if (current) args.push(current);
  return args;
}

async function walk(dir, { maxDepth = 4, filter, limit = 400 } = {}) {
  const found = [];
  if (!dir) return found;
  const queue = [{ dir, depth: 0 }];
  while (queue.length && found.length < limit) {
    const { dir: current, depth } = queue.shift();
    let entries;
    try {
      entries = await fsp.readdir(current, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const entry of entries) {
      if (found.length >= limit) break;
      const full = path.join(current, entry.name);
      if (entry.isDirectory()) {
        if (depth < maxDepth && !entry.name.startsWith('.') && entry.name !== 'node_modules') {
          queue.push({ dir: full, depth: depth + 1 });
        }
      } else if (!filter || filter(entry.name, full)) {
        found.push(full);
      }
    }
  }
  return found;
}

function makeEntry(name, target, { args = [], source = 'manual', kind = 'app', launchType = 'path', processName = '', icon = '' } = {}) {
  const cleanName = String(name || '').replace(/\s+/g, ' ').trim();
  if (!cleanName || !target) return null;
  return { name: cleanName, path: target, args, source, kind, launchType, processName, icon };
}

/* ── Windows scanner ──────────────────────────────────────────────────────── */
async function resolveWindowsShortcuts(lnkPaths) {
  if (!lnkPaths.length) return new Map();
  const script = [
    "$ErrorActionPreference = 'SilentlyContinue'",
    '$paths = [Console]::In.ReadToEnd() | ConvertFrom-Json',
    '$sh = New-Object -ComObject WScript.Shell',
    '$out = foreach ($p in @($paths)) { $s = $sh.CreateShortcut($p); [PSCustomObject]@{ path = $p; target = $s.TargetPath; arguments = $s.Arguments; icon = $s.IconLocation } }',
    '@($out) | ConvertTo-Json -Compress',
  ].join('; ');
  const res = await runProcess('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], {
    input: JSON.stringify(lnkPaths),
    timeoutMs: 25000,
  });
  const map = new Map();
  if (!res.ok || !res.stdout.trim()) return map;
  try {
    const parsed = JSON.parse(res.stdout);
    const list = Array.isArray(parsed) ? parsed : [parsed];
    for (const item of list) {
      if (item?.path) map.set(String(item.path).toLowerCase(), item);
    }
  } catch {
    // Launching shortcuts still works without resolved targets.
  }
  return map;
}

function findDiscordExe() {
  const local = process.env.LOCALAPPDATA;
  if (!local) return '';
  const root = path.join(local, 'Discord');
  if (!fs.existsSync(root)) return '';
  const dirs = fs
    .readdirSync(root, { withFileTypes: true })
    .filter((d) => d.isDirectory() && d.name.startsWith('app-'))
    .map((d) => path.join(root, d.name, 'Discord.exe'))
    .filter((p) => fs.existsSync(p))
    .sort()
    .reverse();
  return dirs[0] || '';
}

function knownWindowsApps() {
  const pf = process.env.ProgramFiles || 'C:\\Program Files';
  const pf86 = process.env['ProgramFiles(x86)'] || 'C:\\Program Files (x86)';
  const local = process.env.LOCALAPPDATA || path.join(HOME, 'AppData', 'Local');
  const roaming = process.env.APPDATA || path.join(HOME, 'AppData', 'Roaming');
  const specs = [
    { name: 'Google Chrome', paths: [path.join(pf, 'Google', 'Chrome', 'Application', 'chrome.exe'), path.join(pf86, 'Google', 'Chrome', 'Application', 'chrome.exe'), path.join(local, 'Google', 'Chrome', 'Application', 'chrome.exe')], processName: 'chrome.exe' },
    { name: 'Microsoft Edge', paths: [path.join(pf86, 'Microsoft', 'Edge', 'Application', 'msedge.exe'), path.join(pf, 'Microsoft', 'Edge', 'Application', 'msedge.exe')], processName: 'msedge.exe' },
    { name: 'Discord', paths: [findDiscordExe(), path.join(local, 'Discord', 'Update.exe')], processName: 'Discord.exe', choose: (p) => !p.endsWith('Update.exe') },
    { name: 'Visual Studio Code', paths: [path.join(local, 'Programs', 'Microsoft VS Code', 'Code.exe'), path.join(pf, 'Microsoft VS Code', 'Code.exe')], processName: 'Code.exe' },
    { name: 'Spotify', paths: [path.join(roaming, 'Spotify', 'Spotify.exe'), path.join(local, 'Microsoft', 'WindowsApps', 'SpotifyAB.SpotifyMusic_zpdnekdrzrea0', 'Spotify.exe')], processName: 'Spotify.exe' },
    { name: 'Epic Games Launcher', paths: [path.join(pf86, 'Epic Games', 'Launcher', 'Portal', 'Binaries', 'Win32', 'EpicGamesLauncher.exe'), path.join(pf, 'Epic Games', 'Launcher', 'Portal', 'Binaries', 'Win64', 'EpicGamesLauncher.exe')], processName: 'EpicGamesLauncher.exe' },
    { name: 'Steam', paths: [path.join(pf86, 'Steam', 'steam.exe'), path.join(pf, 'Steam', 'steam.exe')], processName: 'steam.exe' },
  ];
  const entries = [];
  for (const spec of specs) {
    const found = spec.paths.find((p) => p && fs.existsSync(p) && (!spec.choose || spec.choose(p)));
    if (found) entries.push(makeEntry(spec.name, found, { source: 'known', processName: spec.processName }));
  }
  entries.push(makeEntry('File Explorer', 'explorer.exe', { source: 'known', launchType: 'command', processName: 'explorer.exe' }));
  entries.push(makeEntry('Calculator', 'calc.exe', { source: 'known', launchType: 'command', processName: 'CalculatorApp.exe' }));
  entries.push(makeEntry('Notepad', 'notepad.exe', { source: 'known', launchType: 'command', processName: 'notepad.exe' }));
  return entries;
}

function parseEpicManifests(manifestsDir) {
  const entries = [];
  if (!manifestsDir || !fs.existsSync(manifestsDir)) return entries;
  let files = [];
  try {
    files = fs.readdirSync(manifestsDir).filter((f) => f.toLowerCase().endsWith('.item'));
  } catch {
    return entries;
  }
  for (const file of files.slice(0, 200)) {
    try {
      const data = JSON.parse(fs.readFileSync(path.join(manifestsDir, file), 'utf8'));
      const name = data.DisplayName || data.AppName;
      if (!name) continue;
      const exeRel = String(data.LaunchExecutable || '').replace(/^[/\\]+/, '');
      const exe = exeRel && data.InstallLocation ? path.join(data.InstallLocation, exeRel) : '';
      if (exe && fs.existsSync(exe)) {
        entries.push(makeEntry(name, exe, { source: 'epic', kind: 'game', processName: path.basename(exe) }));
      } else if (data.CatalogItemId || data.AppName) {
        const id = data.CatalogItemId || data.AppName;
        entries.push(
          makeEntry(name, `com.epicgames.launcher://apps/${id}?action=launch&silent=true`, {
            source: 'epic',
            kind: 'game',
            launchType: 'uri',
          })
        );
      }
    } catch {
      // Ignore malformed manifests.
    }
  }
  return entries;
}

async function parseSteamLibraries(steamDir, sourcePlatform = process.platform) {
  const entries = [];
  if (!steamDir || !fs.existsSync(steamDir)) return entries;
  const libraryDirs = new Set([steamDir]);
  const vdfCandidates = [
    path.join(steamDir, 'steamapps', 'libraryfolders.vdf'),
    path.join(steamDir, 'config', 'libraryfolders.vdf'),
  ];
  for (const vdf of vdfCandidates) {
    try {
      const text = await fsp.readFile(vdf, 'utf8');
      for (const match of text.matchAll(/"path"\s+"([^"]+)"/g)) {
        const raw = match[1].replace(/\\\\/g, '\\').replace(/\\\//g, '/');
        if (raw && fs.existsSync(raw)) libraryDirs.add(raw);
      }
    } catch {
      // No library file here.
    }
  }
  const seen = new Set();
  for (const lib of libraryDirs) {
    const steamapps = lib.toLowerCase().endsWith('steamapps') ? lib : path.join(lib, 'steamapps');
    let files = [];
    try {
      files = (await fsp.readdir(steamapps)).filter((f) => /^appmanifest_\d+\.acf$/i.test(f));
    } catch {
      continue;
    }
    for (const file of files) {
      try {
        const text = await fsp.readFile(path.join(steamapps, file), 'utf8');
        const appid = text.match(/"appid"\s+"(\d+)"/)?.[1] || file.match(/\d+/)?.[0];
        const name = text.match(/"name"\s+"([^"]+)"/)?.[1];
        if (!appid || !name) continue;
        if (/steamworks|proton|steam linux runtime|steamvr|redistributable|steam controller/i.test(name)) continue;
        if (seen.has(appid)) continue;
        seen.add(appid);
        entries.push(
          makeEntry(name, `steam://rungameid/${appid}`, {
            source: 'steam',
            kind: 'game',
            launchType: 'uri',
          })
        );
      } catch {
        // Ignore malformed manifests.
      }
    }
  }
  return entries;
}

async function scanWindows() {
  const entries = [];
  const startMenus = [
    process.env.ProgramData ? path.join(process.env.ProgramData, 'Microsoft', 'Windows', 'Start Menu', 'Programs') : '',
    process.env.APPDATA ? path.join(process.env.APPDATA, 'Microsoft', 'Windows', 'Start Menu', 'Programs') : '',
  ].filter(Boolean);
  const shortcuts = [];
  for (const menu of startMenus) {
    const files = await walk(menu, {
      maxDepth: 4,
      limit: 200,
      filter: (name) => /\.(lnk|url)$/i.test(name),
    });
    shortcuts.push(...files);
  }
  const filteredShortcuts = shortcuts
    .filter((p) => !/uninstall|help|website|readme|documentation|release notes/i.test(path.basename(p)))
    .slice(0, 180);
  const resolved = await resolveWindowsShortcuts(filteredShortcuts);
  for (const lnk of filteredShortcuts) {
    const name = path.basename(lnk).replace(/\.(lnk|url)$/i, '').replace(/\s*-\s*Shortcut$/i, '');
    const info = resolved.get(lnk.toLowerCase());
    const targetExe = info?.target && /\.exe$/i.test(info.target) ? info.target : '';
    entries.push(
      makeEntry(name, lnk, {
        source: 'start_menu',
        processName: targetExe ? path.basename(targetExe) : '',
        icon: info?.icon || '',
      })
    );
  }
  entries.push(...knownWindowsApps());
  entries.push(...parseEpicManifests(process.env.ProgramData ? path.join(process.env.ProgramData, 'Epic', 'EpicGamesLauncher', 'Data', 'Manifests') : ''));
  const pf = process.env.ProgramFiles || 'C:\\Program Files';
  const pf86 = process.env['ProgramFiles(x86)'] || 'C:\\Program Files (x86)';
  for (const steam of [path.join(pf86, 'Steam'), path.join(pf, 'Steam')]) {
    if (fs.existsSync(steam)) {
      entries.push(...(await parseSteamLibraries(steam)));
      break;
    }
  }
  return entries;
}

/* ── Linux scanner ────────────────────────────────────────────────────────── */
function parseDesktopExec(execLine) {
  let cmd = String(execLine || '').replace(/%[fFuUdDnNickvm]/g, '').trim();
  // Drop env wrappers such as: env BAMF_DESKTOP_FILE_HINT=... command
  cmd = cmd.replace(/^env\s+(?:[A-Za-z_][A-Za-z0-9_]*=\S*\s+)+/, '');
  return cmd.trim();
}

async function scanLinux() {
  const entries = [];
  const dirs = [
    path.join(HOME, '.local', 'share', 'applications'),
    '/usr/local/share/applications',
    '/usr/share/applications',
    '/var/lib/snapd/desktop/applications',
    '/var/lib/flatpak/exports/share/applications',
    path.join(HOME, '.local', 'share', 'flatpak', 'exports', 'share', 'applications'),
  ];
  for (const dir of dirs) {
    let files = [];
    try {
      files = (await fsp.readdir(dir)).filter((f) => f.endsWith('.desktop'));
    } catch {
      continue;
    }
    for (const file of files) {
      try {
        const text = await fsp.readFile(path.join(dir, file), 'utf8');
        if (!/^Type=Application$/m.test(text)) continue;
        if (/^(NoDisplay|Hidden|Terminal)=true$/m.test(text)) continue;
        const name = text.match(/^Name=(.+)$/m)?.[1]?.trim();
        const exec = parseDesktopExec(text.match(/^Exec=(.+)$/m)?.[1]);
        if (!name || !exec) continue;
        const first = exec.match(/^"([^"]+)"|^(\S+)/);
        const bin = (first?.[1] || first?.[2] || '').split('/').pop();
        entries.push(
          makeEntry(name, exec, {
            source: dir.startsWith(HOME) ? 'applications' : 'system',
            launchType: 'command',
            processName: bin,
            icon: text.match(/^Icon=(.+)$/m)?.[1]?.trim() || '',
          })
        );
      } catch {
        // Skip unreadable desktop files.
      }
    }
  }
  for (const steam of [
    path.join(HOME, '.local', 'share', 'Steam'),
    path.join(HOME, '.steam', 'steam'),
    path.join(HOME, '.steam', 'root'),
  ]) {
    if (fs.existsSync(steam)) entries.push(...(await parseSteamLibraries(steam)));
  }
  return entries;
}

/* ── macOS scanner ────────────────────────────────────────────────────────── */
async function scanMac() {
  const entries = [];
  for (const dir of ['/Applications', path.join(HOME, 'Applications')]) {
    let items = [];
    try {
      items = await fsp.readdir(dir, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const item of items) {
      if (!item.isDirectory() || !item.name.endsWith('.app')) continue;
      const name = item.name.replace(/\.app$/i, '');
      entries.push(makeEntry(name, path.join(dir, item.name), { source: 'applications', launchType: 'app' }));
      // One level of nested apps inside folders such as "Utilities" or "Adobe".
      try {
        const nested = await fsp.readdir(path.join(dir, item.name, 'Contents'), { withFileTypes: true }).catch(() => []);
        if (nested.some((n) => n.isDirectory()) && /^[A-Z]/.test(item.name)) {
          // Regular app bundle: do not recurse.
        }
      } catch {
        // Ignore.
      }
    }
    // Utility folders directly under /Applications.
    for (const item of items) {
      if (!item.isDirectory() || !/^[A-Z]/.test(item.name) || item.name.endsWith('.app')) continue;
      const nestedDir = path.join(dir, item.name);
      const sub = await fsp.readdir(nestedDir, { withFileTypes: true }).catch(() => []);
      for (const child of sub) {
        if (child.isDirectory() && child.name.endsWith('.app')) {
          entries.push(
            makeEntry(child.name.replace(/\.app$/i, ''), path.join(nestedDir, child.name), {
              source: 'applications',
              launchType: 'app',
            })
          );
        }
      }
    }
  }
  entries.push(
    ...(await parseSteamLibraries(path.join(HOME, 'Library', 'Application Support', 'Steam'), 'darwin'))
  );
  return entries;
}

/* ── Public scanner API ───────────────────────────────────────────────────── */
let scanningPromise = null;
let scanInfo = {
  scanning: false,
  lastScan: getState('apps_last_scan', null),
  count: countApps(),
  lastError: null,
};

function dedupeApps(entries) {
  const score = { known: 100, custom: 95, applications: 85, system: 70, epic: 75, steam: 75, start_menu: 65 };
  const byName = new Map();
  for (const entry of entries.filter(Boolean)) {
    const key = norm(entry.name);
    if (!key) continue;
    const existing = byName.get(key);
    if (!existing) {
      byName.set(key, entry);
      continue;
    }
    const newScore = score[entry.source] ?? 50;
    const oldScore = score[existing.source] ?? 50;
    // Prefer direct executables over shortcuts with the same name.
    const newDirect = entry.launchType === 'path' && !/\.(lnk|url)$/i.test(entry.path);
    const oldDirect = existing.launchType === 'path' && !/\.(lnk|url)$/i.test(existing.path);
    if (newScore > oldScore || (newScore === oldScore && newDirect && !oldDirect)) byName.set(key, entry);
  }
  // Drop shortcuts that duplicate a known direct executable under a slightly different name.
  const directExeNames = new Set(
    [...byName.values()]
      .filter((e) => e.launchType === 'path' && /\.exe$/i.test(e.path) && e.source !== 'start_menu')
      .map((e) => path.basename(e.path).toLowerCase())
  );
  return [...byName.values()].filter((entry) => {
    if (entry.source !== 'start_menu' || !entry.processName) return true;
    return !directExeNames.has(entry.processName.toLowerCase());
  });
}

export async function rescanApps({ silent = false } = {}) {
  if (scanningPromise) return scanningPromise;
  scanningPromise = (async () => {
    scanInfo = { ...scanInfo, scanning: true, lastError: null };
    try {
      const raw = IS_WINDOWS ? await scanWindows() : IS_MAC ? await scanMac() : await scanLinux();
      const entries = dedupeApps(raw);
      const iso = new Date().toISOString();
      replaceScannedApps(entries, iso);
      setState('apps_last_scan', iso);
      scanInfo = { scanning: false, lastScan: iso, count: countApps(), lastError: null };
      if (!silent) {
        logActivity({
          type: 'app',
          title: 'App index updated',
          detail: `${scanInfo.count} apps and games indexed on this PC`,
          status: 'ok',
        });
      }
      return { ok: true, ...scanInfo };
    } catch (error) {
      scanInfo = { ...scanInfo, scanning: false, lastError: error.message, count: countApps() };
      logActivity({ type: 'app', title: 'App scan failed', detail: error.message, status: 'error' });
      return { ok: false, ...scanInfo, error: error.message };
    } finally {
      scanningPromise = null;
    }
  })();
  return scanningPromise;
}

export async function initializeAppIndex() {
  const last = scanInfo.lastScan ? new Date(scanInfo.lastScan).getTime() : 0;
  const stale = Date.now() - last > 12 * 60 * 60 * 1000;
  if (countApps() === 0 || stale) {
    await rescanApps({ silent: true });
  }
}

export function getScanInfo() {
  return { ...scanInfo, count: countApps() };
}

/* ── App matching and launching ───────────────────────────────────────────── */
export function findApp(query) {
  const raw = String(query || '').trim();
  const key = norm(raw);
  if (!key) return null;
  const apps = listApps();
  if (!apps.length) return null;
  const canonical = ALIASES[key];
  const targetKey = canonical ? norm(canonical) : key;
  const scoreApp = (app) => {
    const n = norm(app.name);
    if (n === targetKey) return 100;
    if (canonical && n === norm(canonical)) return 95;
    if (n.startsWith(targetKey)) return 75;
    if (n.includes(targetKey)) return 55;
    const qTokens = targetKey.split(' ');
    const nTokens = n.split(' ');
    const overlap = qTokens.filter((t) => nTokens.some((nt) => nt === t || nt.startsWith(t))).length;
    if (overlap === qTokens.length) return 45 + overlap;
    if (qTokens.length === 1 && nTokens.some((t) => t.startsWith(qTokens[0]))) return 40;
    return 0;
  };
  let best = null;
  let bestScore = 0;
  for (const app of apps) {
    let score = scoreApp(app);
    // If the user says "epic games", prefer the launcher over an unrelated game.
    if (raw.toLowerCase() === 'epic games' && /launcher/i.test(app.name)) score += 20;
    if (score > bestScore) {
      best = app;
      bestScore = score;
    }
  }
  return bestScore >= 40 ? best : null;
}

function argsFor(app) {
  if (Array.isArray(app.args) && app.args.length) return app.args;
  return splitArgsString(app.args);
}

async function launchResolved(app) {
  const args = argsFor(app);
  const cwd = app.launchType === 'path' && path.isAbsolute(app.path) && fs.existsSync(path.dirname(app.path)) ? path.dirname(app.path) : undefined;
  if (IS_WINDOWS) {
    if (app.launchType === 'command') return launchDetached(app.path, args, { windowsHide: true });
    if (app.launchType === 'uri') return launchDetached('cmd.exe', ['/d', '/c', 'start', '', app.path], { windowsHide: true });
    if (app.launchType === 'app') return openWithDefault(app.path);
    if (/\.(lnk|url)$/i.test(app.path)) {
      return launchDetached('cmd.exe', ['/d', '/c', 'start', '', app.path], { windowsHide: true });
    }
    return launchDetached(app.path, args, { cwd });
  }
  if (IS_MAC) {
    if (app.launchType === 'app') return launchDetached('open', ['-a', app.path]);
    if (app.launchType === 'uri') return openWithDefault(app.path);
    if (app.launchType === 'command') return launchDetached('/bin/sh', ['-c', app.path]);
    if (/\.app$/i.test(app.path)) return launchDetached('open', ['-a', app.path]);
    return launchDetached(app.path, args, { cwd });
  }
  // Linux and other Unix desktops.
  if (app.launchType === 'uri') return openWithDefault(app.path);
  if (app.launchType === 'command') return launchDetached('/bin/sh', ['-c', app.path]);
  if (/\.desktop$/i.test(app.path)) return launchDetached('gtk-launch', [path.basename(app.path, '.desktop')]);
  if (app.launchType === 'path' && fs.existsSync(app.path) && fs.statSync(app.path).isDirectory()) {
    return openWithDefault(app.path);
  }
  return launchDetached(app.path, args, { cwd });
}

export async function launchApp(query) {
  let app = findApp(query);
  if (!app) {
    await rescanApps({ silent: true });
    app = findApp(query);
  }
  const label = String(query || '').trim() || 'that app';
  if (!app) {
    const detail = `No indexed app or game matches "${label}"`;
    logActivity({ type: 'app', title: `Could not open ${label}`, detail, status: 'error' });
    return {
      ok: false,
      notFound: true,
      speech: `I couldn't find ${label} in the app index, sir. You can add it under Settings, Shortcuts.`,
      error: detail,
    };
  }
  try {
    await launchResolved(app);
    recordAppLaunch(app.id);
    const isGame = app.kind === 'game';
    logActivity({
      type: 'app',
      title: `${isGame ? 'Launched' : 'Opened'} ${app.name}`,
      detail: `${isGame ? 'Game' : 'Application'} · ${app.source.replace('_', ' ')}`,
      status: 'ok',
      meta: { appId: app.id, name: app.name },
    });
    return {
      ok: true,
      app: { id: app.id, name: app.name, kind: app.kind, source: app.source },
      speech: isGame ? `Launching ${app.name} now, sir.` : `Opening ${app.name} now, sir.`,
    };
  } catch (error) {
    const friendly = error.code === 'ENOENT' ? 'The indexed executable is no longer in place.' : error.message;
    logActivity({ type: 'app', title: `Could not open ${app.name}`, detail: friendly, status: 'error' });
    return {
      ok: false,
      app: { id: app.id, name: app.name },
      speech: `I couldn't open ${app.name}, sir. ${friendly}`,
      error: friendly,
    };
  }
}

export async function closeApp(query) {
  const app = findApp(query);
  const label = app?.name || String(query || '').trim();
  const key = norm(query);
  const guessed = KNOWN_PROCESS[key] || (ALIASES[key] ? KNOWN_PROCESS[ALIASES[key]] : '') || '';
  const processName = app?.processName || guessed;
  if (app && /file explorer/i.test(app.name) && IS_WINDOWS) {
    return { ok: false, speech: "File Explorer is part of the Windows shell, sir. I'd rather leave it running." };
  }
  if (!app && !guessed) {
    logActivity({ type: 'app', title: `Could not close ${label}`, detail: 'App not in index', status: 'error' });
    return { ok: false, speech: `I couldn't find ${label} in the app index, sir.` };
  }
  if (!processName) {
    logActivity({ type: 'app', title: `Could not close ${label}`, detail: 'No process name is known for this shortcut', status: 'error' });
    return {
      ok: false,
      speech: `I can't safely identify the process for ${label}, sir.`,
    };
  }
  try {
    let res;
    if (IS_WINDOWS) {
      const image = /\.exe$/i.test(processName) ? processName : `${processName}.exe`;
      if (!/^[A-Za-z0-9_. -]+$/.test(image)) throw new Error('Unsafe process name');
      res = await runProcess('taskkill.exe', ['/IM', image, '/F'], { timeoutMs: 8000 });
    } else if (IS_MAC && app?.launchType === 'app') {
      res = await runProcess('osascript', ['-e', `tell application "${label.replace(/["\\]/g, '')}" to quit`], { timeoutMs: 6000 });
      if (!res.ok) res = await runProcess('pkill', ['-x', processName], { timeoutMs: 5000 });
    } else {
      if (!/^[A-Za-z0-9_. +-]+$/.test(processName)) throw new Error('Unsafe process name');
      res = await runProcess('pkill', ['-x', processName], { timeoutMs: 5000 });
    }
    if (!res.ok) {
      const text = `${res.stderr} ${res.stdout} ${res.error}`.toLowerCase();
      const notRunning = /not found|no process|not running|no matching|could not be found/.test(text) || res.code === 1;
      const detail = notRunning ? 'No matching process is running' : compactProcessError(res);
      logActivity({ type: 'app', title: `Could not close ${label}`, detail, status: 'error' });
      return { ok: false, speech: notRunning ? `${label} doesn't appear to be running, sir.` : `I couldn't close ${label}, sir. ${detail}` };
    }
    logActivity({ type: 'app', title: `Closed ${label}`, detail: 'Process ended', status: 'ok' });
    return { ok: true, speech: `Closed ${label}, sir.` };
  } catch (error) {
    logActivity({ type: 'app', title: `Could not close ${label}`, detail: error.message, status: 'error' });
    return { ok: false, speech: `I couldn't close ${label}, sir. ${error.message}` };
  }
}

export async function listAppsForSpeech({ query = '', kind = '' } = {}) {
  const apps = listApps({ query, kind });
  logActivity({
    type: 'app',
    title: 'App index viewed',
    detail: `${apps.length} ${kind === 'game' ? 'games' : 'apps and games'} matched${query ? ` "${query}"` : ''}`,
    status: 'info',
  });
  let speech;
  if (!apps.length) {
    speech = query
      ? `I didn't find any indexed app matching ${query}, sir.`
      : `My app index is empty, sir. Open Settings, Shortcuts, and rescan the PC.`;
  } else {
    const names = apps.slice(0, 6).map((a) => a.name);
    speech = `I have ${apps.length} ${kind === 'game' ? 'games' : 'apps and games'} indexed, sir. ${names.join(', ')}${apps.length > names.length ? ', and more.' : '.'}`;
  }
  return { apps: apps.slice(0, 40), total: apps.length, speech };
}

// Safe helper for tests / scripts.
export const _test = { norm, dedupeApps, splitArgsString, projectRoot, launchResolved };
