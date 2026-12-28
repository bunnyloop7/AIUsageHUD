const MAX_CHARS: usize = 120;

pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('[') => {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\u{7}' {
                        break;
                    }
                    if c == '\u{1b}' {
                        if chars.peek() == Some(&'\\') {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

pub fn summarize(stderr: &str) -> String {
    let clean = strip_ansi(stderr);
    let line = clean
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or("");
    let collapsed = line
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let redacted = redact(&collapsed);
    if redacted.chars().count() <= MAX_CHARS {
        return redacted;
    }
    let mut cut: String = redacted.chars().take(MAX_CHARS - 1).collect();
    cut.push('…');
    cut
}

pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut bearer = false;
    let mut word = String::new();
    for c in text.chars() {
        if is_separator(c) {
            flush(&mut out, &mut word, &mut bearer);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut out, &mut word, &mut bearer);
    out
}

fn is_separator(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '"' | '\'' | '`' | '(' | ')' | '<' | '>' | '[' | ']' | '{' | '}' | ',' | ';'
        )
}

fn flush(out: &mut String, word: &mut String, bearer: &mut bool) {
    if word.is_empty() {
        return;
    }
    if *bearer {
        out.push_str("[redacted]");
        *bearer = false;
    } else {
        *bearer = word.eq_ignore_ascii_case("bearer");
        out.push_str(&redact_word(word));
    }
    word.clear();
}

fn redact_word(word: &str) -> String {
    if is_jwt(word) {
        return "[redacted]".into();
    }
    if let Some(at) = path_start(word) {
        return format!("{}<path>", redact_word(&word[..at]));
    }
    if let Some(i) = word.find("sk-") {
        let key_len = word[i + 3..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
            .unwrap_or(word.len() - i - 3);
        if key_len >= 8 {
            return format!(
                "{}[redacted]{}",
                &word[..i],
                redact_word(&word[i + 3 + key_len..])
            );
        }
    }
    if is_email(word) {
        return "[email]".into();
    }
    word.to_string()
}

fn is_jwt(word: &str) -> bool {
    let Some(start) = word.find("eyJ") else {
        return false;
    };
    let token = &word[start..];
    let parts: Vec<&str> = token.split('.').collect();
    parts.len() >= 2
        && parts[0].len() >= 13
        && parts.iter().take(2).all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
}

fn path_start(word: &str) -> Option<usize> {
    let b = word.as_bytes();
    for i in 0..b.len() {
        let boundary = i == 0 || !b[i - 1].is_ascii_alphanumeric();
        if !boundary {
            continue;
        }
        if b[i].is_ascii_alphabetic()
            && b.get(i + 1) == Some(&b':')
            && matches!(b.get(i + 2), Some(b'\\' | b'/'))
        {
            return Some(i);
        }
        if b[i] == b'\\'
            && b.get(i + 1) == Some(&b'\\')
            && b.get(i + 2).is_some_and(u8::is_ascii_alphanumeric)
        {
            return Some(i);
        }
        if b[i] == b'~' && matches!(b.get(i + 1), Some(b'/' | b'\\')) {
            return Some(i);
        }
        if b[i] == b'/'
            && (i == 0 || b[i - 1] == b'=')
            && b.get(i + 1).is_some_and(|c| *c != b'/')
            && word[i + 1..].contains('/')
        {
            return Some(i);
        }
    }
    None
}

fn is_email(word: &str) -> bool {
    let Some((local, domain)) = word.split_once('@') else {
        return false;
    };
    let domain = domain.trim_end_matches(['.', ':']);
    !local.is_empty()
        && local
            .chars()
            .all(|c| c.is_alphanumeric() || "._%+-=:".contains(c))
        && domain.contains('.')
        && !domain.starts_with('.')
        && domain
            .chars()
            .all(|c| c.is_alphanumeric() || c == '.' || c == '-')
}
