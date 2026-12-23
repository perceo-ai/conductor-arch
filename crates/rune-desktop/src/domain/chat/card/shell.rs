//! Whether a shell command only reads, and which files it names.
//!
//! A command card that only looked at files reads better as "Read a.rs"
//! than as the `sed` line that did it. But a write shown as a read hides
//! the command that changed the file, so anything this cannot see through
//! is not a read: every command in a pipeline or list must be one, and a
//! redirection into a file, a substitution, or a write flag rules it out.

use super::sed;
use crate::domain::text::base_name;

/// How many file names a read shows before the rest are left out.
const TARGETS_SHOWN: usize = 3;

/// Shells whose `-c` argument is the real command.
const SHELLS: [&str; 3] = ["zsh", "bash", "sh"];

/// Programs that cannot change anything, whatever their arguments.
const READERS: [&str; 7] = ["cat", "head", "ls", "nl", "pwd", "tail", "wc"];

/// `find` actions that change or run something.
const FIND_ACTIONS: [&str; 9] = [
    "-delete", "-exec", "-execdir", "-ok", "-okdir", "-fls", "-fprint", "-fprint0", "-fprintf",
];

const GIT_READS: [&str; 5] = ["diff", "grep", "log", "show", "status"];

/// What a read-only `command` shows as its target: the files it names, or
/// the command itself when it names none (a search is its pattern). `None`
/// when the command may have changed something.
#[must_use]
pub fn read_only_target(command: &str) -> Option<String> {
    let inner = unwrap(command);
    let commands = simple_commands(&inner)?;
    if commands.is_empty() || !commands.iter().all(|words| is_read_only(words)) {
        return None;
    }
    let targets = targets(&inner);
    Some(if targets.is_empty() { inner } else { targets })
}

/// The command inside `env A=b bash -lc "..."`, or `command` itself.
#[must_use]
pub fn unwrap(command: &str) -> String {
    let trimmed = command.trim();
    inner_command(trimmed).map_or_else(|| trimmed.to_owned(), unquote)
}

fn take_word(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start();
    if text.is_empty() {
        return None;
    }
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    let (word, rest) = text.split_at(end);
    Some((word, rest.trim_start()))
}

fn inner_command(command: &str) -> Option<&str> {
    let (mut word, mut rest) = take_word(command)?;
    while word == "env" {
        let (assignment, after) = take_word(rest)?;
        let (name, value) = assignment.split_once('=')?;
        if name.is_empty() || value.is_empty() {
            return None;
        }
        (word, rest) = take_word(after)?;
    }
    let program = word.strip_prefix('/').unwrap_or(word);
    let program = program
        .strip_prefix("usr/bin/")
        .or_else(|| program.strip_prefix("bin/"))
        .unwrap_or(program);
    if !SHELLS.contains(&program) {
        return None;
    }
    let (flag, script) = take_word(rest)?;
    (matches!(flag, "-c" | "-lc") && !script.is_empty()).then_some(script)
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    let mut characters = value.chars();
    let (Some(first), Some(last)) = (characters.next(), characters.next_back()) else {
        return value.to_owned();
    };
    if first != last || !matches!(first, '"' | '\'') {
        return value.to_owned();
    }
    let mut out = String::with_capacity(value.len());
    let mut inner = characters.peekable();
    while let Some(character) = inner.next() {
        let escaped = character == '\\' && matches!(inner.peek(), Some('"' | '\'' | '\\'));
        match (escaped, inner.peek().copied()) {
            (true, Some(next)) => {
                out.push(next);
                inner.next();
            }
            _ => out.push(character),
        }
    }
    out
}

fn is_read_only(words: &[String]) -> bool {
    let Some((program, args)) = words.split_first() else {
        return false;
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let sub = args.first().copied().unwrap_or_default();
    let action = args.get(1).copied().unwrap_or_default();
    let has_flag = |flag: &str| {
        args.iter().any(|arg| {
            arg.strip_prefix(flag)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
        })
    };
    match base_name(program) {
        program if READERS.contains(&program) => true,
        // `--pre` runs a program on every file.
        "rg" => !has_flag("--pre"),
        "find" => !args.iter().any(|arg| FIND_ACTIONS.contains(arg)),
        "sed" => sed::only_prints(&args),
        "git" => GIT_READS.contains(&sub) && !has_flag("--output"),
        // A method or a field makes it a request that can change something.
        "gh" if sub == "api" => !args.iter().any(|arg| {
            ["-X", "-f", "-F"]
                .iter()
                .any(|short| arg.starts_with(short))
                || ["--method", "--field", "--raw-field", "--input"]
                    .iter()
                    .any(|long| has_exact(arg, long))
        }),
        "gh" if sub == "pr" => ["checks", "view", "diff", "status"].contains(&action),
        "gh" if sub == "run" || sub == "issue" => ["list", "view"].contains(&action),
        _ => false,
    }
}

fn has_exact(arg: &str, flag: &str) -> bool {
    arg.strip_prefix(flag)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
}

/// A harmless redirection at the start of `text` (`>&1`, `>>/dev/null`):
/// how many bytes it takes. Anything else after `>` writes a file.
fn harmless_redirect(text: &str) -> Option<usize> {
    let after = text.strip_prefix(">>").or_else(|| text.strip_prefix('>'))?;
    let target = after.trim_start();
    let length = if let Some(descriptor) = target.strip_prefix('&') {
        let digits = descriptor.chars().take_while(char::is_ascii_digit).count();
        (digits > 0).then_some(1 + digits)?
    } else {
        target
            .strip_prefix("/dev/null")
            .map(|_| "/dev/null".len())?
    };
    let rest = target.get(length..)?;
    let ends = rest
        .chars()
        .next()
        .is_none_or(|next| next.is_whitespace() || matches!(next, '|' | ';' | '&'));
    ends.then(|| text.len() - rest.len())
}

/// A command line's simple commands, each as its words with quotes removed,
/// split on unquoted `|`, `;`, `&` and newlines. `None` when the line does
/// something the words do not show: a redirection into a file, a command or
/// process substitution, a subshell, or a quote left open.
fn simple_commands(line: &str) -> Option<Vec<Vec<String>>> {
    let mut commands = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word: Option<String> = None;
    let mut quote: Option<char> = None;
    let mut rest = line;
    while let Some(character) = rest.chars().next() {
        let after = rest.get(character.len_utf8()..).unwrap_or_default();
        let mut skip = character.len_utf8();
        if quote == Some('\'') {
            if character == '\'' {
                quote = None;
            } else {
                word.get_or_insert_default().push(character);
            }
        } else if character == '`' || (character == '$' && after.starts_with('(')) {
            return None;
        } else if character == '\\' {
            let escaped = after.chars().next();
            word.get_or_insert_default().extend(escaped);
            skip += escaped.map_or(0, char::len_utf8);
        } else if quote == Some('"') {
            if character == '"' {
                quote = None;
            } else {
                word.get_or_insert_default().push(character);
            }
        } else if matches!(character, '\'' | '"') {
            quote = Some(character);
            word.get_or_insert_default();
        } else if character == '(' {
            // `<(...)`, `=(...)` and subshells run a command of their own.
            return None;
        } else if character == '>' {
            skip = harmless_redirect(rest)?;
            // The descriptor in front (`2>`) is part of the redirection.
            if word
                .as_ref()
                .is_some_and(|w| w.chars().all(|c| c.is_ascii_digit()))
            {
                word = None;
            }
        } else if matches!(character, '|' | ';' | '&' | '\n') {
            words.extend(word.take());
            if !words.is_empty() {
                commands.push(std::mem::take(&mut words));
            }
        } else if character.is_whitespace() {
            words.extend(word.take());
        } else {
            word.get_or_insert_default().push(character);
        }
        rest = rest.get(skip..).unwrap_or_default();
    }
    if quote.is_some() {
        return None;
    }
    words.extend(word);
    if !words.is_empty() {
        commands.push(words);
    }
    Some(commands)
}

const fn path_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '/' | '@' | '+' | '-')
}

/// The part of `token` that reads as a path (`src/a.rs`, `./a`) or as a
/// file name with an extension (`a.rs`).
fn path_in(token: &str) -> Option<&str> {
    let run_end = token.find(|c| !path_character(c)).unwrap_or(token.len());
    let run = token.get(..run_end)?;
    if let Some(slash) = run.find('/') {
        let folder_ok = run.get(..slash)?.chars().all(|c| !matches!(c, '@' | '+'));
        if folder_ok && run.len() > slash + 1 {
            return Some(run);
        }
    }
    let name = run.split('/').next()?;
    let dot = name
        .char_indices()
        .filter(|(index, c)| *c == '.' && *index > 0)
        .map(|(index, _)| index)
        .filter(|dot| {
            name.get(dot + 1..)
                .and_then(|tail| tail.chars().next())
                .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
        })
        .next_back()?;
    let tail = name.get(dot + 1..)?;
    let tail_end = tail.find(['.', '@']).unwrap_or(tail.len());
    name.get(..dot + 1 + tail_end)
}

/// A `sed -n` range such as `1,80p`: it has a dot-free shape but is worth
/// ruling out by name, since it sits where a file would.
fn is_line_range(target: &str) -> bool {
    let Some(range) = target.strip_suffix('p') else {
        return false;
    };
    let mut parts = range.split(',');
    let all_digits = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
    parts.next().is_some_and(all_digits)
        && parts.next().is_none_or(all_digits)
        && parts.next().is_none()
}

/// Up to three file names `command` mentions, without their folders.
fn targets(command: &str) -> String {
    let mut names: Vec<&str> = Vec::new();
    // A quoted phrase with a space in it is a script or a pattern, never a
    // file: `'/fn /p'` is not a file called `p`.
    let mut quote: Option<char> = None;
    for token in command.split_whitespace() {
        let inside = quote.is_some();
        for character in token.chars().filter(|c| matches!(c, '\'' | '"')) {
            quote = match quote {
                None => Some(character),
                Some(open) if open == character => None,
                open => open,
            };
        }
        if inside || quote.is_some() {
            continue;
        }
        let Some(path) = path_in(token) else { continue };
        if is_line_range(path) || path.starts_with("http") {
            continue;
        }
        let name = base_name(path);
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names.truncate(TARGETS_SHOWN);
    names.join(", ")
}
