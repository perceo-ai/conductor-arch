//! Turning a key press into the bytes a terminal program expects.
//!
//! The Electron app left this to xterm.js. Here it is one pure function, so
//! every key the terminal understands is listed and tested in one place.
//! The daemon keeps the emulator and does not report its modes, so cursor
//! keys are always sent in normal (not application) mode.

use rune::{Key, KeyEvent, Mods};

const ESCAPE: char = '\u{1b}';
const DELETE: char = '\u{7f}';
const BACKSPACE: char = '\u{8}';

/// What a key press means while a terminal has focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAction {
    /// Send these bytes to the shell.
    Send(String),
    /// Send the clipboard's text to the shell.
    Paste,
    /// Move keyboard focus out of the terminal, back to its tab. Tab cannot
    /// do this, because the shell needs Tab for completion.
    Leave,
    /// Not the terminal's key: let the app's shortcuts have it.
    Pass,
}

/// Which keyboard conventions apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// Command is the shortcut key; Control always means a control character.
    Mac,
    /// Control is both the shortcut key and the control-character key, so
    /// copy and paste take Shift as well.
    Other,
}

impl Platform {
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Other
        }
    }
}

/// Decide what `event` does in a focused terminal.
#[must_use]
pub fn action(event: &KeyEvent, platform: Platform) -> KeyAction {
    let mods = event.mods;
    if event.key == Key::Escape && mods.shift && !mods.ctrl && !mods.alt && !mods.cmd {
        return KeyAction::Leave;
    }
    if is_paste(event, platform) {
        return KeyAction::Paste;
    }
    if is_app_shortcut(event, platform) {
        return KeyAction::Pass;
    }
    encode(event, platform).map_or(KeyAction::Pass, KeyAction::Send)
}

/// Clipboard text as a terminal sends it: Return ends a line, as if typed.
#[must_use]
pub fn pasted(text: &str) -> String {
    text.replace("\r\n", "\r").replace('\n', "\r")
}

fn is_paste(event: &KeyEvent, platform: Platform) -> bool {
    let mods = event.mods;
    match (platform, &event.key) {
        (Platform::Mac, Key::Command('v')) => !mods.ctrl && !mods.alt,
        (Platform::Other, Key::Command('v')) => mods.shift && !mods.alt,
        (Platform::Other, Key::Insert) => mods.shift && !mods.ctrl && !mods.alt,
        _ => false,
    }
}

/// Keys the app keeps: anything with Command on a Mac, anything with the
/// Super key elsewhere, and Control+Shift+letter where Control is the
/// shortcut key.
fn is_app_shortcut(event: &KeyEvent, platform: Platform) -> bool {
    let mods = event.mods;
    match platform {
        Platform::Mac => mods.cmd,
        Platform::Other => {
            mods.logo || (mods.shift && mods.ctrl && matches!(event.key, Key::Command(_)))
        }
    }
}

fn encode(event: &KeyEvent, platform: Platform) -> Option<String> {
    let mods = event.mods;
    match &event.key {
        Key::Text(text) => Some(typed(text, mods, platform)),
        Key::Command(letter) => control(*letter).map(|byte| meta(byte.to_string(), mods.alt)),
        Key::Enter => Some(meta("\r".to_owned(), mods.alt)),
        Key::Tab if mods.shift => Some(csi("Z")),
        Key::Tab => Some("\t".to_owned()),
        Key::Escape => Some(ESCAPE.to_string()),
        Key::Backspace => {
            let byte = if mods.ctrl { BACKSPACE } else { DELETE };
            Some(meta(byte.to_string(), mods.alt))
        }
        Key::Up => Some(cursor('A', mods)),
        Key::Down => Some(cursor('B', mods)),
        Key::Right => Some(cursor('C', mods)),
        Key::Left => Some(cursor('D', mods)),
        Key::Home => Some(cursor('H', mods)),
        Key::End => Some(cursor('F', mods)),
        Key::Insert => Some(tilde(2, mods)),
        Key::Delete => Some(tilde(3, mods)),
        // Shift+Page Up and Shift+Page Down scroll the dock's own history.
        Key::PageUp if !mods.shift => Some(tilde(5, mods)),
        Key::PageDown if !mods.shift => Some(tilde(6, mods)),
        Key::Function(number) => function(*number, mods),
        _ => None,
    }
}

/// Text from the keyboard: itself, a control character when Control is held,
/// or Escape-prefixed when Alt is the Meta key.
fn typed(text: &str, mods: Mods, platform: Platform) -> String {
    // Control+Alt is AltGr off the Mac: the text is what the person typed.
    let alt_gr = platform == Platform::Other && mods.ctrl && mods.alt;
    if mods.ctrl
        && !alt_gr
        && let Some(byte) = single(text).and_then(control)
    {
        return meta(byte.to_string(), mods.alt);
    }
    // Option composes characters on a Mac, so only elsewhere is Alt a prefix.
    meta(
        text.to_owned(),
        platform == Platform::Other && mods.alt && !alt_gr,
    )
}

fn single(text: &str) -> Option<char> {
    let mut chars = text.chars();
    chars.next().filter(|_| chars.next().is_none())
}

/// The control character a key makes with Control held.
fn control(key: char) -> Option<char> {
    let code = match key.to_ascii_lowercase() {
        letter @ 'a'..='z' => u32::from(letter) - u32::from('a') + 1,
        '@' | ' ' | '2' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '-' | '7' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    };
    char::from_u32(code)
}

fn meta(bytes: String, alt: bool) -> String {
    if alt {
        format!("{ESCAPE}{bytes}")
    } else {
        bytes
    }
}

fn csi(rest: &str) -> String {
    format!("{ESCAPE}[{rest}")
}

/// The xterm modifier parameter: 1 for none, plus 1 for Shift, 2 for Alt and
/// 4 for Control.
fn modifier(mods: Mods) -> Option<u8> {
    let code = 1 + u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.ctrl);
    (code > 1).then_some(code)
}

/// Arrows, Home and End: `CSI A`, or `CSI 1 ; m A` with modifiers.
fn cursor(letter: char, mods: Mods) -> String {
    match modifier(mods) {
        Some(code) => csi(&format!("1;{code}{letter}")),
        None => csi(&letter.to_string()),
    }
}

/// Insert, Delete, Page Up and the like: `CSI n ~`, or `CSI n ; m ~`.
fn tilde(number: u8, mods: Mods) -> String {
    match modifier(mods) {
        Some(code) => csi(&format!("{number};{code}~")),
        None => csi(&format!("{number}~")),
    }
}

fn function(number: u8, mods: Mods) -> Option<String> {
    let letter = match number {
        1 => 'P',
        2 => 'Q',
        3 => 'R',
        4 => 'S',
        5 => return Some(tilde(15, mods)),
        6..=10 => return Some(tilde(number + 11, mods)),
        11 | 12 => return Some(tilde(number + 12, mods)),
        _ => return None,
    };
    Some(match modifier(mods) {
        Some(code) => csi(&format!("1;{code}{letter}")),
        None => format!("{ESCAPE}O{letter}"),
    })
}

#[cfg(test)]
mod tests {
    use rune::{Key, KeyEvent, Mods};

    use super::{KeyAction, Platform, action};

    fn press(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    fn sent(key: Key, mods: Mods, platform: Platform) -> String {
        match action(&press(key, mods), platform) {
            KeyAction::Send(bytes) => bytes,
            other => panic!("expected bytes, got {other:?}"),
        }
    }

    fn text(value: &str) -> Key {
        Key::Text(value.to_owned())
    }

    /// Control held where Control is also the shortcut key.
    const CTRL_OTHER: Mods = Mods::CTRL.union(Mods::CMD);

    #[test]
    fn typing_is_sent_as_typed() {
        for platform in [Platform::Mac, Platform::Other] {
            assert_eq!(sent(text("a"), Mods::NONE, platform), "a");
            assert_eq!(sent(text("A"), Mods::SHIFT, platform), "A");
            assert_eq!(sent(text("é"), Mods::NONE, platform), "é");
            assert_eq!(sent(text("ls -la"), Mods::NONE, platform), "ls -la");
        }
    }

    #[test]
    fn editing_keys_use_the_bytes_shells_expect() {
        let mac = Platform::Mac;
        assert_eq!(sent(Key::Enter, Mods::NONE, mac), "\r");
        assert_eq!(sent(Key::Tab, Mods::NONE, mac), "\t");
        assert_eq!(sent(Key::Tab, Mods::SHIFT, mac), "\u{1b}[Z");
        assert_eq!(sent(Key::Escape, Mods::NONE, mac), "\u{1b}");
        assert_eq!(sent(Key::Backspace, Mods::NONE, mac), "\u{7f}");
        assert_eq!(sent(Key::Backspace, Mods::CTRL, mac), "\u{8}");
        assert_eq!(sent(Key::Backspace, Mods::ALT, mac), "\u{1b}\u{7f}");
        assert_eq!(sent(Key::Delete, Mods::NONE, mac), "\u{1b}[3~");
        assert_eq!(sent(Key::Insert, Mods::NONE, mac), "\u{1b}[2~");
    }

    #[test]
    fn cursor_keys_are_normal_mode_sequences() {
        let mac = Platform::Mac;
        assert_eq!(sent(Key::Up, Mods::NONE, mac), "\u{1b}[A");
        assert_eq!(sent(Key::Down, Mods::NONE, mac), "\u{1b}[B");
        assert_eq!(sent(Key::Right, Mods::NONE, mac), "\u{1b}[C");
        assert_eq!(sent(Key::Left, Mods::NONE, mac), "\u{1b}[D");
        assert_eq!(sent(Key::Home, Mods::NONE, mac), "\u{1b}[H");
        assert_eq!(sent(Key::End, Mods::NONE, mac), "\u{1b}[F");
        assert_eq!(sent(Key::PageUp, Mods::NONE, mac), "\u{1b}[5~");
        assert_eq!(sent(Key::PageDown, Mods::NONE, mac), "\u{1b}[6~");
    }

    #[test]
    fn modifiers_on_cursor_keys_follow_xterm() {
        let mac = Platform::Mac;
        assert_eq!(sent(Key::Right, Mods::SHIFT, mac), "\u{1b}[1;2C");
        assert_eq!(sent(Key::Left, Mods::ALT, mac), "\u{1b}[1;3D");
        assert_eq!(sent(Key::Up, Mods::CTRL, mac), "\u{1b}[1;5A");
        assert_eq!(
            sent(Key::End, Mods::CTRL.union(Mods::SHIFT), mac),
            "\u{1b}[1;6F"
        );
        assert_eq!(sent(Key::Delete, Mods::CTRL, mac), "\u{1b}[3;5~");
    }

    #[test]
    fn function_keys_follow_xterm() {
        let mac = Platform::Mac;
        assert_eq!(sent(Key::Function(1), Mods::NONE, mac), "\u{1b}OP");
        assert_eq!(sent(Key::Function(4), Mods::NONE, mac), "\u{1b}OS");
        assert_eq!(sent(Key::Function(5), Mods::NONE, mac), "\u{1b}[15~");
        assert_eq!(sent(Key::Function(6), Mods::NONE, mac), "\u{1b}[17~");
        assert_eq!(sent(Key::Function(10), Mods::NONE, mac), "\u{1b}[21~");
        assert_eq!(sent(Key::Function(11), Mods::NONE, mac), "\u{1b}[23~");
        assert_eq!(sent(Key::Function(12), Mods::NONE, mac), "\u{1b}[24~");
        assert_eq!(sent(Key::Function(2), Mods::SHIFT, mac), "\u{1b}[1;2Q");
        assert_eq!(
            action(&press(Key::Function(13), Mods::NONE), mac),
            KeyAction::Pass
        );
    }

    #[test]
    fn control_makes_control_characters_on_every_platform() {
        assert_eq!(sent(text("c"), Mods::CTRL, Platform::Mac), "\u{3}");
        assert_eq!(sent(text("d"), Mods::CTRL, Platform::Mac), "\u{4}");
        assert_eq!(sent(text("["), Mods::CTRL, Platform::Mac), "\u{1b}");
        assert_eq!(sent(text(" "), Mods::CTRL, Platform::Mac), "\u{0}");
        assert_eq!(
            sent(Key::Command('c'), CTRL_OTHER, Platform::Other),
            "\u{3}"
        );
        assert_eq!(
            sent(Key::Command('z'), CTRL_OTHER, Platform::Other),
            "\u{1a}"
        );
        assert_eq!(
            sent(Key::Command('l'), CTRL_OTHER, Platform::Other),
            "\u{c}"
        );
    }

    #[test]
    fn alt_is_meta_except_where_option_composes() {
        assert_eq!(sent(text("b"), Mods::ALT, Platform::Other), "\u{1b}b");
        assert_eq!(sent(text("∫"), Mods::ALT, Platform::Mac), "∫");
        assert_eq!(sent(Key::Enter, Mods::ALT, Platform::Mac), "\u{1b}\r");
        // AltGr: Control and Alt together type a character.
        let alt_gr = Mods::CTRL.union(Mods::ALT).union(Mods::CMD);
        assert_eq!(sent(text("@"), alt_gr, Platform::Other), "@");
    }

    #[test]
    fn paste_uses_the_platform_chord() {
        assert_eq!(
            action(&press(Key::Command('v'), Mods::CMD), Platform::Mac),
            KeyAction::Paste
        );
        assert_eq!(
            action(
                &press(Key::Command('v'), CTRL_OTHER.union(Mods::SHIFT)),
                Platform::Other
            ),
            KeyAction::Paste
        );
        assert_eq!(
            action(&press(Key::Insert, Mods::SHIFT), Platform::Other),
            KeyAction::Paste
        );
        // Plain Control+V is the shell's "quote next character".
        assert_eq!(
            sent(Key::Command('v'), CTRL_OTHER, Platform::Other),
            "\u{16}"
        );
    }

    #[test]
    fn app_shortcuts_are_left_for_the_app() {
        for key in ['k', 'j', '[', ',', 'c'] {
            assert_eq!(
                action(&press(Key::Command(key), Mods::CMD), Platform::Mac),
                KeyAction::Pass,
                "command+{key}"
            );
        }
        assert_eq!(
            action(
                &press(Key::Command('c'), CTRL_OTHER.union(Mods::SHIFT)),
                Platform::Other
            ),
            KeyAction::Pass
        );
        assert_eq!(
            action(&press(text("a"), Mods::LOGO), Platform::Other),
            KeyAction::Pass
        );
        assert_eq!(
            action(&press(Key::PageUp, Mods::SHIFT), Platform::Mac),
            KeyAction::Pass
        );
    }

    #[test]
    fn pasted_lines_end_with_return() {
        assert_eq!(super::pasted("ls\r\npwd\nwhoami"), "ls\rpwd\rwhoami");
    }

    #[test]
    fn shift_escape_leaves_the_terminal() {
        for platform in [Platform::Mac, Platform::Other] {
            assert_eq!(
                action(&press(Key::Escape, Mods::SHIFT), platform),
                KeyAction::Leave
            );
            assert_eq!(sent(Key::Escape, Mods::NONE, platform), "\u{1b}");
        }
    }
}
