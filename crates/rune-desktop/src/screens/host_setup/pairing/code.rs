//! The pairing code: what a phone needs to reach this computer, as a QR
//! code. The payload holds the access token, so it exists only as the
//! pattern of modules that gets painted. It is never text in the element
//! tree, and [`Code`] prints as a placeholder.

use std::fmt;

use qrcode::{Color as Module, EcLevel, QrCode};
use rune::{Color, Shape};
use serde::Serialize;

use super::super::secret::Secret;

/// The format the phone app reads. Bump it when a field changes meaning.
const VERSION: u8 = 1;

/// Blank modules around the code, which a scanner needs to find its edge.
const QUIET: usize = 2;

/// What goes into the code.
pub struct Payload<'a> {
    /// What the phone calls this computer.
    pub label: &'a str,
    pub token: &'a Secret,
    /// `host:port`, as the phone dials it.
    pub address: &'a str,
}

/// The payload on the wire. Field order is the order the phone app's
/// reader was written against.
#[derive(Serialize)]
struct Wire<'a> {
    v: u8,
    label: &'a str,
    token: &'a str,
    address: &'a str,
}

/// A QR code: `side` modules square, dark or light.
pub struct Code {
    side: usize,
    dark: Vec<bool>,
}

impl fmt::Debug for Code {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Code(hidden)")
    }
}

impl Code {
    /// Encode a payload. `None` when it is too long for a QR code, which a
    /// label, a token and an address never are.
    #[must_use]
    pub fn encode(payload: &Payload<'_>) -> Option<Self> {
        let wire = Wire {
            v: VERSION,
            label: payload.label,
            token: payload.token.expose(),
            address: payload.address,
        };
        // Held as a secret so the text is wiped when this function returns.
        let text = Secret::new(serde_json::to_string(&wire).ok()?);
        let code = QrCode::with_error_correction_level(text.expose(), EcLevel::M).ok()?;
        Some(Self {
            side: code.width(),
            dark: code
                .to_colors()
                .into_iter()
                .map(|module| module == Module::Dark)
                .collect(),
        })
    }

    #[must_use]
    pub const fn side(&self) -> usize {
        self.side
    }

    fn is_dark(&self, column: usize, line: usize) -> bool {
        self.dark
            .get(line * self.side + column)
            .copied()
            .unwrap_or(false)
    }

    /// The code as a drawing `size` points square, in `ink`. Each run of
    /// dark modules on a line is one rectangle.
    #[must_use]
    pub fn shape(&self, size: f32, ink: Color) -> Shape {
        #[allow(clippy::cast_precision_loss)]
        let module = size / (self.side + 2 * QUIET) as f32;
        #[allow(clippy::cast_precision_loss)]
        let at = |index: usize| (index + QUIET) as f32 * module;
        let mut shape = Shape::new();
        for line in 0..self.side {
            let mut column = 0;
            while column < self.side {
                if !self.is_dark(column, line) {
                    column += 1;
                    continue;
                }
                let start = column;
                while column < self.side && self.is_dark(column, line) {
                    column += 1;
                }
                #[allow(clippy::cast_precision_loss)]
                let width = (column - start) as f32 * module;
                shape = shape.rect([at(start), at(line), width, module], ink);
            }
        }
        shape
    }
}

#[cfg(test)]
mod tests {
    use super::{Code, Payload, Secret};

    fn code(token: &str) -> Code {
        let token = Secret::new(token.to_owned());
        let payload = Payload {
            label: "studio",
            token: &token,
            address: "studio.local:7420",
        };
        Code::encode(&payload).expect("a pairing payload fits a QR code")
    }

    #[test]
    fn the_code_changes_with_the_token_and_prints_as_a_placeholder() {
        let first = code("tok-one");
        let second = code("tok-two");
        assert_eq!(first.side(), second.side());
        assert_ne!(first.dark, second.dark, "the token is in the code");
        assert_eq!(format!("{first:?}"), "Code(hidden)");
    }

    #[test]
    fn every_code_starts_with_a_finder_pattern() {
        let code = code("tok-one");
        // The top-left finder: a dark 7x7 ring, a light ring inside it.
        assert!((0..7).all(|column| code.is_dark(column, 0)));
        assert!((1..6).all(|column| !code.is_dark(column, 1)));
        assert!(!code.is_dark(7, 0), "the separator beside it is light");
    }
}
