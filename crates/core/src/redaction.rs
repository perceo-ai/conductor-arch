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
                .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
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

fn embedded_assignment_value_end(part: &str, value_start: usize) -> usize {
    let quote_or_whitespace_end = part[value_start..]
        .char_indices()
        .find(|(_, ch)| ch.is_whitespace() || matches!(ch, '"' | '\'' | '&' | '#'))
        .map(|(offset, _)| value_start + offset)
        .unwrap_or(part.len());

    let next_assignment_start =
        find_embedded_assignment_secret(part, value_start).map(|(key_start, _, _)| {
            part[..key_start]
                .char_indices()
                .rev()
                .find_map(|(index, ch)| matches!(ch, ',' | ';' | '&' | '#').then_some(index))
                .unwrap_or(key_start)
        });

    next_assignment_start
        .map(|index| index.min(quote_or_whitespace_end))
        .unwrap_or(quote_or_whitespace_end)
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
