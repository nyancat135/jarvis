# Embedded HUD assets

This folder is the compiled HUD (`frontend/` React build) plus the microphone
capture pages (`voice-capture.html`, `voice-capture.js`, `voice-worklet.js` from
`backend/public/`). `jarvis-core` embeds it with `include_dir!` and serves it
from the Rust backend, so both `jarvis-server` and `jarvis-desktop` work without
Node.js.

How to refresh it after frontend changes:

```bash
npm run build
cp frontend/dist/index.html rust/hud/index.html
cp frontend/dist/assets/* rust/hud/assets/
cp backend/public/voice-capture.html backend/public/voice-capture.js backend/public/voice-worklet.js rust/hud/
```

Font subsets: the committed CSS keeps only the 9 Latin `@font-face` rules
(Rajdhani, Orbitron, JetBrains Mono) and the matching `.woff`/`.woff2` files are
the only fonts stored here, which keeps the repository small. Cyrillic, Greek,
Devanagari and Vietnamese subsets are omitted; those glyphs use system fonts.
Other UI text is not changed.

When you refresh this folder, remove `@font-face` blocks for non-Latin subsets
from `assets/index-*.css` again (or copy all font files if repository size is
not a concern) and rebuild.
