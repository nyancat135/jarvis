# J.A.R.V.I.S. — one-command setup for Windows (PowerShell).
# Usage:
#   .\setup.ps1            install, create .env, build the HUD
#   .\setup.ps1 -Start     same, then launch the desktop app (tray icon + global push-to-talk)
#
# Browser-only mode (also for headless servers): npm run start:web -> http://127.0.0.1:8787
param(
  [switch]$Start
)

$ErrorActionPreference = "Stop"
Set-Location -Path $PSScriptRoot

Write-Host "── J.A.R.V.I.S. setup ──────────────────────────────────────────"

if (-not (Get-Command node -ErrorAction SilentlyContinue)) {
  Write-Host "Node.js is required. Install Node 22.13 or newer from https://nodejs.org."
  exit 1
}

node -e @'
  const [major, minor] = process.versions.node.split(".").map(Number);
  if (major < 22 || (major === 22 && minor < 13)) {
    console.error(`Node ${process.versions.node} found. Node 22.13 or newer is required (built-in SQLite).`);
    process.exit(1);
  }
'@
if ($LASTEXITCODE -ne 0) { exit 1 }

if (-not (Test-Path ".env")) {
  Copy-Item ".env.example" ".env"
  Write-Host "Created .env from .env.example."
  Write-Host "Add FISH_API_KEY to .env, or enter it later in the HUD under Settings -> Voice."
} else {
  Write-Host ".env already exists; keeping it."
}

Write-Host "Installing dependencies (root, backend, frontend)..."
npm run setup
if ($LASTEXITCODE -ne 0) { exit 1 }

Write-Host "Building the HUD..."
npm run build
if ($LASTEXITCODE -ne 0) { exit 1 }

Write-Host ""
Write-Host "Setup complete."
Write-Host "  Start the desktop app:  npm start      -> tray icon, global push-to-talk, local voice input"
Write-Host "  Browser mode instead:   npm run start:web -> http://127.0.0.1:8787"
Write-Host "  Dev mode:               npm run dev    -> http://localhost:5173 (HUD) + :8787 (backend)"
Write-Host "Add FISH_API_KEY in .env or in Settings -> Voice & Wake to enable Fish Audio."
Write-Host "The first voice command downloads Electron (if needed) and the local Whisper model (about 42 MB)."

if ($Start) {
  npm run desktop
}
