/**
 * Convert a reply into clean, spoken-audio-friendly text.
 * Removes markdown, raw URLs, code blocks, emoji, and list symbols.
 */
export function sanitizeSpokenText(input = '') {
  let text = String(input ?? '');

  // Fenced code blocks: speak a short placeholder instead of code.
  text = text.replace(/```[\s\S]*?```/g, ' I have the code ready for you. ');
  text = text.replace(/`([^`]+)`/g, '$1');

  // Markdown links → label only. Raw URLs are never read aloud.
  text = text.replace(/\[([^\]]+)\]\((?:https?:\/\/|mailto:)[^)]+\)/gi, '$1');
  text = text.replace(/\b(?:https?:\/\/|www\.)[^\s<>()"']+/gi, 'the link');
  text = text.replace(/\bmailto:[^\s<>()"']+/gi, 'the email link');
  text = text.replace(/\b[\w.+-]+@[\w.-]+\.[a-z]{2,}\b/gi, (match) => {
    const local = match.split('@')[0].replace(/[._-]+/g, ' ');
    return local;
  });

  // Markdown headings, bullets, numbers, emphasis, tables, block quotes.
  text = text.replace(/^#{1,6}\s+/gm, '');
  text = text.replace(/^\s*[-*+•●▪◦]\s+/gm, '');
  text = text.replace(/^\s*\d+[.)]\s+/gm, '');
  text = text.replace(/^\s*>\s?/gm, '');
  text = text.replace(/^\s*\|.*\|\s*$/gm, '');
  text = text.replace(/[*_~#|]+/g, ' ');
  text = text.replace(/<\/?[a-z][^>]*>/gi, ' ');

  // Emoji and pictographs.
  text = text.replace(/[\u{1F000}-\u{1FAFF}\u{2600}-\u{27BF}\u{FE0F}\u{200D}]/gu, '');

  // HTML entities and spacing.
  text = text
    .replace(/&amp;/g, 'and')
    .replace(/&nbsp;/g, ' ')
    .replace(/&quot;/g, '"')
    .replace(/&#39;|&apos;/g, "'")
    .replace(/&lt;/g, 'less than')
    .replace(/&gt;/g, 'greater than');

  // Arrows and separators read awkwardly. Turn them into pauses.
  text = text
    .replace(/\s*(?:→|=>|->|—|–)\s*/g, ', ')
    .replace(/\s*\n+\s*/g, '. ')
    .replace(/\s{2,}/g, ' ')
    .replace(/\.(\s*\.)+/g, '.')
    .replace(/\s+([,.!?;:])/g, '$1')
    .trim();

  // If the reply ends without punctuation, add a soft stop for TTS pacing.
  if (text && !/[.!?…"')\]]$/.test(text)) text += '.';
  return text.replace(/^\.\s*/, '').replace(/\.\s*\./g, '.');
}

export function truncateSpeech(text, max = 360) {
  const clean = String(text || '').trim();
  if (clean.length <= max) return clean;
  const slice = clean.slice(0, max);
  const lastStop = Math.max(slice.lastIndexOf('. '), slice.lastIndexOf('! '), slice.lastIndexOf('? '));
  if (lastStop > max * 0.45) return slice.slice(0, lastStop + 1).trim();
  return `${slice.slice(0, max - 1).trimEnd()}…`;
}

/**
 * Split spoken text into parts that can be synthesized in parallel.
 * The first part stays short so audio can start sooner on slow models; every
 * part ends on a sentence, clause, or word boundary. Short text stays as one part.
 */
export function splitSpeechParts(input = '', { firstMax = 110, partMax = 280 } = {}) {
  const text = String(input || '').replace(/\s+/g, ' ').trim();
  if (!text) return [];
  if (text.length <= firstMax) return [text];

  // Sentences: punctuation followed by whitespace or the end of the text.
  // Dots inside "J.A.R.V.I.S." or "8:20" are not boundaries.
  const sentences = [];
  let start = 0;
  for (let i = 0; i < text.length; i += 1) {
    const ch = text[i];
    if (ch !== '.' && ch !== '!' && ch !== '?' && ch !== '…') continue;
    let j = i + 1;
    while (j < text.length && /[.!?…"')\]]/.test(text[j])) j += 1;
    if (j >= text.length || /\s/.test(text[j])) {
      const sentence = text.slice(start, j).trim();
      if (sentence) sentences.push(sentence);
      start = j;
      i = j - 1;
    }
  }
  const tail = text.slice(start).trim();
  if (tail) sentences.push(tail);

  // Long sentences: split at commas, semicolons, and colons followed by a space,
  // then at word boundaries as a last resort.
  const segments = [];
  const addSegment = (piece) => {
    const clean = piece.trim();
    if (clean) segments.push(clean);
  };
  const splitWords = (piece, max) => {
    let current = '';
    for (const word of piece.split(/\s+/)) {
      if (current && `${current} ${word}`.length > max) {
        addSegment(current);
        current = word;
      } else {
        current = current ? `${current} ${word}` : word;
      }
    }
    addSegment(current);
  };
  for (const sentence of sentences) {
    if (sentence.length <= partMax) {
      addSegment(sentence);
      continue;
    }
    const clauses = [];
    let clauseStart = 0;
    for (let i = 0; i < sentence.length; i += 1) {
      const ch = sentence[i];
      if ((ch === ',' || ch === ';' || ch === ':') && /\s/.test(sentence[i + 1] || ' ')) {
        clauses.push(sentence.slice(clauseStart, i + 1));
        clauseStart = i + 1;
      }
    }
    clauses.push(sentence.slice(clauseStart));
    for (const clause of clauses) {
      const clean = clause.trim();
      if (!clean) continue;
      if (clean.length > partMax) splitWords(clean, partMax);
      else segments.push(clean);
    }
  }

  // Group segments. The first part targets firstMax; later parts target partMax.
  const parts = [];
  const queue = [...segments];
  while (queue.length) {
    const limit = parts.length === 0 ? firstMax : partMax;
    const segment = queue.shift();
    if (parts.length === 0 && segment.length > limit) {
      // Break the first overlong segment at the last clause boundary (or word
      // boundary) so the first part stays short and ends on a natural pause.
      let at = -1;
      for (const mark of [', ', '; ', ': ']) {
        const index = segment.lastIndexOf(mark, limit);
        if (index >= 0 && index + 1 > at) at = index + 1;
      }
      if (at <= limit * 0.4) {
        const cut = segment.lastIndexOf(' ', limit);
        at = cut > limit * 0.4 ? cut : limit;
      }
      const head = segment.slice(0, at).trim();
      const rest = segment.slice(at).trim();
      if (head) parts.push(head);
      if (rest) queue.unshift(rest);
      continue;
    }
    let current = segment;
    while (queue.length && `${current} ${queue[0]}`.length <= limit) current = `${current} ${queue.shift()}`;
    parts.push(current);
  }
  return parts;
}

export function stripThinkingTags(text = '') {
  return String(text)
    .replace(/<think(?:ing)?>[\s\S]*?<\/think(?:ing)?>/gi, '')
    .replace(/^[\s\S]*?<\/think>/i, '')
    .trim();
}
