/// Redact a JSON value in place, keeping it valid JSON: a string or
/// container under a sensitive key becomes the string `"[redacted]"`, and
/// every other string runs through [`redact_sensitive_text`]. Booleans,
/// numbers and nulls under a sensitive key stay: they cannot hold a
/// credential, and replacing them with a string breaks typed clients (the
/// achievements response has a boolean field named `secret`). Used on
/// responses and events served to connections below full access.
pub fn redact_json_value(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, entry) in map.iter_mut() {
                if is_sensitive_key_or_flag(key)
                    && matches!(
                        entry,
                        serde_json::Value::String(_)
                            | serde_json::Value::Object(_)
                            | serde_json::Value::Array(_)
                    )
                {
                    *entry = serde_json::Value::String("[redacted]".to_owned());
                } else {
                    redact_json_value(entry);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                redact_json_value(item);
            }
        }
        serde_json::Value::String(text) => {
            let redacted = redact_sensitive_text(text);
            if redacted != *text {
                *text = redacted;
            }
        }
        _ => {}
    }
}

pub fn redact_sensitive_text(value: &str) -> String {
    let value = redact_structured_secrets(value);
    let mut redact_next = false;
    let mut output = String::new();
    for part in split_preserving_whitespace(&value) {
        if part.chars().all(char::is_whitespace) {
            output.push_str(part);
            continue;
        }

        if redact_next {
            output.push_str("[redacted]");
            redact_next = false;
            continue;
        }

        if is_bearer_marker(part) {
            output.push_str(part);
            redact_next = true;
            continue;
        }

        if let Some(redacted) = redact_assignment_secret(part) {
            // The word can hold another secret next to the assigned one.
            let rest = redact_secret_shaped_repeatedly(&redacted);
            output.push_str(rest.as_deref().unwrap_or(&redacted));
            continue;
        }

        if is_sensitive_key_marker(part) {
            output.push_str(part);
            redact_next = true;
            continue;
        }

        if is_flag_secret(part) {
            output.push_str(part);
            redact_next = true;
            continue;
        }

        if let Some(redacted) = redact_secret_shaped_repeatedly(part) {
            output.push_str(&redacted);
            continue;
        }

        output.push_str(part);
    }
    output
}

/// Apply [`redact_secret_shaped`] until the string stops changing: one
/// token can hold several credentials (`user:ghp_…@host,sk-…`). Then take out
/// what it cannot see, because it only looks at the first of each kind.
///
/// Runs on every word of every tool payload, so it first rules out the words
/// that cannot hold one.
fn redact_secret_shaped_repeatedly(part: &str) -> Option<String> {
    if !part.contains('@') && !contains_secret_prefix(part) {
        return None;
    }
    let mut current: Option<String> = None;
    for _ in 0..MAX_ROUNDS {
        let text = current.as_deref().unwrap_or(part);
        let next = redact_secret_shaped(text)
            .filter(|next| next != text)
            .or_else(|| redact_later_secret(text));
        match next {
            Some(next) => current = Some(next),
            None => return current,
        }
    }
    Some(redact_every_secret(current.as_deref().unwrap_or(part)))
}

/// Each round starts at the front of the word. A word with more finds than this
/// is finished in one go, or a very long one would take minutes.
const MAX_ROUNDS: usize = 32;

/// Takes out every URL userinfo and every token in one pass. Where tokens
/// overlap it starts at the first one, so it hides at least as much as the
/// rounds would.
fn redact_every_secret(part: &str) -> String {
    let mut urls = String::with_capacity(part.len());
    let mut cursor = 0;
    while let Some(offset) = part[cursor..].find("://") {
        let start = cursor + offset + 3;
        urls.push_str(&part[cursor..start]);
        cursor = start;
        let rest = &part[start..];
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        if let Some(at) = rest[..authority_end].rfind('@') {
            urls.push_str("[redacted]");
            cursor += at;
        }
    }
    urls.push_str(&part[cursor..]);

    let mut output = String::with_capacity(urls.len());
    let bytes = urls.as_bytes();
    let (mut copied, mut index) = (0, 0);
    while index < bytes.len() {
        let run = SECRET_PREFIXES
            .iter()
            .filter(|_| STARTS_SECRET_PREFIX[usize::from(bytes[index])])
            .find(|prefix| bytes[index..].starts_with(prefix.as_bytes()))
            .map(|prefix| (prefix.len(), secret_run(&urls[index + prefix.len()..])));
        match run {
            Some((prefix, run)) if run >= SECRET_RUN => {
                output.push_str(&urls[copied..index]);
                output.push_str("[redacted]");
                index += prefix + run;
                copied = index;
            }
            _ => index += 1,
        }
    }
    output.push_str(&urls[copied..]);
    output
}

/// A credential behind another match of its kind: the userinfo of a later URL,
/// or a token after one with the same prefix that is too short to count.
fn redact_later_secret(part: &str) -> Option<String> {
    for (scheme_end, separator) in part.match_indices("://") {
        let start = scheme_end + separator.len();
        let rest = &part[start..];
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        if let Some(at) = rest[..authority_end].rfind('@') {
            if &rest[..at] != "[redacted]" {
                return Some(format!("{}[redacted]{}", &part[..start], &rest[at..]));
            }
        }
    }
    if !contains_secret_prefix(part) {
        return None;
    }
    SECRET_PREFIXES.iter().find_map(|prefix| {
        part.match_indices(prefix).find_map(|(start, _)| {
            let run = secret_run(&part[start + prefix.len()..]);
            (run >= SECRET_RUN).then(|| {
                format!(
                    "{}[redacted]{}",
                    &part[..start],
                    &part[start + prefix.len() + run..]
                )
            })
        })
    })
}

/// Short matches are prose (`ghp_secret` in a sentence), not credentials; real
/// tokens carry long random tails.
const SECRET_RUN: usize = 8;

/// How far a token reaches into what follows its prefix.
fn secret_run(tail: &str) -> usize {
    tail.bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        .count()
}

/// Provider token prefixes whose long tails are credentials.
const SECRET_PREFIXES: &[&str] = &[
    "github_pat_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "sk-ant-",
    "sk-proj-",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xoxr-",
    "glpat-",
    "AKIA",
];

/// Whether a byte starts any of [`SECRET_PREFIXES`]. Built from the list, so a
/// new prefix cannot be forgotten here.
const STARTS_SECRET_PREFIX: [bool; 256] = {
    let mut starts = [false; 256];
    let mut index = 0;
    while index < SECRET_PREFIXES.len() {
        starts[SECRET_PREFIXES[index].as_bytes()[0] as usize] = true;
        index += 1;
    }
    starts
};

/// Whether any of [`SECRET_PREFIXES`] is anywhere in `part`. One pass over the
/// word, where a search per prefix is one pass each, and almost no word has one.
fn contains_secret_prefix(part: &str) -> bool {
    let bytes = part.as_bytes();
    bytes.iter().enumerate().any(|(index, byte)| {
        STARTS_SECRET_PREFIX[usize::from(*byte)]
            && SECRET_PREFIXES
                .iter()
                .any(|prefix| bytes[index..].starts_with(prefix.as_bytes()))
    })
}

/// Known credential shapes that appear bare in prose or inside URLs:
/// provider token prefixes (`ghp_…`, `sk-ant-…`) and the userinfo of a URL
/// (`https://user:token@host`, the way git stores remotes).
fn redact_secret_shaped(part: &str) -> Option<String> {
    // URL userinfo: everything between `://` and the authority's `@`.
    if part.contains('@') {
        if let Some(scheme_end) = part.find("://") {
            let rest = &part[scheme_end + 3..];
            let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            if let Some(at) = rest[..authority_end].rfind('@') {
                return Some(format!(
                    "{}[redacted]@{}",
                    &part[..scheme_end + 3],
                    &rest[at + 1..]
                ));
            }
        }
    }

    if !contains_secret_prefix(part) {
        return None;
    }
    for prefix in SECRET_PREFIXES {
        if let Some(start) = part.find(prefix) {
            let tail = &part[start + prefix.len()..];
            let run = secret_run(tail);
            if run >= SECRET_RUN {
                return Some(format!(
                    "{}[redacted]{}",
                    &part[..start],
                    &part[start + prefix.len() + run..]
                ));
            }
        }
    }
    None
}

fn redact_structured_secrets(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        let Some(key_start) = value[index..].find('"').map(|offset| index + offset) else {
            output.push_str(&value[index..]);
            break;
        };
        output.push_str(&value[index..key_start]);

        let Some(key_end) = quoted_string_end(value, key_start) else {
            output.push_str(&value[key_start..]);
            break;
        };
        let key = &value[key_start + 1..key_end];
        let decoded_key = decode_json_string_key(key);
        let after_key = key_end + 1;
        let Some(colon_index) = skip_ascii_whitespace(value, after_key) else {
            output.push_str(&value[key_start..after_key]);
            index = after_key;
            continue;
        };
        if !value[colon_index..].starts_with(':') || !is_sensitive_key_or_flag(&decoded_key) {
            output.push_str(&value[key_start..after_key]);
            index = after_key;
            continue;
        }

        let value_start = skip_ascii_whitespace(value, colon_index + 1).unwrap_or(value.len());
        output.push_str(&value[key_start..value_start]);
        output.push_str("[redacted]");
        index = structured_value_end(value, value_start);
    }
    output
}

fn quoted_string_end(value: &str, quote_index: usize) -> Option<usize> {
    let mut escaped = false;
    for (offset, ch) in value[quote_index + 1..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '"' => return Some(quote_index + 1 + offset),
            _ => {}
        }
    }
    None
}

fn decode_json_string_key(key: &str) -> String {
    serde_json::from_str::<String>(&format!("\"{key}\"")).unwrap_or_else(|_| key.to_owned())
}

fn skip_ascii_whitespace(value: &str, mut index: usize) -> Option<usize> {
    while index < value.len() {
        let ch = value[index..].chars().next()?;
        if !ch.is_ascii_whitespace() {
            return Some(index);
        }
        index += ch.len_utf8();
    }
    None
}

fn structured_value_end(value: &str, value_start: usize) -> usize {
    if value_start >= value.len() {
        return value_start;
    }
    if value[value_start..].starts_with('"') {
        return quoted_string_end(value, value_start)
            .map(|end| end + 1)
            .unwrap_or(value.len());
    }
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in value[value_start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }

        match ch {
            '"' => in_string = true,
            '{' | '[' => depth += 1,
            '}' | ']' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    return value_start + offset + ch.len_utf8();
                }
            }
            ',' | '}' | ']' | '\n' | '\r' if depth == 0 => return value_start + offset,
            _ => {}
        }
    }
    value.len()
}

fn split_preserving_whitespace(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut in_whitespace = None;
    for (index, ch) in value.char_indices() {
        let whitespace = ch.is_whitespace();
        match in_whitespace {
            None => in_whitespace = Some(whitespace),
            Some(current) if current != whitespace => {
                parts.push(&value[start..index]);
                start = index;
                in_whitespace = Some(whitespace);
            }
            _ => {}
        }
    }
    if start < value.len() {
        parts.push(&value[start..]);
    }
    parts
}

fn redact_assignment_secret(part: &str) -> Option<String> {
    if part.contains('{')
        || part.contains('[')
        || part.contains(',')
        || part.contains('?')
        || part.contains('&')
        || part.contains('#')
    {
        return redact_embedded_assignment_secret(part);
    }
    for separator in ['=', ':'] {
        let Some((key, value)) = part.split_once(separator) else {
            continue;
        };
        if !value.is_empty() && is_sensitive_key_or_flag(key) {
            return Some(format!("{key}{separator}[redacted]"));
        }
    }
    None
}

fn redact_embedded_assignment_secret(part: &str) -> Option<String> {
    let mut output = String::with_capacity(part.len());
    let mut cursor = 0;
    let mut changed = false;
    let mut quotes = QuoteCounts::default();

    while let Some((_key_start, _separator_index, value_start)) =
        find_embedded_assignment_secret(part, cursor)
    {
        output.push_str(&part[cursor..value_start]);
        output.push_str("[redacted]");
        cursor = embedded_assignment_value_end(part, value_start, &mut quotes);
        changed = true;
    }

    if changed {
        output.push_str(&part[cursor..]);
        Some(output)
    } else {
        None
    }
}

fn find_embedded_assignment_secret(part: &str, start: usize) -> Option<(usize, usize, usize)> {
    for (offset, separator) in part[start..].char_indices() {
        if !matches!(separator, '=' | ':') {
            continue;
        }
        let separator_index = start + offset;
        let key_start = part[..separator_index]
            .rfind(['"', '\'', ' ', ',', '{', '[', ';', '?', '&', '#'])
            .map(|offset| offset + 1)
            .unwrap_or(0);
        if key_start < start {
            continue;
        }

        let key = &part[key_start..separator_index];
        let value_start = separator_index + separator.len_utf8();
        if !key.is_empty() && value_start < part.len() && is_sensitive_key_or_flag(key) {
            return Some((key_start, separator_index, value_start));
        }
    }
    None
}

fn embedded_assignment_value_end(
    part: &str,
    value_start: usize,
    quotes: &mut QuoteCounts,
) -> usize {
    let next_assignment_start =
        find_embedded_assignment_secret(part, value_start).map(|(key_start, _, _)| {
            // Only from the value on: a separator before it would send the
            // caller back to where it has been, for ever.
            part[value_start..key_start]
                .rfind([',', ';', '&', '#'])
                .map_or(key_start, |offset| value_start + offset)
        });

    if let Some((inside, end)) = quoted_value(part, value_start, quotes) {
        let end = next_assignment_start.map_or(end, |next| next.min(end));
        if end > inside {
            return end;
        }
    }

    let quote_or_whitespace_end = part[value_start..]
        .char_indices()
        .find(|(_, ch)| ch.is_whitespace() || matches!(ch, '"' | '\'' | '&' | '#'))
        .map(|(offset, _)| value_start + offset)
        .unwrap_or(part.len());

    next_assignment_start
        .map(|index| index.min(quote_or_whitespace_end))
        .unwrap_or(quote_or_whitespace_end)
}

/// Where a value that opens with a quote starts and ends inside its quotes.
/// The quotes can be escaped, once or more, when the text is stored in JSON.
/// `None` when the quote closes something the assignment is in instead.
fn quoted_value(
    part: &str,
    value_start: usize,
    quotes: &mut QuoteCounts,
) -> Option<(usize, usize)> {
    let value = &part[value_start..];
    let escapes = value.bytes().take_while(|byte| *byte == b'\\').count();
    let quote = value[escapes..]
        .chars()
        .next()
        .filter(|ch| matches!(ch, '"' | '\''))?;
    let inside = value_start + escapes + quote.len_utf8();
    let first = part[inside..].chars().next()?;
    if matches!(
        first,
        '"' | '\'' | '\\' | ',' | ';' | ':' | '&' | '#' | '}' | ']' | ')'
    ) {
        return None;
    }
    // In code and HTML other characters follow a closing quote too. It closes
    // when an odd number of its kind comes before it in the word. An apostrophe
    // can make the number odd as well, so only these characters count.
    if matches!(first, '+' | '.' | '>' | '<' | '|' | '/' | '$' | '`')
        && quotes.before(part, value_start, quote, escapes) % 2 == 1
    {
        return None;
    }
    let end = part[inside..]
        .match_indices(quote)
        .map(|(offset, _)| inside + offset)
        .find_map(|at| {
            // Escaped more than the opening one: a quote inside the value.
            let before = part[inside..at]
                .bytes()
                .rev()
                .take_while(|byte| *byte == b'\\')
                .count();
            (before <= escapes).then_some(at - before)
        })
        .unwrap_or(part.len());
    Some((inside, end))
}

/// Counts the quotes of a word while its assignments are gone through from
/// front to back, so every byte is looked at once.
#[derive(Default)]
struct QuoteCounts {
    upto: usize,
    backslashes: usize,
    /// Per number of backslashes before the quote: how many `"` and `'`.
    seen: Vec<[usize; 2]>,
}

impl QuoteCounts {
    /// How many of this quote come before `end` with exactly so many
    /// backslashes before them. `end` never goes back.
    fn before(&mut self, part: &str, end: usize, quote: char, escapes: usize) -> usize {
        for byte in &part.as_bytes()[self.upto..end] {
            if *byte == b'\\' {
                self.backslashes += 1;
                continue;
            }
            if matches!(byte, b'"' | b'\'') {
                if self.seen.len() <= self.backslashes {
                    self.seen.resize(self.backslashes + 1, [0; 2]);
                }
                self.seen[self.backslashes][usize::from(*byte == b'\'')] += 1;
            }
            self.backslashes = 0;
        }
        self.upto = end;
        self.seen
            .get(escapes)
            .map_or(0, |seen| seen[usize::from(quote == '\'')])
    }
}

fn is_sensitive_key_marker(part: &str) -> bool {
    let marker = part
        .strip_suffix('=')
        .or_else(|| part.strip_suffix(':'))
        .unwrap_or(part);
    marker.len() != part.len() && is_sensitive_key_or_flag(marker)
}

fn is_flag_secret(part: &str) -> bool {
    part.starts_with("--") && is_sensitive_key_or_flag(part.trim_start_matches('-'))
}

fn is_bearer_marker(part: &str) -> bool {
    part.trim_matches(|ch: char| matches!(ch, '\'' | '"' | ':' | ',' | '{' | '}' | '[' | ']'))
        .eq_ignore_ascii_case("bearer")
}

pub(crate) fn is_sensitive_key_or_flag(key: &str) -> bool {
    let trimmed = key
        .trim_matches(|ch: char| matches!(ch, '\'' | '"' | ':' | ',' | '{' | '}' | '[' | ']'))
        .trim_start_matches('-');
    // camelCase keys (`accessToken`, `apiKey`) normalize to the same
    // snake_case the suffix checks below expect.
    let mut normalized = String::with_capacity(trimmed.len() + 4);
    let mut previous_was_lowercase = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_uppercase() && previous_was_lowercase {
            normalized.push('_');
        }
        previous_was_lowercase = ch.is_ascii_lowercase();
        normalized.push(if ch == '-' {
            '_'
        } else {
            ch.to_ascii_lowercase()
        });
    }
    normalized == "token"
        || normalized.ends_with("_token")
        || normalized == "api_key"
        || normalized.ends_with("_api_key")
        || normalized == "key"
        || normalized.ends_with("_key")
        || normalized == "password"
        || normalized.ends_with("_password")
        || normalized == "secret"
        || normalized.ends_with("_secret")
}

#[cfg(test)]
mod tests {
    use super::redact_sensitive_text;

    // The words that made the redaction loop are only ever put together while
    // these tests run, and a failure names the case, not the word. A version
    // without the fix loops on the text itself, so an agent that only read it
    // here, or in a log, would stop the service it runs under.

    /// What a word can be made of that matters to the search for assignments.
    const PIECES: [&str; 32] = [
        "token",
        "api_key",
        "key",
        "secret",
        "password",
        "x",
        "abc",
        "é",
        "🔑",
        "=",
        ":",
        ",",
        ";",
        "&",
        "#",
        "?",
        "\"",
        "'",
        "\\",
        "{",
        "}",
        "[",
        "]",
        " ",
        "\n",
        "/",
        "://",
        "@",
        "-",
        "--",
        "bearer",
        "ghp_abcdefgh",
    ];

    /// A fixed-seed generator, so that a case number is enough to repeat it.
    struct Picks(u64);

    impl Picks {
        fn below(&mut self, limit: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % limit as u64) as usize
        }

        fn word(&mut self, most_pieces: usize) -> String {
            (0..=self.below(most_pieces))
                .map(|_| PIECES[self.below(PIECES.len())])
                .collect()
        }
    }

    /// Runs `redact` on every input and fails when one takes too long.
    fn assert_all_finish(inputs: Vec<String>) {
        let count = inputs.len();
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for (case, input) in inputs.iter().enumerate() {
                redact_sensitive_text(input);
                if done.send(case).is_err() {
                    return;
                }
            }
        });
        for case in 0..count {
            // Each takes well under a millisecond; the rest is a busy machine.
            assert!(
                finished
                    .recv_timeout(std::time::Duration::from_secs(20))
                    .is_ok(),
                "the redaction does not finish on case {case} of {count}"
            );
        }
    }

    /// The second key follows a quote or bracket inside the value of the
    /// first, and the last separator before it is in front of the first.
    #[test]
    fn a_key_quoted_inside_a_secret_value_is_redacted_and_ends() {
        for (case, (before, open, kept)) in [(",", "\"", "\""), ("x&", "{", ""), (";", "['", "'")]
            .into_iter()
            .enumerate()
        {
            let input = [before, "token", "=", open, "key", "=", "abc"].concat();
            let hidden = "[redacted]";
            let expected = [before, "token", "=", hidden, kept, "key", "=", hidden].concat();
            assert_all_finish(vec![input.clone()]);
            assert!(redact_sensitive_text(&input) == expected, "case {case}");
        }
    }

    #[test]
    fn random_and_awkward_inputs_always_finish() {
        let mut inputs = Vec::new();
        // Every three pieces inside a value, after a separator.
        for first in PIECES {
            for second in PIECES {
                for third in PIECES {
                    inputs.push([",", "token", "=", first, second, third, "=", "x"].concat());
                }
            }
        }
        let mut picks = Picks(0x9E37_79B9_7F4A_7C15);
        inputs.extend((0..30_000).map(|_| picks.word(24)));
        // The way tool output is stored: escaped once, and once more.
        let stored = (0..10_000)
            .map(|_| serde_json::json!({ "body": picks.word(16) }).to_string())
            .collect::<Vec<_>>();
        inputs.extend(
            stored
                .iter()
                .map(|text| serde_json::json!({ "raw": text }).to_string()),
        );
        inputs.extend(stored);
        // Long words of one repeated shape.
        for first in PIECES {
            for second in PIECES {
                inputs.push([",", first, second, "="].concat().repeat(40));
            }
        }
        assert_all_finish(inputs);
    }

    /// The redaction as it was before the quick checks and before it saw later
    /// and quoted secrets, kept word for word. The output may differ from it
    /// only where it left a secret visible.
    mod before_quick_checks {
        use super::super::{
            find_embedded_assignment_secret, is_bearer_marker, is_flag_secret,
            is_sensitive_key_marker, is_sensitive_key_or_flag, redact_structured_secrets,
            split_preserving_whitespace,
        };

        pub fn redact_sensitive_text(value: &str) -> String {
            let value = redact_structured_secrets(value);
            let mut redact_next = false;
            let mut output = String::new();
            for part in split_preserving_whitespace(&value) {
                if part.chars().all(char::is_whitespace) {
                    output.push_str(part);
                    continue;
                }

                if redact_next {
                    output.push_str("[redacted]");
                    redact_next = false;
                    continue;
                }

                if is_bearer_marker(part) {
                    output.push_str(part);
                    redact_next = true;
                    continue;
                }

                if let Some(redacted) = redact_assignment_secret(part) {
                    output.push_str(&redacted);
                    continue;
                }

                if is_sensitive_key_marker(part) {
                    output.push_str(part);
                    redact_next = true;
                    continue;
                }

                if is_flag_secret(part) {
                    output.push_str(part);
                    redact_next = true;
                    continue;
                }

                if let Some(redacted) = redact_secret_shaped_repeatedly(part) {
                    output.push_str(&redacted);
                    continue;
                }

                output.push_str(part);
            }
            output
        }

        /// Apply [`redact_secret_shaped`] until the string stops changing: one
        /// token can hold several credentials (`user:ghp_…@host,sk-…`).
        fn redact_secret_shaped_repeatedly(part: &str) -> Option<String> {
            let mut current = redact_secret_shaped(part)?;
            while let Some(next) = redact_secret_shaped(&current) {
                if next == current {
                    break;
                }
                current = next;
            }
            Some(current)
        }

        /// Known credential shapes that appear bare in prose or inside URLs:
        /// provider token prefixes (`ghp_…`, `sk-ant-…`) and the userinfo of a URL
        /// (`https://user:token@host`, the way git stores remotes).
        fn redact_secret_shaped(part: &str) -> Option<String> {
            // URL userinfo: everything between `://` and the authority's `@`.
            if let Some(scheme_end) = part.find("://") {
                let rest = &part[scheme_end + 3..];
                let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
                if let Some(at) = rest[..authority_end].rfind('@') {
                    return Some(format!(
                        "{}[redacted]@{}",
                        &part[..scheme_end + 3],
                        &rest[at + 1..]
                    ));
                }
            }

            const SECRET_PREFIXES: &[&str] = &[
                "github_pat_",
                "ghp_",
                "gho_",
                "ghu_",
                "ghs_",
                "ghr_",
                "sk-ant-",
                "sk-proj-",
                "xoxb-",
                "xoxp-",
                "xoxa-",
                "xoxr-",
                "glpat-",
                "AKIA",
            ];
            for prefix in SECRET_PREFIXES {
                if let Some(start) = part.find(prefix) {
                    let tail = &part[start + prefix.len()..];
                    let run = tail
                        .bytes()
                        .take_while(|byte| {
                            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
                        })
                        .count();
                    // Short matches are prose (`ghp_secret` in a sentence), not
                    // credentials; real tokens carry long random tails.
                    if run >= 8 {
                        return Some(format!(
                            "{}[redacted]{}",
                            &part[..start],
                            &part[start + prefix.len() + run..]
                        ));
                    }
                }
            }
            None
        }

        fn redact_assignment_secret(part: &str) -> Option<String> {
            if part.contains('{')
                || part.contains('[')
                || part.contains(',')
                || part.contains('?')
                || part.contains('&')
                || part.contains('#')
            {
                return redact_embedded_assignment_secret(part);
            }
            for separator in ['=', ':'] {
                let Some((key, value)) = part.split_once(separator) else {
                    continue;
                };
                if !value.is_empty() && is_sensitive_key_or_flag(key) {
                    return Some(format!("{key}{separator}[redacted]"));
                }
            }
            None
        }

        fn redact_embedded_assignment_secret(part: &str) -> Option<String> {
            let mut output = String::with_capacity(part.len());
            let mut cursor = 0;
            let mut changed = false;

            while let Some((_key_start, _separator_index, value_start)) =
                find_embedded_assignment_secret(part, cursor)
            {
                output.push_str(&part[cursor..value_start]);
                output.push_str("[redacted]");
                cursor = embedded_assignment_value_end(part, value_start);
                changed = true;
            }

            if changed {
                output.push_str(&part[cursor..]);
                Some(output)
            } else {
                None
            }
        }

        fn embedded_assignment_value_end(part: &str, value_start: usize) -> usize {
            let quote_or_whitespace_end = part[value_start..]
                .char_indices()
                .find(|(_, ch)| ch.is_whitespace() || matches!(ch, '"' | '\'' | '&' | '#'))
                .map(|(offset, _)| value_start + offset)
                .unwrap_or(part.len());

            let next_assignment_start =
                find_embedded_assignment_secret(part, value_start).map(|(key_start, _, _)| {
                    // Only from the value on: a separator before it would send the
                    // caller back to where it has been, for ever.
                    part[value_start..key_start]
                        .rfind([',', ';', '&', '#'])
                        .map_or(key_start, |offset| value_start + offset)
                });

            next_assignment_start
                .map(|index| index.min(quote_or_whitespace_end))
                .unwrap_or(quote_or_whitespace_end)
        }
    }

    /// Whether a text shows a secret of one of the kinds the old code missed.
    fn shows_a_secret(text: &str) -> bool {
        let in_a_url = text.match_indices("://").any(|(at, _)| {
            let rest = &text[at + 3..];
            let end = rest
                .find(|ch: char| matches!(ch, '/' | '?' | '#') || ch.is_whitespace())
                .unwrap_or(rest.len());
            rest[..end]
                .rfind('@')
                .is_some_and(|at| &rest[..at] != "[redacted]")
        });
        let a_token = super::SECRET_PREFIXES.iter().any(|prefix| {
            text.match_indices(prefix).any(|(at, _)| {
                let tail = text[at + prefix.len()..].bytes();
                tail.take_while(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(byte))
                    .count()
                    >= 8
            })
        });
        let after_a_quote = text.match_indices("[redacted]").any(|(at, hidden)| {
            let rest = text[at + hidden.len()..].trim_start_matches('\\');
            let escapes = text.len() - at - hidden.len() - rest.len();
            let Some(quote) = rest.chars().next().filter(|ch| "\"'".contains(*ch)) else {
                return false;
            };
            let Some(ch) = rest[1..].chars().next() else {
                return false;
            };
            let word = text[..at].rsplit(char::is_whitespace).next().unwrap_or("");
            let mut open = false;
            let mut slashes = 0;
            for ch in word.chars() {
                if ch == quote && slashes == escapes {
                    open = !open;
                }
                slashes = if ch == '\\' { slashes + 1 } else { 0 };
            }
            !(ch.is_whitespace() || "\"'\\,;:&#}])".contains(ch) || open && "+.><|/$`".contains(ch))
        });
        in_a_url || a_token || after_a_quote
    }

    #[track_caller]
    fn assert_unchanged(input: &str) {
        let before = before_quick_checks::redact_sensitive_text(input);
        assert!(
            redact_sensitive_text(input) == before || shows_a_secret(&before),
            "redaction changed for an input of {} bytes that showed no secret",
            input.len()
        );
    }

    /// Each of these showed `hidden` before.
    #[test]
    fn secrets_behind_or_next_to_another_are_redacted() {
        let hidden = "Zq8Wv3Lm5Rt7";
        let token = ["ghp_", hidden].concat();
        let quoted = |quote: &str| ["x,token=", quote, hidden, quote, "}"].concat();
        for (case, (input, expected)) in [
            // A token in a URL that also has a password.
            (
                format!("https://me:pw@host/{token}/x"),
                "https://[redacted]@host/[redacted]/x".to_owned(),
            ),
            // The password of a second URL.
            (
                format!("https://a/b,https://me:{hidden}@host"),
                "https://a/b,https://[redacted]@host".to_owned(),
            ),
            (
                format!("https://me:pw@a,https://me:{hidden}@b"),
                "https://[redacted]@a,https://[redacted]@b".to_owned(),
            ),
            // A token after one with the same prefix that is too short.
            (format!("ghp_x,{token}."), "ghp_x,[redacted].".to_owned()),
            // A password or token next to an assigned secret.
            (
                format!("https://me:{hidden}@host/?token=abc&x=1"),
                "https://[redacted]@host/?token=[redacted]&x=1".to_owned(),
            ),
            (
                format!("token=abc&x={token}"),
                "token=[redacted]&x=[redacted]".to_owned(),
            ),
            // A quoted value, plain and the way JSON stores it.
            (quoted("\""), "x,token=[redacted]\"}".to_owned()),
            (quoted("'"), "x,token=[redacted]'}".to_owned()),
            (quoted("\\\""), "x,token=[redacted]\\\"}".to_owned()),
            (quoted("\\\\\\\""), "x,token=[redacted]\\\\\\\"}".to_owned()),
            // With an escaped quote and separators inside, and without an end.
            (
                format!("x,token=\"a\\\"b&{hidden}\",y=1"),
                "x,token=[redacted]\",y=1".to_owned(),
            ),
            (
                format!("x,token=\"{hidden}"),
                "x,token=[redacted]".to_owned(),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let before = before_quick_checks::redact_sensitive_text(&input);
            assert!(before.contains(hidden), "case {case} was hidden before");
            assert!(shows_a_secret(&before), "case {case} is not noticed");
            assert!(redact_sensitive_text(&input) == expected, "case {case}");
        }
    }

    /// More secrets in one word than there are rounds, of each kind and mixed.
    #[test]
    fn a_word_full_of_secrets_is_redacted_to_its_end() {
        let hidden = "Zq8Wv3Lm5Rt7";
        for count in [1, 31, 32, 33, 34, 200] {
            let word = format!("https://me:{hidden}@host/ghp_{hidden},ghp_x,sk-ant-{hidden};");
            let expected = "https://[redacted]@host/[redacted],ghp_x,[redacted];";
            assert!(redact_sensitive_text(&word.repeat(count)) == expected.repeat(count));
        }
    }

    /// The last pass hides whatever the rounds hide.
    #[test]
    fn one_pass_leaves_nothing_the_rounds_would_find() {
        let mut picks = Picks(0x9E37_79B9_7F4A_7C15);
        for case in 0..30_000 {
            let word = picks.word(12);
            let once = super::redact_every_secret(&word);
            assert!(
                super::redact_secret_shaped(&once).is_none_or(|next| next == once),
                "case {case}"
            );
            assert!(super::redact_later_secret(&once).is_none(), "case {case}");
        }
    }

    /// Each took seconds at this length when every find started at the front.
    #[test]
    fn long_words_full_of_secrets_finish() {
        let hidden = "Zq8Wv3Lm5Rt7";
        assert_all_finish(vec![
            format!("https://me:{hidden}@h/,").repeat(20_000),
            format!("ghp_{hidden},").repeat(20_000),
            r#"("?token="+a+"&x=1")"#.repeat(20_000),
        ]);
    }

    /// A quote after `=` can also close what the assignment is in.
    #[test]
    fn a_quote_that_closes_something_else_hides_nothing_more() {
        for (case, input) in [
            r#"{"input":"TOKEN=","safe":"visible"}"#,
            r#"{"input":"a,TOKEN="}"#,
            r#"["x,token=",1]"#,
            r#"x,token="""#,
            // Compact code and HTML, plain and the way JSON stores it.
            r#"fetch("/api?token="+name+"&x=1")"#,
            r#"fetch(\"/api?token=\"+name+\"&x=1\")"#,
            r#"{"cmd":"fetch(\"/api?token=\"+name+\"&x=1\")"}"#,
            r#"<a,href="/x?token=">Click</a>"#,
            r#"$url="/x?token=".$name.'&x=1'"#,
            r#"["/x?token="|join]"#,
        ]
        .into_iter()
        .enumerate()
        {
            let before = before_quick_checks::redact_sensitive_text(input);
            assert!(redact_sensitive_text(input) == before, "case {case}");
        }
    }

    #[test]
    fn every_prefix_redacts_as_before_at_every_length_and_edge() {
        let edges = [
            "",
            " ",
            "\"",
            "'",
            "(",
            ")",
            ",",
            ".",
            ":",
            ";",
            "=",
            "/",
            "@",
            "-",
            "_",
            "a",
            "g",
            "s",
            "x",
            "A",
            "0",
            "é",
            "🔑",
            "\u{a0}",
            "\n",
            "\\n",
            "://",
            "{",
            "}",
            "[",
            "]",
            "?",
            "&",
            "#",
            "gh",
            "sk-",
            "xox",
            "AKI",
            "github_pat",
            "ghp_",
            "AKIA",
        ];
        for prefix in super::SECRET_PREFIXES {
            for length in [0, 1, 7, 8, 9, 14] {
                let secret = format!("{prefix}{}", &"a1B2_c3-D4e5F6"[..length]);
                for before in edges {
                    for after in edges {
                        assert_unchanged(&format!("{before}{secret}{after}"));
                        assert_unchanged(&format!("word {before}{secret}{after} word"));
                    }
                }
                let redacted = redact_sensitive_text(&format!("see {secret}."));
                assert_eq!(
                    redacted == "see [redacted].",
                    length >= 8,
                    "{secret}: {redacted}"
                );
            }
            // A part of a prefix, and one in the wrong case, are not secrets.
            for end in 1..prefix.len() {
                assert_unchanged(&format!("{}abcdefgh12345678", &prefix[..end]));
                assert_unchanged(&format!("{}abcdefgh12345678", &prefix[end..]));
            }
            assert_unchanged(&format!("{}abcdefgh12345678", prefix.to_uppercase()));
            assert_unchanged(&format!("{}abcdefgh12345678", prefix.to_lowercase()));
        }
    }

    #[test]
    fn url_passwords_redact_as_before() {
        for scheme in ["https://", "ssh://", "postgres://", "://", ":/", "//", ""] {
            for user in [
                "",
                "me",
                "me:",
                "me:pass",
                ":pass",
                "me:p@ss",
                "ghp_abcdefgh1234:x",
            ] {
                for at in ["@", "%40", ""] {
                    for rest in [
                        "",
                        "host",
                        "host/a",
                        "host/a@b",
                        "host?x=a@b",
                        "host#a@b",
                        "/@",
                        "?@",
                        "host/https://you:word@other",
                        "é@host",
                        "host:5432/db?password=x",
                    ] {
                        let url = format!("{scheme}{user}{at}{rest}");
                        for (before, after) in [
                            ("", ""),
                            ("\"", "\""),
                            ("(", ")."),
                            ("url=", ","),
                            ("{\"u\":\"", "\"}"),
                        ] {
                            assert_unchanged(&format!("{before}{url}{after}"));
                            assert_unchanged(&format!("git clone {before}{url}{after} here"));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn random_text_json_and_urls_redact_as_before() {
        let pieces = [
            "github_pat_",
            "ghp_",
            "gho_",
            "ghu_",
            "ghs_",
            "ghr_",
            "sk-ant-",
            "sk-proj-",
            "xoxb-",
            "xoxp-",
            "xoxa-",
            "xoxr-",
            "glpat-",
            "AKIA",
            "gh",
            "g",
            "sk",
            "sk-",
            "x",
            "xox",
            "A",
            "AK",
            "gl",
            "_",
            "-",
            "abcdefg",
            "abcdefgh",
            "Z9z8Y7y6X5x4",
            "0123456789abcdef0123",
            "https://",
            "ssh://",
            "://",
            ":",
            "/",
            "@",
            "?",
            "&",
            "#",
            "=",
            ",",
            ";",
            ".",
            " ",
            "  ",
            "\n",
            "\t",
            "\u{a0}",
            "\u{2003}",
            "\"",
            "'",
            "\\",
            "\\\"",
            "\\n",
            "{",
            "}",
            "[",
            "]",
            "\"token\":",
            "\"api_key\": \"",
            "\"text\":\"",
            "TOKEN=",
            "password:",
            "password: ",
            "--token ",
            "--password=",
            "Bearer ",
            "bearer",
            "key",
            "secret",
            "accessToken=",
            "user",
            "github.com/a/b.git",
            "é",
            "🔑",
            "ß",
            "the",
            "assistant",
            "message",
            "null",
            "true",
        ];
        let mut picks = Picks(0x9E37_79B9_7F4A_7C15);
        let mut redacted = 0;
        for _ in 0..30_000 {
            let mut input = String::new();
            for _ in 0..=picks.below(14) {
                input.push_str(pieces[picks.below(pieces.len())]);
            }
            assert_unchanged(&input);
            // The same text the way it is stored: escaped, inside JSON.
            let stored = serde_json::json!({"body": input, "list": [input]}).to_string();
            assert_unchanged(&stored);
            redacted += usize::from(redact_sensitive_text(&input).contains("[redacted]"));
        }
        // Not a test of plain words only.
        assert!(redacted > 5_000, "only {redacted} inputs held a secret");
    }

    #[test]
    fn the_inputs_of_the_other_tests_redact_as_before() {
        for input in [
            "push ghp_0123456789abcdef0123456789abcdef0123 done",
            "key sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789 here",
            "https://pranav:ghp_0123456789abcdef0123456789abcdef0123@github.com/a/b.git",
            "ghp_aaaaaaaaaaaaaaaa:ghp_bbbbbbbbbbbbbbbb@x,sk-ant-cccccccccccccccc",
            "OPENAI_API_KEY=sk-secret bearer ghp_secret --password swordfish --token abc",
            "TOKEN=abc\n\"level\":\"info\",\"api_key\":\"json secret with spaces\",\npassword: yaml-secret\n",
            r#"{"ok":true,"api_key":"sk secret","nested":{"refresh_token":"refresh-secret"}}"#,
            r#"{"api\u005fkey":"escaped-secret","safe":"visible"}"#,
            r#"{"token":["first","second"],"secret":{"a":"one","b":"two"},"safe":"visible"}"#,
            r#"{"input":"TOKEN=first,second]tail","safe":"visible"}"#,
            "https://example.test/callback?api_key=sk-secret&token=ghp-secret&safe=visible",
            "https://example.test/callback#token=ghp-secret&safe=visible",
        ] {
            assert_unchanged(input);
        }
    }

    /// Where a secret's value ended before the fix.
    fn value_end_before(part: &str, value_start: usize) -> usize {
        let quote_or_whitespace_end = part[value_start..]
            .char_indices()
            .find(|(_, ch)| ch.is_whitespace() || matches!(ch, '"' | '\'' | '&' | '#'))
            .map(|(offset, _)| value_start + offset)
            .unwrap_or(part.len());
        super::find_embedded_assignment_secret(part, value_start)
            .map(|(key_start, _, _)| {
                part[..key_start]
                    .char_indices()
                    .rev()
                    .find_map(|(index, ch)| matches!(ch, ',' | ';' | '&' | '#').then_some(index))
                    .unwrap_or(key_start)
            })
            .map(|index| index.min(quote_or_whitespace_end))
            .unwrap_or(quote_or_whitespace_end)
    }

    /// An end before the value's start is what never finished. All others stay,
    /// so whatever was redacted before is redacted the same way.
    #[test]
    fn only_the_endless_case_and_quoted_values_get_another_end() {
        let mut picks = Picks(0x2545_F491_4F6C_DD1D);
        let mut went_back = 0;
        for case in 0..30_000 {
            let part = picks.word(12);
            for (value_start, _) in part.char_indices() {
                let before = value_end_before(&part, value_start);
                let now = super::embedded_assignment_value_end(
                    &part,
                    value_start,
                    &mut Default::default(),
                );
                assert!(now >= value_start, "case {case} at {value_start}");
                if before < value_start {
                    went_back += 1;
                } else if super::quoted_value(&part, value_start, &mut Default::default()).is_none()
                {
                    assert!(now == before, "case {case} at {value_start}");
                }
            }
        }
        assert!(went_back > 100, "only {went_back} went back");
    }

    #[test]
    fn redacts_camel_case_keys_and_bare_tokens_and_url_credentials() {
        // Review 2, item 5: these all passed through unchanged.
        let mut value = serde_json::json!({
            "accessToken": "abc123",
            "apiKey": "xyz",
            "note": "push ghp_0123456789abcdef0123456789abcdef0123 done",
            "prose": "key sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789 here",
            "remote": "https://pranav:ghp_0123456789abcdef0123456789abcdef0123@github.com/a/b.git",
        });
        super::redact_json_value(&mut value);
        assert_eq!(value["accessToken"], "[redacted]");
        assert_eq!(value["apiKey"], "[redacted]");
        let note = value["note"].as_str().unwrap();
        assert!(!note.contains("ghp_0123"), "{note}");
        assert!(note.contains("push"), "{note}");
        let prose = value["prose"].as_str().unwrap();
        assert!(!prose.contains("sk-ant-api03"), "{prose}");
        let remote = value["remote"].as_str().unwrap();
        assert!(!remote.contains("ghp_"), "{remote}");
        assert!(
            remote.contains("github.com/a/b.git"),
            "the host must survive: {remote}"
        );
    }

    #[test]
    fn redaction_leaves_non_string_scalars_decodable() {
        // Review 2, item 6: achievements have a boolean field named
        // `secret`; turning it into a string broke typed clients.
        let mut value = serde_json::json!({
            "secret": true,
            "count": 3,
            "api_key": "shh",
        });
        super::redact_json_value(&mut value);
        assert_eq!(value["secret"], true);
        assert_eq!(value["count"], 3);
        assert_eq!(value["api_key"], "[redacted]");
    }

    /// Review 3: only the first secret in an unbroken string was removed.
    #[test]
    fn redacts_every_secret_in_one_unbroken_string() {
        let raw = format!(
            "ghp_{}:ghp_{}@x,sk-ant-{}",
            "a".repeat(36),
            "b".repeat(36),
            "c".repeat(24)
        );
        let redacted = super::redact_sensitive_text(&raw);
        assert!(!redacted.contains("ghp_a"), "{redacted}");
        assert!(!redacted.contains("ghp_b"), "{redacted}");
        assert!(!redacted.contains("sk-ant-c"), "{redacted}");
    }

    #[test]
    fn redacts_common_secret_forms() {
        let redacted = redact_sensitive_text(
            "OPENAI_API_KEY=sk-secret bearer ghp_secret --password swordfish --token abc",
        );

        assert_eq!(
            redacted,
            "OPENAI_API_KEY=[redacted] bearer [redacted] --password [redacted] --token [redacted]"
        );
    }

    #[test]
    fn redacts_structured_secrets_without_collapsing_whitespace() {
        let raw = concat!(
            "TOKEN=abc\n",
            "\"level\":\"info\",\"api_key\":\"json secret with spaces\",\n",
            "password: yaml-secret\n",
            "safe value\n",
        );

        let redacted = redact_sensitive_text(raw);

        assert!(!redacted.contains("abc"));
        assert!(!redacted.contains("json secret with spaces"));
        assert!(!redacted.contains("yaml-secret"));
        assert!(redacted.contains("TOKEN=[redacted]\n"));
        assert!(redacted.contains("\"api_key\":[redacted],\n"));
        assert!(redacted.contains("password: [redacted]\n"));
        assert!(redacted.contains("safe value\n"));
    }

    #[test]
    fn redacts_json_like_sensitive_values_anywhere_in_token() {
        let raw = r#"{"ok":true,"api_key":"sk secret with spaces","nested":{"refresh_token":"refresh-secret"}}"#;

        let redacted = redact_sensitive_text(raw);

        assert!(!redacted.contains("sk secret"));
        assert!(!redacted.contains("refresh-secret"));
        assert_eq!(
            redacted,
            r#"{"ok":true,"api_key":[redacted],"nested":{"refresh_token":[redacted]}}"#
        );
    }

    #[test]
    fn redacts_json_escaped_sensitive_keys() {
        let raw = r#"{"api\u005fkey":"escaped-secret","safe":"visible"}"#;

        let redacted = redact_sensitive_text(raw);

        assert!(!redacted.contains("escaped-secret"));
        assert_eq!(redacted, r#"{"api\u005fkey":[redacted],"safe":"visible"}"#);
    }

    #[test]
    fn redacts_complete_structured_secret_values() {
        let raw = r#"{"token":["first","second"],"secret":{"a":"one","b":"two"},"safe":"visible"}"#;

        let redacted = redact_sensitive_text(raw);

        for leaked in ["first", "second", "one", "two"] {
            assert!(!redacted.contains(leaked), "{leaked} leaked in {redacted}");
        }
        assert_eq!(
            redacted,
            r#"{"token":[redacted],"secret":[redacted],"safe":"visible"}"#
        );
    }

    #[test]
    fn redacts_embedded_assignment_inside_json_string_value() {
        let raw = r#"{"input":"OPENAI_API_KEY=sk-secret bearer ghp_secret --password swordfish"}"#;

        let redacted = redact_sensitive_text(raw);

        assert!(!redacted.contains("sk-secret"));
        assert!(redacted.contains("OPENAI_API_KEY=[redacted]"));
    }

    #[test]
    fn redacts_embedded_assignment_values_with_punctuation() {
        let raw = r#"{"input":"TOKEN=first,second]tail","safe":"visible"}"#;

        let redacted = redact_sensitive_text(raw);

        assert!(!redacted.contains("first"));
        assert!(!redacted.contains("second"));
        assert!(!redacted.contains("tail"));
        assert_eq!(redacted, r#"{"input":"TOKEN=[redacted]","safe":"visible"}"#);
    }

    #[test]
    fn redacts_multiple_embedded_assignments_in_one_token() {
        let raw = r#"{"input":"TOKEN=one,API_KEY=two,visible"}"#;

        let redacted = redact_sensitive_text(raw);

        assert!(!redacted.contains("one"));
        assert!(!redacted.contains("two"));
        assert_eq!(
            redacted,
            r#"{"input":"TOKEN=[redacted],API_KEY=[redacted]"}"#
        );
    }

    #[test]
    fn redacts_url_query_secret_assignments() {
        let raw = "https://example.test/callback?api_key=sk-secret&token=ghp-secret&safe=visible";

        let redacted = redact_sensitive_text(raw);

        assert!(!redacted.contains("sk-secret"));
        assert!(!redacted.contains("ghp-secret"));
        assert_eq!(
            redacted,
            "https://example.test/callback?api_key=[redacted]&token=[redacted]&safe=visible"
        );
    }

    #[test]
    fn redacts_url_fragment_secret_assignments() {
        let raw = "https://example.test/callback#token=ghp-secret&safe=visible";

        let redacted = redact_sensitive_text(raw);

        assert!(!redacted.contains("ghp-secret"));
        assert_eq!(
            redacted,
            "https://example.test/callback#token=[redacted]&safe=visible"
        );
    }
}
