/**
 * Pure helpers for browser speech output, shared by the HUD voice pipeline.
 * The rules are the same as the web app: match the device language, wait for
 * late voices, and split long replies so Chrome does not cut them off.
 */

export function targetSpeechLang(nav) {
  const raw = String(nav || (typeof navigator !== 'undefined' ? (navigator.languages && navigator.languages[0]) || navigator.language : '') || 'en-US')
    .toLowerCase()
    .replace('_', '-');
  if (/^en-(gb|au|nz|ie|in|za)/.test(raw)) return 'en-GB';
  return 'en-US';
}

export function pickBrowserVoice(voices, nav) {
  const list = Array.isArray(voices) ? voices.filter(Boolean) : [];
  if (!list.length) return null;
  const target = targetSpeechLang(nav).toLowerCase();
  const langOf = (voice) => String(voice.lang || '').toLowerCase().replace('_', '-');
  const exact = list.filter((voice) => langOf(voice) === target);
  const english = list.filter((voice) => /^en(?:-|$)/.test(langOf(voice)));
  const pool = exact.length ? exact : english;
  if (!pool.length) return null;
  const preferences = [
    /daniel/i,
    /google uk english male/i,
    /ryan/i,
    /george/i,
    /guy/i,
    /david/i,
    /mark/i,
    /thomas/i,
    /oliver/i,
    /arthur/i,
    /male/i,
    /google us english/i,
    /google uk english/i,
    /natural/i,
  ];
  for (const pattern of preferences) {
    const hit = pool.find((voice) => pattern.test(voice.name || ''));
    if (hit) return hit;
  }
  return pool[0] || null;
}

export function chunkSpeech(text, max = 190) {
  const clean = String(text || '').replace(/\s+/g, ' ').trim();
  if (!clean) return [];
  const sentences = clean.match(/[^.!?…]+[.!?…]+["')]*|[^.!?…]+$/g) || [clean];
  const chunks = [];
  let current = '';
  for (const rawSentence of sentences) {
    let piece = rawSentence.trim();
    if (!piece) continue;
    if (`${current} ${piece}`.trim().length <= max) {
      current = `${current} ${piece}`.trim();
      continue;
    }
    if (current) chunks.push(current);
    while (piece.length > max) {
      let cut = piece.lastIndexOf(' ', max);
      if (cut < 60) cut = max;
      chunks.push(piece.slice(0, cut).trim());
      piece = piece.slice(cut).trim();
    }
    current = piece;
  }
  if (current) chunks.push(current);
  return chunks.length ? chunks : [clean.slice(0, max)];
}

export function estimateSpeechMs(text) {
  const words = String(text || '').trim().split(/\s+/).filter(Boolean).length;
  return Math.min(120000, Math.max(2600, 1400 + words * 360));
}
