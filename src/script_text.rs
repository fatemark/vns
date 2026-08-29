// Lexing for dialogue script lines and inline text tags.
//
// tokenize_line replaces the old `split_whitespace` + quote-reassembly approach: a quoted run
// is returned as ONE token (surrounding quotes preserved so directive parsers can still tell
// text apart from parameters), interior spacing survives verbatim, and \" escapes a literal
// quote inside the text. unquote() strips exactly the outer quote pair.
//
// parse_text_tags turns a dialogue string with {tags} into styled segments for the renderer:
//   {color=#ff8800}warm{/color}  {shake}rumble{/shake}  {wave}woozy{/wave}
//   {pause=0.6}   hold the typewriter reveal for 0.6s at this point
//   {speed=2}     multiply reveal speed from this point on ({speed} resets to 1)
// Unknown tags are kept as literal text so a typo can never eat words; {{ renders a literal {.

/// Split one script line into tokens. Fails (with a column) on an unterminated quote.
pub fn tokenize_line(line: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut chars = line.char_indices().peekable();
    while let Some(&(start, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c == '"' {
            chars.next();
            let mut token = String::from("\"");
            let mut closed = false;
            while let Some((_, c)) = chars.next() {
                match c {
                    '\\' => match chars.next() {
                        Some((_, '"')) => token.push('"'),
                        Some((_, '\\')) => token.push('\\'),
                        Some((_, other)) => {
                            token.push('\\');
                            token.push(other);
                        }
                        None => break,
                    },
                    '"' => {
                        closed = true;
                        break;
                    }
                    other => token.push(other),
                }
            }
            if !closed {
                return Err(format!(
                    "unterminated quote starting at column {}",
                    start + 1
                ));
            }
            token.push('"');
            tokens.push(token);
        } else {
            let mut token = String::new();
            while let Some(&(_, c)) = chars.peek() {
                if c.is_whitespace() || c == '"' {
                    break;
                }
                token.push(c);
                chars.next();
            }
            tokens.push(token);
        }
    }
    Ok(tokens)
}

/// Strip exactly one leading and one trailing quote — the markers tokenize_line leaves on a
/// quoted token. Interior (escaped) quotes are preserved, unlike trim_matches('"').
pub fn unquote(token: &str) -> &str {
    let stripped = token.strip_prefix('"').unwrap_or(token);
    stripped.strip_suffix('"').unwrap_or(stripped)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextEffect {
    None,
    Shake,
    Wave,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextSegment {
    pub text: String,
    pub color: Option<(u8, u8, u8)>,
    pub effect: TextEffect,
    /// Seconds the typewriter reveal waits before this segment's first character.
    pub pause_before: f32,
    /// Reveal speed multiplier for this segment (1.0 = the configured base speed).
    pub speed_factor: f32,
}

fn parse_hex_color(value: &str) -> Option<(u8, u8, u8)> {
    let hex = value.strip_prefix('#').unwrap_or(value);
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |range| u8::from_str_radix(&hex[range], 16).ok();
    Some((channel(0..2)?, channel(2..4)?, channel(4..6)?))
}

/// Parse a dialogue string into styled segments. Always returns at least one segment for
/// non-empty input; plain text comes back as a single default segment.
pub fn parse_text_tags(raw: &str) -> Vec<TextSegment> {
    let mut segments: Vec<TextSegment> = Vec::new();
    let mut current = String::new();
    let mut color: Option<(u8, u8, u8)> = None;
    let mut effect = TextEffect::None;
    let mut pending_pause: f32 = 0.0;
    let mut speed_factor: f32 = 1.0;

    let flush = |current: &mut String,
                 pending_pause: &mut f32,
                 color,
                 effect,
                 speed_factor: f32,
                 segments: &mut Vec<TextSegment>| {
        if !current.is_empty() {
            segments.push(TextSegment {
                text: std::mem::take(current),
                color,
                effect,
                pause_before: std::mem::take(pending_pause),
                speed_factor,
            });
        }
    };

    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '{' {
            current.push(c);
            continue;
        }
        if chars.peek() == Some(&'{') {
            chars.next();
            current.push('{');
            continue;
        }
        // Collect up to the closing brace; an unclosed tag is literal text.
        let mut body = String::new();
        let mut closed = false;
        for c in chars.by_ref() {
            if c == '}' {
                closed = true;
                break;
            }
            body.push(c);
        }
        if !closed {
            current.push('{');
            current.push_str(&body);
            break;
        }

        let (name, value) = match body.split_once('=') {
            Some((name, value)) => (name.trim(), Some(value.trim())),
            None => (body.trim(), None),
        };
        match (name, value) {
            ("color", Some(value)) => {
                if let Some(parsed) = parse_hex_color(value) {
                    flush(
                        &mut current,
                        &mut pending_pause,
                        color,
                        effect,
                        speed_factor,
                        &mut segments,
                    );
                    color = Some(parsed);
                } else {
                    current.push('{');
                    current.push_str(&body);
                    current.push('}');
                }
            }
            ("/color", None) => {
                flush(
                    &mut current,
                    &mut pending_pause,
                    color,
                    effect,
                    speed_factor,
                    &mut segments,
                );
                color = None;
            }
            ("shake", None) | ("wave", None) => {
                flush(
                    &mut current,
                    &mut pending_pause,
                    color,
                    effect,
                    speed_factor,
                    &mut segments,
                );
                effect = if name == "shake" {
                    TextEffect::Shake
                } else {
                    TextEffect::Wave
                };
            }
            ("/shake", None) | ("/wave", None) => {
                flush(
                    &mut current,
                    &mut pending_pause,
                    color,
                    effect,
                    speed_factor,
                    &mut segments,
                );
                effect = TextEffect::None;
            }
            ("pause", Some(value)) => match value.parse::<f32>() {
                Ok(seconds) if seconds >= 0.0 => {
                    flush(
                        &mut current,
                        &mut pending_pause,
                        color,
                        effect,
                        speed_factor,
                        &mut segments,
                    );
                    pending_pause += seconds;
                }
                _ => {
                    current.push('{');
                    current.push_str(&body);
                    current.push('}');
                }
            },
            ("speed", Some(value)) => match value.parse::<f32>() {
                Ok(factor) if factor > 0.0 => {
                    flush(
                        &mut current,
                        &mut pending_pause,
                        color,
                        effect,
                        speed_factor,
                        &mut segments,
                    );
                    speed_factor = factor;
                }
                _ => {
                    current.push('{');
                    current.push_str(&body);
                    current.push('}');
                }
            },
            ("speed", None) => {
                flush(
                    &mut current,
                    &mut pending_pause,
                    color,
                    effect,
                    speed_factor,
                    &mut segments,
                );
                speed_factor = 1.0;
            }
            _ => {
                // Unknown tag: keep it visible instead of silently dropping words.
                current.push('{');
                current.push_str(&body);
                current.push('}');
            }
        }
    }
    flush(
        &mut current,
        &mut pending_pause,
        color,
        effect,
        speed_factor,
        &mut segments,
    );

    // A trailing {pause=...} with no text after it still deserves a carrier segment so the
    // reveal timeline includes it.
    if segments.is_empty() && !raw.is_empty() {
        segments.push(TextSegment {
            text: String::new(),
            color: None,
            effect: TextEffect::None,
            pause_before: pending_pause,
            speed_factor,
        });
    }
    segments
}

/// True when the string contains at least one real tag (cheap pre-check for the fast path).
pub fn has_text_tags(raw: &str) -> bool {
    raw.contains('{')
}

/// Dialogue text with all tags removed — for the backlog, choice buttons, and other places
/// that want plain prose.
pub fn strip_text_tags(raw: &str) -> String {
    if !has_text_tags(raw) {
        return raw.to_string();
    }
    parse_text_tags(raw)
        .into_iter()
        .map(|segment| segment.text)
        .collect()
}

/// Total seconds a typewriter reveal of `segments` takes at `chars_per_second`, including
/// pauses. Returns 0.0 for instant reveal (chars_per_second <= 0).
pub fn reveal_duration(segments: &[TextSegment], chars_per_second: f32) -> f32 {
    if chars_per_second <= 0.0 {
        return 0.0;
    }
    let mut total = 0.0;
    for segment in segments {
        total += segment.pause_before;
        let chars = segment.text.chars().count() as f32;
        total += chars / (chars_per_second * segment.speed_factor);
    }
    total
}

/// How many characters (across all segments, in order) are visible `elapsed` seconds into the
/// reveal. Returns usize::MAX when the reveal is instant.
pub fn visible_chars(segments: &[TextSegment], chars_per_second: f32, elapsed: f32) -> usize {
    if chars_per_second <= 0.0 {
        return usize::MAX;
    }
    let mut remaining = elapsed;
    let mut visible = 0usize;
    for segment in segments {
        remaining -= segment.pause_before;
        if remaining <= 0.0 {
            return visible;
        }
        let speed = chars_per_second * segment.speed_factor;
        let chars = segment.text.chars().count();
        let shown = (remaining * speed).floor() as usize;
        if shown < chars {
            return visible + shown;
        }
        visible += chars;
        remaining -= chars as f32 / speed;
    }
    visible
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_quoted_text_as_single_token() {
        let tokens = tokenize_line(r#"mc neutral "Hey   there, friend!" 0.5 1.wav"#).unwrap();
        assert_eq!(
            tokens,
            vec!["mc", "neutral", "\"Hey   there, friend!\"", "0.5", "1.wav"]
        );
        assert_eq!(unquote(&tokens[2]), "Hey   there, friend!");
    }

    #[test]
    fn preserves_escaped_quotes() {
        let tokens = tokenize_line(r#"mc shy "She said \"hi\" to me""#).unwrap();
        assert_eq!(unquote(&tokens[2]), r#"She said "hi" to me"#);
    }

    #[test]
    fn rejects_unterminated_quote() {
        let error = tokenize_line(r#"mc neutral "oops"#).unwrap_err();
        assert!(error.contains("unterminated"), "{}", error);
    }

    #[test]
    fn tokenizes_directives_untouched() {
        let tokens = tokenize_line("$if money >= 100 and var flag == 1 jump rich").unwrap();
        assert_eq!(tokens[0], "$if");
        assert_eq!(tokens.len(), 11);
    }

    #[test]
    fn empty_quotes_and_empty_line() {
        assert_eq!(tokenize_line("").unwrap(), Vec::<String>::new());
        let tokens = tokenize_line(r#"mc neutral """#).unwrap();
        assert_eq!(unquote(&tokens[2]), "");
    }

    #[test]
    fn plain_text_is_one_default_segment() {
        let segments = parse_text_tags("Just a line.");
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].text, "Just a line.");
        assert_eq!(segments[0].effect, TextEffect::None);
        assert_eq!(segments[0].color, None);
    }

    #[test]
    fn color_and_effect_tags_split_segments() {
        let segments = parse_text_tags("A {color=#ff0000}red{/color} and {wave}wavy{/wave} end");
        let texts: Vec<&str> = segments.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, vec!["A ", "red", " and ", "wavy", " end"]);
        assert_eq!(segments[1].color, Some((255, 0, 0)));
        assert_eq!(segments[3].effect, TextEffect::Wave);
        assert_eq!(segments[4].effect, TextEffect::None);
    }

    #[test]
    fn pause_and_speed_shape_the_reveal() {
        let segments = parse_text_tags("Hi{pause=1}...{speed=0.5}slow");
        assert_eq!(segments[1].pause_before, 1.0);
        assert_eq!(segments[2].speed_factor, 0.5);
        // 10 cps: "Hi" = 0.2s, pause 1s, "..." = 0.3s, "slow" at 5 cps = 0.8s
        let total = reveal_duration(&segments, 10.0);
        assert!((total - 2.3).abs() < 1e-4, "total was {}", total);
        assert_eq!(visible_chars(&segments, 10.0, 0.0), 0);
        assert_eq!(visible_chars(&segments, 10.0, 0.25), 2); // pause holds after "Hi"
        assert_eq!(visible_chars(&segments, 10.0, 999.0), 9);
        assert_eq!(visible_chars(&segments, 0.0, 0.0), usize::MAX);
    }

    #[test]
    fn unknown_and_malformed_tags_stay_literal() {
        let segments = parse_text_tags("keep {bogus} and {color=nothex}x and {{braces}}");
        let joined: String = segments.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(joined, "keep {bogus} and {color=nothex}x and {braces}}");
    }

    #[test]
    fn strip_removes_tags_only() {
        assert_eq!(
            strip_text_tags("A {color=#00ff00}green{/color}{pause=2} pause"),
            "A green pause"
        );
    }
}
