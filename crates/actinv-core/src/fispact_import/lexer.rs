//! The deck lexer: lines, `<< ... >>` comments, `*` text lines and numbers into tokens.

/// One lexical item of a deck: a whitespace-delimited word, or a whole `*` text line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tok {
    /// the word; for a `*` line the text after the `*`, trimmed
    pub text: String,
    /// one-based line number
    pub line: usize,
    /// true for a `*` text line (a title); `<<` has no meaning inside it
    pub star: bool,
}

/// The lexer's output: the token list and the error, if any, of an unterminated comment.
#[derive(Debug)]
pub struct Lexed {
    pub tokens: Vec<Tok>,
    /// an unterminated `<<` comment; fatal only when the deck had not ended before it
    pub error: Option<String>,
}

/// The lines of a deck, ended by `\n`, `\r\n` or a bare `\r` (old Mac and some Windows editors).
pub(super) fn deck_lines(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let (mut start, mut index) = (0, 0);
    while index < bytes.len() {
        match bytes[index] {
            b'\n' => {
                lines.push(&text[start..index]);
                index += 1;
                start = index;
            }
            b'\r' => {
                lines.push(&text[start..index]);
                index += if bytes.get(index + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                start = index;
            }
            _ => index += 1,
        }
    }
    if start < bytes.len() {
        lines.push(&text[start..]);
    }
    lines
}

/// Split a deck into words and `*` text lines. `<< ... >>` comments are removed wherever they
/// occur and may span lines; a line whose first non-blank character is `*` is text, inside which
/// `<<` is not a comment (manual 4.94).
pub fn lex(text: &str) -> Lexed {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut tokens = Vec::new();
    let mut comment_from: Option<usize> = None;
    for (index, raw) in deck_lines(text).into_iter().enumerate() {
        let line = index + 1;
        let mut rest = raw;
        if comment_from.is_none() {
            if let Some(title) = rest.trim_start().strip_prefix('*') {
                tokens.push(Tok {
                    text: title.trim().to_owned(),
                    line,
                    star: true,
                });
                continue;
            }
        }
        loop {
            if comment_from.is_some() {
                match rest.find(">>") {
                    Some(position) => {
                        rest = &rest[position + 2..];
                        comment_from = None;
                    }
                    None => break,
                }
                continue;
            }
            rest = rest.trim_start();
            if rest.is_empty() {
                break;
            }
            if let Some(after) = rest.strip_prefix("<<") {
                comment_from = Some(line);
                rest = after;
                continue;
            }
            let end = rest
                .char_indices()
                .find(|(position, character)| {
                    character.is_whitespace() || rest[*position..].starts_with("<<")
                })
                .map(|(position, _)| position)
                .unwrap_or(rest.len());
            tokens.push(Tok {
                text: rest[..end].to_string(),
                line,
                star: false,
            });
            rest = &rest[end..];
        }
    }
    let error =
        comment_from.map(|line| format!("line {line}: '<<' comment is never closed by '>>'"));
    Lexed { tokens, error }
}

/// A Fortran-style real: `1.0E-3`, `1.E3`, `2D5`, and the exponent letter dropped (`1.0+10`).
pub(super) fn parse_number(token: &str) -> Option<f64> {
    let normalised = token.replace(['D', 'd'], "E");
    let value = normalised.parse::<f64>().ok().or_else(|| {
        let bytes = normalised.as_bytes();
        let split = (1..bytes.len()).find(|&index| {
            (bytes[index] == b'+' || bytes[index] == b'-')
                && (bytes[index - 1].is_ascii_digit() || bytes[index - 1] == b'.')
        })?;
        format!("{}E{}", &normalised[..split], &normalised[split..])
            .parse::<f64>()
            .ok()
    })?;
    value.is_finite().then_some(value)
}

/// A TIME unit word to the unit string `crate::spec::parse_duration` understands.
pub(super) fn time_unit(token: &str) -> Option<&'static str> {
    let upper = token.to_ascii_uppercase();
    let key: String = upper.chars().take(4).collect();
    match key.as_str() {
        "SEC" | "SECS" | "SECO" => Some("s"),
        "MIN" | "MINS" | "MINU" => Some("min"),
        "HOU" | "HOUR" | "HR" | "HRS" => Some("h"),
        "DAY" | "DAYS" => Some("d"),
        "YEAR" | "YR" | "YRS" => Some("y"),
        _ => None,
    }
}
