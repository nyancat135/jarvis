import { spawn } from 'node:child_process';
import fs from 'node:fs';
import fsp from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { IS_MAC, IS_WINDOWS, screenshotsDir } from '../config.js';

const MAX_CAPTURE = 220_000;

/** Run a process without a shell and return captured output. Never throws. */
export function runProcess(command, args = [], options = {}) {
  return new Promise((resolve) => {
    let child;
    const started = Date.now();
    try {
      child = spawn(command, args, {
        cwd: options.cwd || undefined,
        env: options.env ? { ...process.env, ...options.env } : process.env,
        windowsHide: true,
        detached: !!options.detached,
        stdio: ['pipe', 'pipe', 'pipe'],
      });
    } catch (error) {
      resolve({ ok: false, code: -1, stdout: '', stderr: '', error: error.message, timedOut: false });
      return;
    }

    let stdout = '';
    let stderr = '';
    let timedOut = false;
    let settled = false;
    let errorMessage = '';

    const append = (current, chunk) => (current.length > MAX_CAPTURE ? current : current + chunk.toString());
    child.stdout?.on('data', (chunk) => (stdout = append(stdout, chunk)));
    child.stderr?.on('data', (chunk) => (stderr = append(stderr, chunk)));

    const timer = setTimeout(() => {
      timedOut = true;
      try {
        if (options.detached && !IS_WINDOWS && child.pid) process.kill(-child.pid, 'SIGKILL');
        else child.kill('SIGKILL');
      } catch {
        try {
          child.kill('SIGKILL');
        } catch {
          // Ignore.
        }
      }
    }, Math.max(1000, Number(options.timeoutMs) || 30000));

    child.on('error', (error) => {
      errorMessage = error.message;
    });

    child.on('close', (code) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolve({
        ok: code === 0 && !timedOut && !errorMessage,
        code: typeof code === 'number' ? code : -1,
        stdout,
        stderr,
        error: errorMessage,
        timedOut,
        durationMs: Date.now() - started,
      });
    });

    try {
      if (options.input !== undefined && options.input !== null) child.stdin.write(String(options.input));
      child.stdin.end();
    } catch {
      // The child may have exited before reading stdin.
    }
  });
}

export function stripAnsi(text = '') {
  // eslint-disable-next-line no-control-regex
  return String(text).replace(/\u001b\[[0-9;?]*[ -/]*[@-~]/g, '').replace(/\r\n/g, '\n').trim();
}

export function oneLine(text = '', max = 320) {
  const clean = stripAnsi(text).replace(/\s+/g, ' ').trim();
  if (clean.length <= max) return clean;
  return `${clean.slice(0, max - 1).trimEnd()}…`;
}

export function compactProcessError(result) {
  if (!result) return 'Unknown error';
  if (result.error) return result.error;
  if (result.timedOut) return 'The command timed out';
  const message = oneLine(result.stderr || result.stdout || `exit code ${result.code}`, 260);
  return message || `exit code ${result.code}`;
}

/* ── Shell ────────────────────────────────────────────────────────────────── */
const DANGEROUS_PATTERNS = [
  /\brm\s+(-[a-z]*[rf][a-z]*\s+)?/i,
  /\brmdir\b/i,
  /\brd\s+\/s\b/i,
  /\bdel\s+(\/[a-z]\s+)*\S/i,
  /\berase\b/i,
  /\bformat\s+[a-z]:/i,
  /\bdiskpart\b/i,
  /\bfdisk\b/i,
  /\bmkfs(\.\w+)?\b/i,
  /\bdd\s+if=/i,
  /\b(shutdown|reboot|poweroff|halt)\b/i,
  /\b(restart-computer|stop-computer)\b/i,
  /\breg(\.exe)?\s+delete\b/i,
  /\bremove-item\b/i,
  /\b(clear-disk|initialize-disk|format-volume)\b/i,
  /\bbcdedit\b/i,
  /\bcipher\s+\/w/i,
  /\bicacls\b/i,
  /\btakeown\b/i,
  /\b(taskkill|stop-process|killall|pkill)\b/i,
  /\bchmod\s+-R\b/i,
  /\bchown\s+-R\b/i,
  /\b(curl|wget)\b[^|]*\|\s*(ba)?sh/i,
  /\binvoke-expression\b|\biex\b/i,
  />\s*\/dev\/sd/i,
];

export function isDangerousCommand(command = '') {
  return DANGEROUS_PATTERNS.some((re) => re.test(command));
}

function shellInvocation(shellHint, command) {
  const hint = String(shellHint || '').toLowerCase();
  const isWin = IS_WINDOWS;
  if (hint === 'cmd' && isWin) return { cmd: 'cmd.exe', args: ['/d', '/s', '/c', command] };
  if (hint === 'powershell' || hint === 'pwsh') {
    return {
      cmd: isWin ? 'powershell.exe' : 'pwsh',
      args: ['-NoProfile', '-NonInteractive', '-Command', command],
    };
  }
  if (hint === 'bash' || hint === 'zsh' || hint === 'sh') {
    if (isWin) {
      const found = ['bash.exe'].find((exe) => {
        try {
          return process.env.PATH?.toLowerCase().includes('git');
        } catch {
          return false;
        }
      });
      return { cmd: found || 'bash', args: ['-c', command] };
    }
    return { cmd: hint, args: ['-c', command] };
  }
  if (isWin) return { cmd: 'powershell.exe', args: ['-NoProfile', '-NonInteractive', '-Command', command] };
  return { cmd: 'bash', args: ['-c', command] };
}

export async function runShell(command, shellHint = '', { timeoutMs = 30000 } = {}) {
  const cmd = String(command || '').trim();
  if (!cmd) return { ok: false, stdout: '', stderr: '', exitCode: -1, timedOut: false, shell: '', speech: 'There was no command to run, sir.' };
  const invocation = shellInvocation(shellHint, cmd);
  const result = await runProcess(invocation.cmd, invocation.args, {
    timeoutMs: Math.min(60000, Math.max(2000, Number(timeoutMs) || 30000)),
    detached: !IS_WINDOWS,
    env: !IS_WINDOWS ? { ...process.env, TERM: 'dumb', NO_COLOR: '1' } : undefined,
  });
  const stdout = stripAnsi(result.stdout);
  const stderr = stripAnsi(result.stderr);
  return {
    ok: result.ok,
    stdout,
    stderr,
    exitCode: result.code,
    timedOut: result.timedOut,
    error: result.error || '',
    shell: invocation.cmd,
    speech: result.ok
      ? stdout
        ? `Done, sir. ${oneLine(stdout, 360)}`
        : 'Done, sir.'
      : `The command failed, sir. ${oneLine(stderr || stdout || result.error || 'Unknown error', 260)}`,
  };
}

/* ── Detached application / URL launching ─────────────────────────────────── */
export function launchDetached(command, args = [], options = {}) {
  return new Promise((resolve, reject) => {
    let child;
    try {
      child = spawn(command, args, {
        cwd: options.cwd || undefined,
        detached: true,
        stdio: 'ignore',
        windowsHide: options.windowsHide ?? true,
        shell: false,
      });
    } catch (error) {
      reject(error);
      return;
    }
    let settled = false;
    child.once('error', (error) => {
      if (settled) return;
      settled = true;
      reject(error);
    });
    child.once('spawn', () => {
      if (settled) return;
      settled = true;
      child.unref();
      resolve(child.pid);
    });
  });
}

export function openWithDefault(target, { windowsVerbs = true } = {}) {
  if (IS_WINDOWS) {
    // start "" "<target>" lets Windows resolve URLs, protocols, and shortcuts.
    return launchDetached('cmd.exe', ['/d', '/c', 'start', '', target], { windowsHide: true });
  }
  if (IS_MAC) return launchDetached('open', [target]);
  return launchDetached('xdg-open', [target]);
}

export function validateUrl(raw) {
  const text = String(raw || '').trim();
  if (!text) throw new Error('No URL was given.');
  const withProtocol = /^[a-z][a-z0-9+.-]*:\/\//i.test(text) ? text : `https://${text}`;
  let url;
  try {
    url = new URL(withProtocol);
  } catch {
    throw new Error('That does not look like a valid address.');
  }
  if (!['http:', 'https:'].includes(url.protocol)) throw new Error('Only http and https addresses are allowed.');
  return url;
}

export async function openUrl(raw) {
  const url = validateUrl(raw);
  await openWithDefault(url.href);
  return { url: url.href, domain: url.hostname.replace(/^www\./, '') };
}

/* ── Volume / brightness ──────────────────────────────────────────────────── */
export async function setVolume(action = 'up') {
  const act = ['up', 'down', 'mute'].includes(action) ? action : 'up';
  if (IS_WINDOWS) {
    const vk = act === 'mute' ? '0xAD' : act === 'down' ? '0xAE' : '0xAF';
    const steps = act === 'mute' ? 1 : 5;
    const script = [
      "$sig = '[DllImport(\"user32.dll\")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);'",
      '$u = Add-Type -MemberDefinition $sig -Name JarvisKeys -Namespace Jarvis -PassThru',
      `$vk = ${vk}; for ($i = 0; $i -lt ${steps}; $i++) { $u::keybd_event($vk, 0, 0, [UIntPtr]::Zero); $u::keybd_event($vk, 0, 2, [UIntPtr]::Zero); Start-Sleep -Milliseconds 45 }`,
    ].join('; ');
    const res = await runProcess('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], { timeoutMs: 12000 });
    if (!res.ok) throw new Error(`Could not change the volume: ${compactProcessError(res)}`);
    return { action: act };
  }
  if (IS_MAC) {
    const script =
      act === 'mute'
        ? 'set volume output muted not (output volume muted)'
        : `set volume output volume ((output volume of (get volume settings)) ${act === 'up' ? '+' : '-'} 10)`;
    const res = await runProcess('osascript', ['-e', script], { timeoutMs: 8000 });
    if (!res.ok) throw new Error(`Could not change the volume: ${compactProcessError(res)}`);
    return { action: act };
  }
  const attempts =
    act === 'mute'
      ? [
          ['pactl', ['set-sink-mute', '@DEFAULT_SINK@', 'toggle']],
          ['amixer', ['-q', 'sset', 'Master', 'toggle']],
        ]
      : [
          ['pactl', ['set-sink-volume', '@DEFAULT_SINK@', act === 'up' ? '+5%' : '-5%']],
          ['amixer', ['-q', 'sset', 'Master', act === 'up' ? '5%+' : '5%-']],
        ];
  for (const [cmd, args] of attempts) {
    const res = await runProcess(cmd, args, { timeoutMs: 5000 });
    if (res.ok) return { action: act };
    if (res.error && res.error.includes('ENOENT')) continue;
    throw new Error(`Could not change the volume: ${compactProcessError(res)}`);
  }
  throw new Error('No volume controller is available. Install pactl (PipeWire/PulseAudio) or amixer.');
}

export async function setBrightness({ action = 'up', level } = {}) {
  const act = ['up', 'down', 'set'].includes(action) ? action : 'up';
  const parsedLevel = level === undefined || level === null ? null : Math.max(0, Math.min(100, Math.round(Number(level))));
  if (act === 'set' && !Number.isFinite(parsedLevel)) throw new Error('Brightness level must be between 0 and 100.');

  if (IS_WINDOWS) {
    const delta = act === 'up' ? 10 : -10;
    const script =
      act === 'set'
        ? `$b = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction Stop; $b | ForEach-Object { $_.WmiSetBrightness(1, ${parsedLevel}) }; Write-Output ${parsedLevel}`
        : `$c = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction Stop | Select-Object -First 1 -ExpandProperty CurrentBrightness; $n = [Math]::Max(0, [Math]::Min(100, [int]$c + (${delta}))); (Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction Stop) | ForEach-Object { $_.WmiSetBrightness(1, $n) }; Write-Output $n`;
    const res = await runProcess('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], { timeoutMs: 12000 });
    if (!res.ok) throw new Error(`Could not change the brightness: ${compactProcessError(res)}`);
    const value = Number(oneLine(res.stdout, 10));
    return { action: act, level: Number.isFinite(value) ? value : parsedLevel };
  }

  if (IS_MAC) {
    const args = act === 'set' ? [String(parsedLevel / 100)] : [act === 'up' ? '+0.1' : '-0.1'];
    const res = await runProcess('brightness', args, { timeoutMs: 6000 });
    if (res.ok) return { action: act, level: parsedLevel };
    throw new Error('The brightness command line tool is not available. Install it with brew install brightness.');
  }

  const spec = act === 'set' ? `${parsedLevel}%` : act === 'up' ? '10%+' : '10%-';
  const res = await runProcess('brightnessctl', ['set', spec], { timeoutMs: 6000 });
  if (res.ok) return { action: act, level: parsedLevel };
  if (res.error && res.error.includes('ENOENT')) {
    throw new Error('brightnessctl is not installed. Install it with sudo apt install brightnessctl.');
  }
  throw new Error(`Could not change the brightness: ${compactProcessError(res)}`);
}

/* ── Lock screen ──────────────────────────────────────────────────────────── */
export async function lockScreen() {
  if (IS_WINDOWS) {
    const res = await runProcess('rundll32.exe', ['user32.dll,LockWorkStation'], { timeoutMs: 5000 });
    if (!res.ok) throw new Error(`Could not lock the screen: ${compactProcessError(res)}`);
    return { locked: true };
  }
  if (IS_MAC) {
    const helper = '/System/Library/CoreServices/Menu Extras/User.menu/Contents/Resources/CGSession';
    if (fs.existsSync(helper)) {
      const res = await runProcess(helper, ['-suspend'], { timeoutMs: 5000 });
      if (res.ok) return { locked: true };
    }
    const res = await runProcess('osascript', ['-e', 'tell application "System Events" to keystroke "q" using {control down, command down}'], { timeoutMs: 6000 });
    if (res.ok) return { locked: true };
    throw new Error(`Could not lock the screen: ${compactProcessError(res)}`);
  }
  const attempts = [
    ['loginctl', ['lock-session']],
    ['xdg-screensaver', ['lock']],
    ['gnome-screensaver-command', ['-l']],
  ];
  let last = null;
  for (const [cmd, args] of attempts) {
    const res = await runProcess(cmd, args, { timeoutMs: 5000 });
    last = res;
    if (res.ok) return { locked: true };
    if (res.error && res.error.includes('ENOENT')) continue;
  }
  throw new Error(`Could not lock the screen: ${compactProcessError(last)}`);
}

/* ── Screenshot ───────────────────────────────────────────────────────────── */
export async function takeScreenshot() {
  const stamp = new Date().toISOString().replace(/[:.]/g, '-');
  const filename = `screenshot-${stamp}.png`;
  const filePath = path.join(screenshotsDir, filename);

  let lastError = '';
  if (IS_WINDOWS) {
    const script = [
      'Add-Type -AssemblyName System.Windows.Forms',
      'Add-Type -AssemblyName System.Drawing',
      '$bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds',
      '$bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height',
      '$g = [System.Drawing.Graphics]::FromImage($bmp)',
      '$g.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)',
      `$bmp.Save('${filePath.replace(/'/g, "''")}', [System.Drawing.Imaging.ImageFormat]::Png)`,
      '$g.Dispose(); $bmp.Dispose()',
    ].join('; ');
    const res = await runProcess('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], { timeoutMs: 15000 });
    if (!res.ok) lastError = compactProcessError(res);
  } else if (IS_MAC) {
    const res = await runProcess('screencapture', ['-x', filePath], { timeoutMs: 15000 });
    if (!res.ok) lastError = compactProcessError(res);
  } else {
    const attempts = [];
    if (process.env.WAYLAND_DISPLAY) attempts.push(['grim', [filePath]]);
    attempts.push(
      ['gnome-screenshot', ['-f', filePath]],
      ['spectacle', ['-b', '-n', '-o', filePath]],
      ['scrot', ['-o', filePath]],
      ['import', ['-window', 'root', filePath]]
    );
    for (const [cmd, args] of attempts) {
      const res = await runProcess(cmd, args, { timeoutMs: 12000 });
      if (res.ok) {
        lastError = '';
        break;
      }
      lastError = res.error?.includes('ENOENT') ? '' : compactProcessError(res);
    }
    if (!lastError) lastError = 'No screenshot tool was found. Install scrot, gnome-screenshot, or grim.';
  }

  try {
    const stat = await fsp.stat(filePath);
    if (stat.size < 100) throw new Error('The screenshot file was empty.');
  } catch {
    throw new Error(lastError || 'The screenshot could not be saved. Is a desktop session running?');
  }
  return { filename, filePath, url: `/api/screenshots/${filename}`, size: (await fsp.stat(filePath)).size };
}

/* ── Clipboard ────────────────────────────────────────────────────────────── */
export async function readClipboard() {
  let attempts;
  if (IS_WINDOWS) {
    attempts = [['powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', 'Get-Clipboard -Raw']]];
  } else if (IS_MAC) {
    attempts = [['pbpaste', []]];
  } else {
    attempts = [];
    if (process.env.WAYLAND_DISPLAY) attempts.push(['wl-paste', ['--no-newline']]);
    attempts.push(['xclip', ['-selection', 'clipboard', '-o']], ['xsel', ['--clipboard', '--output']]);
  }
  let last = null;
  for (const [cmd, args] of attempts) {
    const res = await runProcess(cmd, args, { timeoutMs: 6000 });
    last = res;
    if (res.ok) return res.stdout.replace(/\r\n/g, '\n');
    if (res.error && res.error.includes('ENOENT')) continue;
    throw new Error(`Could not read the clipboard: ${compactProcessError(res)}`);
  }
  throw new Error('No clipboard tool is available. Install xclip or wl-clipboard.');
}

export async function writeClipboard(text) {
  const value = String(text ?? '');
  let attempts;
  if (IS_WINDOWS) {
    attempts = [
      [
        'powershell.exe',
        [
          '-NoProfile',
          '-NonInteractive',
          '-Command',
          '[Console]::InputEncoding = [System.Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())',
        ],
        value,
      ],
    ];
  } else if (IS_MAC) {
    attempts = [['pbcopy', [], value]];
  } else {
    attempts = [];
    if (process.env.WAYLAND_DISPLAY) attempts.push(['wl-copy', [], value]);
    attempts.push(['xclip', ['-selection', 'clipboard'], value], ['xsel', ['--clipboard', '--input'], value]);
  }
  let last = null;
  for (const [cmd, args, input] of attempts) {
    const res = await runProcess(cmd, args, { input, timeoutMs: 6000 });
    last = res;
    if (res.ok) return { length: value.length };
    if (res.error && res.error.includes('ENOENT')) continue;
    throw new Error(`Could not write to the clipboard: ${compactProcessError(res)}`);
  }
  throw new Error('No clipboard tool is available. Install xclip or wl-clipboard.');
}

/* ── System info ──────────────────────────────────────────────────────────── */
export function getSystemInfo() {
  const now = new Date();
  const memory = os.totalmem();
  return {
    platform: process.platform,
    release: os.release(),
    hostname: os.hostname(),
    username: os.userInfo().username,
    time: now.toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit' }),
    date: now.toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric', year: 'numeric' }),
    iso: now.toISOString(),
    uptimeSeconds: Math.round(os.uptime()),
    totalMemoryGb: Math.round((memory / 1024 ** 3) * 10) / 10,
    freeMemoryGb: Math.round((os.freemem() / 1024 ** 3) * 10) / 10,
    cpuCount: os.cpus().length,
    cpuModel: os.cpus()[0]?.model?.trim() || 'Unknown CPU',
    home: os.homedir(),
  };
}
