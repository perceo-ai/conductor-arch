//! Whether a `sed` invocation only prints.
//!
//! Its options are read the way sed reads them: a script may be attached to
//! `-e` or be the first operand. Each script must have a shape known to
//! print: an addressed `p`, `q`, `d`, `=` or `l`, or an `s///` whose flags
//! write nothing. Anything else (`-i`, `-f`, a `w` or `e` command however
//! it is spelled) is not a read.

/// Short options that change nothing about what sed can touch.
const SHORT_FLAGS: [char; 6] = ['n', 'E', 'r', 's', 'u', 'z'];

const LONG_FLAGS: [&str; 8] = [
    "--quiet",
    "--silent",
    "--regexp-extended",
    "--separate",
    "--unbuffered",
    "--null-data",
    "--posix",
    "--sandbox",
];

/// Whether `sed` with `args` can only print.
pub fn only_prints(args: &[&str]) -> bool {
    let Some(scripts) = scripts(args) else {
        return false;
    };
    !scripts.is_empty()
        && scripts
            .iter()
            .all(|script| script.split([';', '\n']).all(prints))
}

/// The scripts sed would run, or `None` when an option is not known to be
/// harmless.
fn scripts<'a>(args: &[&'a str]) -> Option<Vec<&'a str>> {
    let mut scripts = Vec::new();
    let mut first_operand = None;
    let mut only_operands = false;
    let mut args = args.iter().copied();
    while let Some(arg) = args.next() {
        if only_operands || arg == "-" || !arg.starts_with('-') {
            first_operand.get_or_insert(arg);
        } else if arg == "--" {
            only_operands = true;
        } else if let Some(long) = arg.strip_prefix("--") {
            match long.split_once('=') {
                Some(("expression", script)) => scripts.push(script),
                None if long == "expression" => scripts.push(args.next()?),
                _ if LONG_FLAGS.contains(&arg) => {}
                _ => return None,
            }
        } else {
            let flags = arg.get(1..)?;
            for (index, flag) in flags.char_indices() {
                if flag == 'e' {
                    let attached = flags.get(index + 1..).filter(|rest| !rest.is_empty());
                    scripts.push(match attached {
                        Some(script) => script,
                        None => args.next()?,
                    });
                    break;
                }
                if !SHORT_FLAGS.contains(&flag) {
                    return None;
                }
            }
        }
    }
    if scripts.is_empty() {
        scripts.extend(first_operand);
    }
    Some(scripts)
}

fn prints(command: &str) -> bool {
    let command = command.trim();
    prints_lines(command) || substitutes(command)
}

/// An address: a line number, `$`, or `/pattern/`. Returns what follows it.
fn address(text: &str) -> Option<&str> {
    if let Some(rest) = text.strip_prefix('$') {
        return Some(rest);
    }
    if let Some(pattern) = text.strip_prefix('/') {
        return delimited(pattern, '/');
    }
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    (digits > 0).then(|| text.get(digits..)).flatten()
}

/// Skip to just past the next unescaped `delimiter`.
fn delimited(text: &str, delimiter: char) -> Option<&str> {
    let mut characters = text.char_indices();
    while let Some((index, character)) = characters.next() {
        if character == '\\' {
            characters.next()?;
        } else if character == delimiter {
            return text.get(index + character.len_utf8()..);
        }
    }
    None
}

/// `[address[,address]][!][pPqd=l]`.
fn prints_lines(command: &str) -> bool {
    let mut rest = address(command).unwrap_or(command);
    if let Some(second) = rest.trim_start().strip_prefix(',') {
        let second = second.trim_start();
        let relative = second
            .strip_prefix(['+', '~'])
            .filter(|digits| digits.starts_with(|c: char| c.is_ascii_digit()));
        let Some(after) = address(relative.unwrap_or(second)) else {
            return false;
        };
        rest = after;
    }
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('!').unwrap_or(rest).trim_start();
    matches!(rest, "" | "p" | "P" | "q" | "d" | "=" | "l")
}

/// `[n[,m]]s<d>pattern<d>replacement<d>flags`, with flags that write
/// nothing.
fn substitutes(command: &str) -> bool {
    let digits = |text: &str| text.chars().take_while(char::is_ascii_digit).count();
    let mut rest = command;
    let first = digits(rest);
    if first > 0 {
        rest = rest.get(first..).unwrap_or_default();
        if let Some(second) = rest.strip_prefix(',') {
            let count = digits(second);
            if count == 0 {
                return false;
            }
            rest = second.get(count..).unwrap_or_default();
        }
    }
    let Some(body) = rest.trim_start().strip_prefix('s') else {
        return false;
    };
    let Some(delimiter) = body.chars().next() else {
        return false;
    };
    let flags = body
        .get(delimiter.len_utf8()..)
        .and_then(|pattern| delimited(pattern, delimiter))
        .and_then(|replacement| delimited(replacement, delimiter));
    flags.is_some_and(|flags| {
        flags
            .chars()
            .all(|flag| flag.is_ascii_digit() || matches!(flag, 'g' | 'p' | 'i' | 'I' | 'm'))
    })
}
