import fsp from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';

const SKIP_DIRS = new Set([
  'node_modules', '.git', '.svn', '.hg', 'AppData', 'Library', '.cache', '.local', '.npm', '.vscode',
  '.idea', '__pycache__', 'venv', '.venv', 'System Volume Information', '$Recycle.Bin', 'Windows',
  'Program Files', 'Program Files (x86)', 'ProgramData', 'proc', 'sys', 'dev', 'run',
]);

export function defaultSearchRoots(configured = []) {
  const fromSettings = (Array.isArray(configured) ? configured : [])
    .map((p) => String(p || '').trim())
    .filter(Boolean);
  if (fromSettings.length) return fromSettings;
  const home = os.homedir();
  return [path.join(home, 'Desktop'), path.join(home, 'Documents'), path.join(home, 'Downloads'), home].filter(
    (value, index, arr) => arr.indexOf(value) === index
  );
}

async function existingRoots(roots) {
  const result = [];
  for (const root of roots) {
    try {
      const stat = await fsp.stat(root);
      if (stat.isDirectory()) result.push(path.resolve(root));
    } catch {
      // Skip missing folders.
    }
  }
  return result;
}

/**
 * Bounded breadth-first file search. It never leaves the configured roots,
 * skips noisy/system directories, and stops at a time and entry budget.
 */
export async function searchFiles(query, { roots = [], limit = 20, maxDepth = 5, timeBudgetMs = 4500 } = {}) {
  const raw = String(query || '').trim().replace(/^["']|["']$/g, '');
  if (!raw) return { query: raw, results: [], truncated: false, searched: 0 };
  const tokens = raw.toLowerCase().split(/\s+/).filter(Boolean);
  const searchRoots = await existingRoots(defaultSearchRoots(roots));
  const started = Date.now();
  const queue = searchRoots.map((root) => ({ dir: root, depth: 0 }));
  const visited = new Set(searchRoots);
  const results = [];
  let searched = 0;
  let truncated = false;

  const matches = (name) => {
    const lower = name.toLowerCase();
    return tokens.every((token) => lower.includes(token));
  };

  while (queue.length) {
    if (Date.now() - started > timeBudgetMs || searched > 18000) {
      truncated = true;
      break;
    }
    const { dir, depth } = queue.shift();
    let entries;
    try {
      entries = await fsp.readdir(dir, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const entry of entries) {
      if (Date.now() - started > timeBudgetMs) {
        truncated = true;
        break;
      }
      searched += 1;
      const fullPath = path.join(dir, entry.name);
      const lowerName = entry.name.toLowerCase();
      if (matches(entry.name) && !visited.has(fullPath) && !SKIP_DIRS.has(entry.name)) {
        let size = 0;
        let modified = null;
        try {
          const stat = await fsp.stat(fullPath);
          size = stat.size;
          modified = stat.mtime.toISOString();
        } catch {
          // Ignore unreadable entries.
        }
        const exact = lowerName === raw.toLowerCase();
        const baseStarts = lowerName.startsWith(tokens[0]);
        results.push({
          name: entry.name,
          path: fullPath,
          folder: path.basename(dir),
          isDir: entry.isDirectory(),
          size,
          modified,
          score: (exact ? 100 : 0) + (baseStarts ? 25 : 0) - depth * 3,
        });
      }
      if (entry.isDirectory() && depth < maxDepth && !SKIP_DIRS.has(entry.name) && !entry.name.startsWith('.') && !entry.isSymbolicLink()) {
        queue.push({ dir: fullPath, depth: depth + 1 });
      }
    }
  }

  results.sort((a, b) => b.score - a.score || a.name.localeCompare(b.name));
  return {
    query: raw,
    results: results.slice(0, Math.min(50, Math.max(1, limit))),
    totalFound: results.length,
    truncated,
    searched,
    elapsedMs: Date.now() - started,
    roots: searchRoots,
  };
}
