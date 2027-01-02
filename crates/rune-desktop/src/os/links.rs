//! The link policy: where a link in agent output is allowed to go.
//!
//! Links come from untrusted text, so every one is classified before anything
//! opens. The table:
//!
//! | Link | Goes to |
//! | --- | --- |
//! | `http:`, `https:`, `mailto:` | the person's browser or mail app |
//! | `#fragment` | nowhere: it stays on the page |
//! | a relative path, an absolute path inside the workspace, `file:` inside the workspace | a file tab in the app |
//! | a path or `file:` URL outside the workspace | refused |
//! | any other scheme (`javascript:`, `data:`, `vscode:`...) | refused |
//!
//! Nothing here opens anything; [`super::open::follow_link`] acts on the
//! answer.

/// Schemes handed to the operating system. Rune's `open_url` allows the same
/// three and nothing else.
const EXTERNAL_SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// A file inside the workspace that a link points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLink {
    /// Relative to the workspace root, `/`-separated, with no `.` or `..`.
    pub path: String,
    /// The line the link names (`main.rs:12`, `main.rs#L12`), counted from 1.
    pub line: Option<u32>,
}

/// Why a link goes nowhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// There is no link.
    Empty,
    /// A scheme that is neither a web link nor a file.
    Scheme,
    /// A file that is not inside the workspace, or no workspace to look in.
    OutsideWorkspace,
}

/// What to do with a link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    /// Open in the browser or mail app.
    External(String),
    /// Open as a file tab.
    File(FileLink),
    /// A `#fragment`: the page handles it.
    InPage,
    Refused(Refusal),
}

/// Classify `href` for a chat or panel showing the workspace at `root`.
#[must_use]
pub fn classify(href: &str, root: Option<&str>) -> LinkTarget {
    let href = href.trim();
    if href.is_empty() {
        return LinkTarget::Refused(Refusal::Empty);
    }
    if href.starts_with('#') {
        return LinkTarget::InPage;
    }
    match scheme(href) {
        Some(scheme) if is_external(scheme) => LinkTarget::External(href.to_owned()),
        Some(scheme) if !scheme.eq_ignore_ascii_case("file") => {
            LinkTarget::Refused(Refusal::Scheme)
        }
        _ => schemeless_web_link(href).map_or_else(
            || {
                workspace_file(href, root).map_or(
                    LinkTarget::Refused(Refusal::OutsideWorkspace),
                    LinkTarget::File,
                )
            },
            LinkTarget::External,
        ),
    }
}

fn is_external(scheme: &str) -> bool {
    EXTERNAL_SCHEMES
        .iter()
        .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
}

/// The scheme of `href`, when it has one. A scheme is at least two characters
/// long, so the drive letter of `C:/work` is not one.
fn scheme(href: &str) -> Option<&str> {
    let (scheme, _) = href.split_once(':')?;
    let mut characters = scheme.chars();
    let starts_with_letter = characters.next().is_some_and(|c| c.is_ascii_alphabetic());
    let rest_is_valid =
        characters.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
    (scheme.len() >= 2 && starts_with_letter && rest_is_valid).then_some(scheme)
}

fn schemeless_web_link(href: &str) -> Option<String> {
    let host = href
        .split_once(['/', '?', '#'])
        .map_or(href, |(host, _)| host);
    (host.strip_prefix("www.").is_some_and(valid_host)).then(|| format!("https://{href}"))
}

fn valid_host(host: &str) -> bool {
    let labels: Vec<_> = host.split('.').collect();
    let Some(last) = labels.last() else {
        return false;
    };
    if labels.len() < 2 {
        return false;
    }
    let valid_label = |label: &&str| {
        !label.is_empty()
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-'))
            && label
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_alphanumeric())
            && label
                .bytes()
                .last()
                .is_some_and(|byte| byte.is_ascii_alphanumeric())
    };
    last.len() >= 2
        && last.bytes().all(|byte| byte.is_ascii_alphabetic())
        && labels.iter().all(valid_label)
}

/// The workspace file `href` points at: a relative path, an absolute path
/// under `root`, or a `file:` URL under `root`. `None` when it leaves the
/// workspace.
#[must_use]
pub fn workspace_file(href: &str, root: Option<&str>) -> Option<FileLink> {
    let href = href.trim();
    if href.is_empty() || href.starts_with('#') {
        return None;
    }
    let (location, fragment) = match href.split_once('#') {
        Some((location, fragment)) => (location, Some(fragment)),
        None => (href, None),
    };
    let location = location.split_once('?').map_or(location, |(path, _)| path);
    let path = match scheme(location) {
        Some(scheme) if scheme.eq_ignore_ascii_case("file") => file_url_path(location)?,
        Some(_) => return None,
        None => percent_decode(location),
    };
    let path = path.replace('\\', "/");
    let (path, suffix_line) = split_line_suffix(&path);
    let relative = if path.starts_with('/') || has_drive(path) {
        strip_root(path, root?)?
    } else {
        path
    };
    Some(FileLink {
        path: normalize(relative)?,
        line: suffix_line.or_else(|| fragment.and_then(fragment_line)),
    })
}

/// The path of a `file:` URL: `file:///C:/x` and `file:///home/x`.
fn file_url_path(url: &str) -> Option<String> {
    let rest = url.get("file:".len()..)?;
    let rest = match rest.strip_prefix("//") {
        // `file://host/path`: only the local host is a local file.
        Some(after) => {
            let (host, path) = after.split_at(after.find('/')?);
            if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
                return None;
            }
            path
        }
        None => rest,
    };
    let path = percent_decode(rest);
    let drive = path
        .strip_prefix('/')
        .filter(|after| has_drive(&after.replace('\\', "/")));
    Some(drive.map_or_else(|| path.clone(), str::to_owned))
}

/// Whether `path` starts with a Windows drive: `C:/`.
fn has_drive(path: &str) -> bool {
    let mut characters = path.chars();
    characters.next().is_some_and(|c| c.is_ascii_alphabetic())
        && characters.next() == Some(':')
        && characters.next() == Some('/')
}

/// Split `main.rs:12:4` into `main.rs` and line 12.
fn split_line_suffix(path: &str) -> (&str, Option<u32>) {
    let number = |text: &str| {
        (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse::<u32>().ok())
            .flatten()
    };
    let Some((before, last)) = path.rsplit_once(':') else {
        return (path, None);
    };
    let Some(last) = number(last) else {
        return (path, None);
    };
    match before.rsplit_once(':') {
        // `path:line:column`
        Some((path, line)) if number(line).is_some() => (path, number(line)),
        _ => (before, Some(last)),
    }
}

/// The line of a `#L12` or `#L12-L20` fragment.
fn fragment_line(fragment: &str) -> Option<u32> {
    let digits: String = fragment
        .strip_prefix(['L', 'l'])?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// `path` relative to `root`, when it is inside it. Drive paths compare
/// without regard to case, as Windows does.
fn strip_root<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    let root = root.replace('\\', "/");
    let root = root.trim_end_matches('/');
    let head = path.get(..root.len())?;
    let inside = if has_drive(&format!("{root}/")) {
        head.eq_ignore_ascii_case(root)
    } else {
        head == root
    };
    let rest = path.get(root.len()..)?;
    (inside && rest.starts_with('/')).then(|| rest.trim_start_matches('/'))
}

/// Resolve `.` and `..`. `None` when the path climbs out of the workspace or
/// names nothing.
fn normalize(relative: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Decode `%20`-style escapes. Text that does not decode to UTF-8 is kept as
/// written.
fn percent_decode(text: &str) -> String {
    let hex = |byte: u8| {
        char::from(byte)
            .to_digit(16)
            .and_then(|d| u8::try_from(d).ok())
    };
    let mut bytes = text.bytes();
    let mut decoded = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            decoded.push(byte);
            continue;
        }
        let mut ahead = bytes.clone();
        match (ahead.next().and_then(hex), ahead.next().and_then(hex)) {
            (Some(high), Some(low)) => {
                decoded.push(high * 16 + low);
                bytes = ahead;
            }
            _ => decoded.push(byte),
        }
    }
    String::from_utf8(decoded).unwrap_or_else(|_| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{FileLink, LinkTarget, Refusal, classify, workspace_file};

    const ROOT: &str = "/home/ada/work/tokyo";

    fn file(path: &str, line: Option<u32>) -> LinkTarget {
        LinkTarget::File(FileLink {
            path: path.to_owned(),
            line,
        })
    }

    /// The policy table from the module documentation, row by row.
    #[test]
    fn the_policy_table() {
        let external = |href: &str| LinkTarget::External(href.to_owned());
        let cases = [
            // Allowed: the browser or the mail app.
            (
                "https://example.com/a?b=1#c",
                external("https://example.com/a?b=1#c"),
            ),
            ("http://localhost:3000", external("http://localhost:3000")),
            ("HTTPS://EXAMPLE.COM", external("HTTPS://EXAMPLE.COM")),
            ("mailto:ada@example.com", external("mailto:ada@example.com")),
            ("  https://example.com  ", external("https://example.com")),
            (
                "www.example.com/report.pdf",
                external("https://www.example.com/report.pdf"),
            ),
            // Stays on the page.
            ("#usage", LinkTarget::InPage),
            // File tab.
            ("src/main.rs", file("src/main.rs", None)),
            ("./src/../src/main.rs", file("src/main.rs", None)),
            ("src/main.rs:12", file("src/main.rs", Some(12))),
            ("src/main.rs:12:4", file("src/main.rs", Some(12))),
            ("src/main.rs#L40-L52", file("src/main.rs", Some(40))),
            ("docs/a%20file.md?plain=1", file("docs/a file.md", None)),
            ("/home/ada/work/tokyo/src/lib.rs", file("src/lib.rs", None)),
            (
                "file:///home/ada/work/tokyo/src/lib.rs",
                file("src/lib.rs", None),
            ),
            (
                "file://localhost/home/ada/work/tokyo/a.md",
                file("a.md", None),
            ),
            // Refused.
            ("", LinkTarget::Refused(Refusal::Empty)),
            ("   ", LinkTarget::Refused(Refusal::Empty)),
            ("javascript:alert(1)", LinkTarget::Refused(Refusal::Scheme)),
            (
                "data:text/html,<b>x</b>",
                LinkTarget::Refused(Refusal::Scheme),
            ),
            (
                "vscode://file/etc/passwd",
                LinkTarget::Refused(Refusal::Scheme),
            ),
            (
                "x-apple.systempreferences:privacy",
                LinkTarget::Refused(Refusal::Scheme),
            ),
            (
                "../secrets.txt",
                LinkTarget::Refused(Refusal::OutsideWorkspace),
            ),
            (
                "src/../../secrets.txt",
                LinkTarget::Refused(Refusal::OutsideWorkspace),
            ),
            (
                "/etc/passwd",
                LinkTarget::Refused(Refusal::OutsideWorkspace),
            ),
            (
                "/home/ada/work/tokyo-evil/a.rs",
                LinkTarget::Refused(Refusal::OutsideWorkspace),
            ),
            (
                "file:///etc/passwd",
                LinkTarget::Refused(Refusal::OutsideWorkspace),
            ),
            (
                "file://fileserver/share/a.rs",
                LinkTarget::Refused(Refusal::OutsideWorkspace),
            ),
            (
                "/home/ada/work/tokyo",
                LinkTarget::Refused(Refusal::OutsideWorkspace),
            ),
        ];
        for (href, expected) in cases {
            assert_eq!(classify(href, Some(ROOT)), expected, "{href:?}");
        }
    }

    #[test]
    fn absolute_paths_need_a_workspace_to_be_inside() {
        assert_eq!(
            classify("/home/ada/work/tokyo/a.rs", None),
            LinkTarget::Refused(Refusal::OutsideWorkspace)
        );
        assert_eq!(classify("a.rs", None), file("a.rs", None));
    }

    #[test]
    fn windows_paths_compare_without_case_and_with_either_slash() {
        let root = Some(r"C:\Users\Ada\work");
        let expected = Some(FileLink {
            path: "src/main.rs".to_owned(),
            line: None,
        });
        assert_eq!(
            workspace_file("c:/users/ada/work/src/main.rs", root),
            expected
        );
        assert_eq!(
            workspace_file(r"C:\Users\Ada\work\src\main.rs", root),
            expected
        );
        assert_eq!(
            workspace_file("file:///C:/Users/Ada/work/src/main.rs", root),
            expected
        );
        assert_eq!(workspace_file("D:/Users/Ada/work/src/main.rs", root), None);
    }

    #[test]
    fn a_bad_escape_is_kept_as_written() {
        assert_eq!(classify("100%.md", Some(ROOT)), file("100%.md", None));
        assert_eq!(classify("a%zz.md", Some(ROOT)), file("a%zz.md", None));
    }
}
