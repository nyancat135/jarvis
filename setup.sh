#!/usr/bin/env bash
# J.A.R.V.I.S. — one-command setup for macOS / Linux.
# Usage:
#   ./setup.sh            install, create .env, build the HUD
#   ./setup.sh --start    same, then launch the desktop app (tray icon + global push-to-talk)
#
# Browser-only mode (also for headless servers): npm run start:web -> http://127.0.0.1:8787
set -euo pipefail

cd "$(dirname "$0")"

echo "── J.A.R.V.I.S. setup ──────────────────────────────────────────"

if ! command -v node >/dev/null 2>&1; then
  echo "Node.js is required. Install Node 22.13 or newer (https://nodejs.org)."
  exit 1
fi

node -e '
  const [major, minor] = process.versions.node.split(".").map(Number);
  if (major < 22 || (major === 22 && minor < 13)) {
    console.error(`Node ${process.versions.node} found. Node 22.13 or newer is required (built-in SQLite).`);
    process.exit(1);
  }
'

if [ ! -f .env ]; then
  cp .env.example .env
  echo "Created .env from .env.example."
  echo "Add FISH_API_KEY to .env, or enter it later in the HUD under Settings → Voice."
else
  echo ".env already exists; keeping it."
fi

echo "Installing dependencies (root, backend, frontend)…"
npm run setup

echo "Building the HUD…"
npm run build

echo ""
echo ""
echo "Setup complete."
echo "  Start the desktop app:  npm start      → tray icon, global push-to-talk, local voice input"
echo "  Browser mode instead:   npm run start:web → http://127.0.0.1:8787"
echo "  Dev mode:               npm run dev    → http://localhost:5173 (HUD) + :8787 (backend)"
echo "Add FISH_API_KEY in .env or in Settings → Voice & Wake to enable Fish Audio."
echo "The first voice command downloads Electron (if needed) and the local Whisper model (about 42 MB)."

if [ "${1:-}" = "--start" ]; then
  exec npm run desktop
fi
