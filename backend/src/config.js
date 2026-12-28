import path from 'node:path';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import dotenv from 'dotenv';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

export const backendRoot = path.resolve(__dirname, '..');
export const projectRoot = path.resolve(backendRoot, '..');

// Load the project .env first, then backend/.env. Existing process env always wins.
dotenv.config({ path: path.join(projectRoot, '.env') });
dotenv.config({ path: path.join(backendRoot, '.env') });

export const dataDir = process.env.JARVIS_DATA_DIR
  ? path.resolve(process.env.JARVIS_DATA_DIR)
  : path.join(backendRoot, 'data');
export const screenshotsDir = path.join(dataDir, 'screenshots');
export const modelsDir = path.join(dataDir, 'models');
export const dbPath = path.join(dataDir, 'jarvis.sqlite');

for (const dir of [dataDir, screenshotsDir, modelsDir]) {
  fs.mkdirSync(dir, { recursive: true });
}

export const PORT = Number(process.env.PORT || 8787);
export const HOST = process.env.HOST || '127.0.0.1';
export const IS_WINDOWS = process.platform === 'win32';
export const IS_MAC = process.platform === 'darwin';
export const IS_LINUX = process.platform === 'linux';

export function parseOrigins(value) {
  return String(value || '')
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean);
}

export const EXTRA_ORIGINS = parseOrigins(process.env.ALLOWED_ORIGINS);
