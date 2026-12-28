//! Spoken-text helpers ported from `backend/src/text.js`.

use regex::Regex;
use std::sync::OnceLock;

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid regex"))
}

/// Convert a reply into clean, spoken-audio-friendly text.
pub fn sanitize_spoken_text(input: &str) -> String {
    static FENCE: OnceLock<Regex> = OnceLock::new();
    static INLINE: OnceLock<Regex> = OnceLock::new();
    static LINK: OnceLock<Regex> = OnceLock::new();
    static URL: OnceLock<Regex> = OnceLock::new();
    static MAILTO: OnceLock<Regex> = OnceLock::new();
    static EMAIL: OnceLock<Regex> = OnceLock::new();
    static HEADING: OnceLock<Regex> = OnceLock::new();
    static BULLET: OnceLock<Regex> = OnceLock::new();
    static NUMBERED: OnceLock<Regex> = OnceLock::new();
    static QUOTE: OnceLock<Regex> = OnceLock::new();
    static TABLE: OnceLock<Regex> = OnceLock::new();
    static EMPHASIS: OnceLock<Regex> = OnceLock::new();
    static HTML: OnceLock<Regex> = OnceLock::new();
    static EMOJI: OnceLock<Regex> = OnceLock::new();
    static ARROWS: OnceLock<Regex> = OnceLock::new();
    static NEWLINES: OnceLock<Regex> = OnceLock::new();
    static SPACES: OnceLock<Regex> = OnceLock::new();
    static DOTS: OnceLock<Regex> = OnceLock::new();
    static SPACE_PUNCT: OnceLock<Regex> = OnceLock::new();
    static LEADING_DOT: OnceLock<Regex> = OnceLock::new();
    static DOUBLE_DOT: OnceLock<Regex> = OnceLock::new();
    static LOCAL_SEP: OnceLock<Regex> = OnceLock::new();

    let mut text = input.to_string();

    // Fenced code blocks: speak a short placeholder instead of code.
    text = re(&FENCE, r#"(?s)```.*?```"#).replace_all(&text, " I have the code ready for you. ").into_owned();
    text = re(&INLINE, r"`([^`]+)`").replace_all(&text, "$1").into_owned();

    // Markdown links -> label only. Raw URLs are never read aloud.
    text = re(&LINK, r"(?i)\[([^\]]+)\]\((?:https?://|mailto:)[^)]+\)").replace_all(&text, "$1").into_owned();
    text = re(&URL, r#"(?i)\b(?:https?://|www\.)[^\s<>()"']+"#).replace_all(&text, "the link").into_owned();
    text = re(&MAILTO, r#"(?i)\bmailto:[^\s<>()"']+"#).replace_all(&text, "the email link").into_owned();
    text = re(&EMAIL, r"(?i)\b[\w.+-]+@[\w.-]+\.[a-z]{2,}\b")
        .replace_all(&text, |caps: &regex::Captures| {
            let full = &caps[0];
            let local = full.split('@').next().unwrap_or("");
            re(&LOCAL_SEP, r"[._-]+").replace_all(local, " ").into_owned()
        })
        .into_owned();

    // Markdown headings, bullets, numbers, emphasis, tables, block quotes.
    text = re(&HEADING, r"(?m)^#{1,6}\s+").replace_all(&text, "").into_owned();
    text = re(&BULLET, r"(?m)^\s*[-*+•●▪◦]\s+").replace_all(&text, "").into_owned();
    text = re(&NUMBERED, r"(?m)^\s*\d+[.)]\s+").replace_all(&text, "").into_owned();
    text = re(&QUOTE, r"(?m)^\s*>\s?").replace_all(&text, "").into_owned();
    text = re(&TABLE, r"(?m)^\s*\|.*\|\s*$").replace_all(&text, "").into_owned();
    text = re(&EMPHASIS, r"[*_~#|]+").replace_all(&text, " ").into_owned();
    text = re(&HTML, r"(?i)</?[a-z][^>]*>").replace_all(&text, " ").into_owned();

    // Emoji and pictographs.
    text = re(&EMOJI, "[\u{1F000}-\u{1FAFF}\u{2600}-\u{27BF}\u{FE0F}\u{200D}]")
        .replace_all(&text, "")
        .into_owned();

    // HTML entities and spacing.
    text = text
        .replace("&amp;", "and")
        .replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "less than")
        .replace("&gt;", "greater than");

    // Arrows and separators read awkwardly. Turn them into pauses.
    text = re(&ARROWS, r"\s*(?:→|=>|->|—|–)\s*").replace_all(&text, ", ").into_owned();
    text = re(&NEWLINES, r"\s*\n+\s*").replace_all(&text, ". ").into_owned();
    text = re(&SPACES, r"\s{2,}").replace_all(&text, " ").into_owned();
    text = re(&DOTS, r"\.(\s*\.)+").replace_all(&text, ".").into_owned();
    text = re(&SPACE_PUNCT, r"\s+([,.!?;:])").replace_all(&text, "$1").into_owned();
    text = text.trim().to_string();

    // If the reply ends without punctuation, add a soft stop for TTS pacing.
    let last = text.chars().last();
    if let Some(ch) = last {
        if !".!?…\"')]}".contains(ch) {
            text.push('.');
        }
    }
    text = re(&LEADING_DOT, r"^\.\s*").replace(&text, "").into_owned();
    text = re(&DOUBLE_DOT, r"\.\s*\.").replace_all(&text, ".").into_owned();
    text
}

/// Cut spoken text at a sentence boundary near `max` characters.
pub fn truncate_speech(text: &str, max: usize) -> String {
    let clean = text.trim();
    let chars: Vec<char> = clean.chars().collect();
    if chars.len() <= max {
        return clean.to_string();
    }
    let slice: String = chars[..max].iter().collect();
    let mut last_stop: Option<usize> = None;
    for mark in [". ", "! ", "? "] {
        if let Some(index) = slice.rfind(mark) {
            last_stop = Some(last_stop.map_or(index, |current| current.max(index)));
        }
    }
    if let Some(index) = last_stop {
        let boundary_chars = slice.chars().count();
        if index > 0 && index * 10 > max * 5 {
            // `rfind` returns a byte index; convert safely for ASCII boundary.
            let head: String = slice.chars().take(index + 1).collect();
            if !head.is_empty() && head.len() <= boundary_chars * 4 {
                return head.trim().to_string();
            }
        }
    }
    let head: String = chars[..max.saturating_sub(1)].iter().collect();
    format!("{}…", head.trim_end())
}

fn trim_chars(slice: &[char]) -> Vec<char> {
    let mut start = 0;
    let mut end = slice.len();
    while start < end && slice[start].is_whitespace() {
        start += 1;
    }
    while end > start && slice[end - 1].is_whitespace() {
        end -= 1;
    }
    slice[start..end].to_vec()
}

fn chars_to_string(chars: &[char]) -> String {
    chars.iter().collect()
}

/// Split spoken text into parts that can be synthesized in parallel.
/// The first part stays short so audio can start sooner on slow models.
pub fn split_speech_parts(input: &str, first_max: usize, part_max: usize) -> Vec<String> {
    let collapsed: Vec<&str> = input.split_whitespace().collect();
    let text = collapsed.join(" ");
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    if chars.len() <= first_max {
        return vec![text];
    }

    // Sentences: punctuation followed by whitespace or the end of the text.
    let mut sentences: Vec<Vec<char>> = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if !matches!(ch, '.' | '!' | '?' | '…') {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < chars.len() && matches!(chars[j], '.' | '!' | '?' | '…' | '"' | '\'' | ')' | ']') {
            j += 1;
        }
        if j >= chars.len() || chars[j].is_whitespace() {
            let sentence = trim_chars(&chars[start..j]);
            if !sentence.is_empty() {
                sentences.push(sentence);
            }
            start = j;
            i = j;
        } else {
            i += 1;
        }
    }
    let tail = trim_chars(&chars[start..]);
    if !tail.is_empty() {
        sentences.push(tail);
    }

    // Long sentences: split at commas, semicolons, and colons followed by a space,
    // then at word boundaries as a last resort.
    let mut segments: Vec<Vec<char>> = Vec::new();
    let split_words = |piece: &[char], segments: &mut Vec<Vec<char>>| {
        let text: String = piece.iter().collect();
        let mut current = String::new();
        for word in text.split_whitespace() {
            let candidate_len = if current.is_empty() { word.chars().count() } else { current.chars().count() + 1 + word.chars().count() };
            if !current.is_empty() && candidate_len > part_max {
                segments.push(current.chars().collect());
                current = word.to_string();
            } else if current.is_empty() {
                current = word.to_string();
            } else {
                current.push(' ');
                current.push_str(word);
            }
        }
        if !current.is_empty() {
            segments.push(current.chars().collect());
        }
    };
    for sentence in &sentences {
        if sentence.len() <= part_max {
            segments.push(sentence.clone());
            continue;
        }
        let mut clauses: Vec<Vec<char>> = Vec::new();
        let mut clause_start = 0usize;
        for (index, ch) in sentence.iter().enumerate() {
            let next_is_space = sentence.get(index + 1).map(|c| c.is_whitespace()).unwrap_or(true);
            if matches!(ch, ',' | ';' | ':') && next_is_space {
                clauses.push(sentence[clause_start..=index].to_vec());
                clause_start = index + 1;
            }
        }
        clauses.push(sentence[clause_start..].to_vec());
        for clause in clauses {
            let clean = trim_chars(&clause);
            if clean.is_empty() {
                continue;
            }
            if clean.len() > part_max {
                split_words(&clean, &mut segments);
            } else {
                segments.push(clean);
            }
        }
    }

    // Group segments. The first part targets firstMax; later parts target partMax.
    let mut parts: Vec<String> = Vec::new();
    let mut queue: std::collections::VecDeque<Vec<char>> = segments.into_iter().collect();
    while let Some(segment) = queue.pop_front() {
        let limit = if parts.is_empty() { first_max } else { part_max };
        if parts.is_empty() && segment.len() > limit {
            // Break the first overlong segment at the last clause boundary (or word
            // boundary) so the first part stays short and ends on a natural pause.
            let mut at: Option<usize> = None;
            for (mark_a, mark_b) in [(',', ' '), (';', ' '), (':', ' ')] {
                let mut found: Option<usize> = None;
                let upper = limit.min(segment.len().saturating_sub(1));
                for idx in (0..=upper).rev() {
                    if segment[idx] == mark_a && segment.get(idx + 1) == Some(&mark_b) {
                        found = Some(idx + 1);
                        break;
                    }
                }
                if let Some(index) = found {
                    at = Some(at.map_or(index, |current| current.max(index)));
                }
            }
            let at = match at {
                Some(value) if value as f64 > limit as f64 * 0.4 => value,
                _ => {
                    let mut cut: Option<usize> = None;
                    let upper = limit.min(segment.len().saturating_sub(1));
                    for idx in (0..=upper).rev() {
                        if segment[idx] == ' ' {
                            cut = Some(idx);
                            break;
                        }
                    }
                    match cut {
                        Some(value) if value as f64 > limit as f64 * 0.4 => value,
                        _ => limit.min(segment.len()),
                    }
                }
            };
            let head = trim_chars(&segment[..at]);
            let rest = trim_chars(&segment[at..]);
            if !head.is_empty() {
                parts.push(chars_to_string(&head));
            }
            if !rest.is_empty() {
                queue.push_front(rest);
            }
            continue;
        }
        let mut current = segment;
        while let Some(front) = queue.front() {
            if current.len() + 1 + front.len() <= limit {
                let next = queue.pop_front().unwrap();
                current.push(' ');
                current.extend(next);
            } else {
                break;
            }
        }
        parts.push(chars_to_string(&current));
    }
    parts
}

/// Remove model reasoning tags (`<think>...</think>`).
pub fn strip_thinking_tags(text: &str) -> String {
    static BLOCK: OnceLock<Regex> = OnceLock::new();
    static TRAILING: OnceLock<Regex> = OnceLock::new();
    let mut out = re(&BLOCK, r"(?is)<think(?:ing)?>.*?</think(?:ing)?>")
        .replace_all(text, "")
        .into_owned();
    out = re(&TRAILING, r"(?is)^.*?</think>").replace(&out, "").into_owned();
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_markdown_urls_and_entities() {
        let out = sanitize_spoken_text("## Hello **world**\n- Visit [OpenAI](https://openai.com) or https://example.com\n`code` &amp; more 🚀");
        assert!(out.contains("Hello world"), "{out}");
        assert!(out.contains("Visit OpenAI"), "{out}");
        assert!(out.contains("the link"), "{out}");
        assert!(!out.contains("https://"), "{out}");
        assert!(out.contains("code and more"), "{out}");
        assert!(out.ends_with('.'), "{out}");
    }

    #[test]
    fn replaces_code_blocks_and_emails() {
        let out = sanitize_spoken_text("Here: ```js\nconst x = 1;\n```\nMail bob.smith@example.com");
        assert!(out.contains("I have the code ready for you"), "{out}");
        assert!(out.contains("bob smith"), "{out}");
        assert!(!out.contains('@'), "{out}");
    }

    #[test]
    fn truncate_prefers_sentence_end() {
        // Same rule as JS: the last stop must sit past 45% of the limit.
        let text = "One two three. Four five six seven eight nine ten.";
        assert_eq!(truncate_speech(text, 30), "One two three. Four five six…");
        let longer = "One two three. Four five six. Seven eight nine ten eleven twelve.";
        assert_eq!(truncate_speech(longer, 30), "One two three. Four five six.");
        let short = truncate_speech("Hello.", 360);
        assert_eq!(short, "Hello.");
    }

    #[test]
    fn splits_short_text_as_one_part() {
        assert_eq!(split_speech_parts("Hello, sir.", 110, 280), vec!["Hello, sir."]);
        assert!(split_speech_parts("   ", 110, 280).is_empty());
    }

    #[test]
    fn splits_long_text_on_sentence_boundaries() {
        let first = "Good evening, sir. All systems are online and ready for your command tonight.";
        let second = "The local tools, streaming voice, and mail connection are all available whenever you need them.";
        let text = format!("{first} {second}");
        let parts = split_speech_parts(&text, 60, 90);
        assert!(parts.len() >= 2, "{parts:?}");
        assert!(parts[0].chars().count() <= 60, "{parts:?}");
        assert_eq!(parts.join(" "), text);
        assert!(parts[0].ends_with("sir."), "{parts:?}");
    }

    #[test]
    fn strips_thinking_tags() {
        assert_eq!(strip_thinking_tags("<think>secret</think>Hello"), "Hello");
        assert_eq!(strip_thinking_tags("a <thinking>x</thinking> b"), "a  b");
    }
}
