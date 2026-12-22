//! The colour token type. Screen code never constructs one: it reads tokens
//! from [`super::Theme`]. Only this module tree may spell a colour literal,
//! and `tests/quality/no_raw_literals.rs` enforces that.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A straight-alpha sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    /// Opacity, `0.0..=1.0`.
    pub a: f32,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self::translucent(0, 0, 0, 0.0);

    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    #[must_use]
    pub const fn translucent(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// The same colour at a different opacity.
    #[must_use]
    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// WCAG relative luminance of the colour, ignoring alpha.
    #[must_use]
    pub fn luminance(self) -> f32 {
        fn channel(value: u8) -> f32 {
            let c = f32::from(value) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(self.r) + 0.7152 * channel(self.g) + 0.0722 * channel(self.b)
    }

    /// WCAG contrast ratio between two opaque colours, `1.0..=21.0`.
    #[must_use]
    pub fn contrast(self, other: Self) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// This colour painted over an opaque `backdrop`: what a translucent
    /// token actually looks like on a surface.
    #[must_use]
    pub fn over(self, backdrop: Self) -> Self {
        let alpha = self.a.clamp(0.0, 1.0);
        let blend = |top: u8, bottom: u8| {
            let mixed = f32::from(top) * alpha + f32::from(bottom) * (1.0 - alpha);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let channel = mixed.round().clamp(0.0, 255.0) as u8;
            channel
        };
        Self::rgb(
            blend(self.r, backdrop.r),
            blend(self.g, backdrop.g),
            blend(self.b, backdrop.b),
        )
    }

    /// This colour moved `amount` of the way towards `other`, keeping its
    /// own opacity.
    #[must_use]
    pub const fn mix(self, other: Self, amount: f32) -> Self {
        const fn channel(from: u8, to: u8, amount: f32) -> u8 {
            let mixed = from as f32 + (to as f32 - from as f32) * amount;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let channel = (mixed + 0.5) as u8;
            channel
        }
        Self {
            r: channel(self.r, other.r, amount),
            g: channel(self.g, other.g, amount),
            b: channel(self.b, other.b, amount),
            a: self.a,
        }
    }

    /// Whichever of `first` and `second` reads better on this colour.
    #[must_use]
    pub fn readable(self, first: Self, second: Self) -> Self {
        if self.contrast(first) >= self.contrast(second) {
            first
        } else {
            second
        }
    }

    /// `#rrggbb`, or `#rrggbbaa` when the colour is translucent: the form
    /// [`Self::from_hex`] reads back.
    #[must_use]
    pub fn to_hex(self) -> String {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let alpha = (self.a.clamp(0.0, 1.0) * 255.0).round() as u8;
        if alpha == u8::MAX {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{alpha:02x}", self.r, self.g, self.b)
        }
    }

    /// Parse `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`, the forms the settings
    /// model accepts for a user-chosen colour.
    #[must_use]
    pub fn from_hex(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#')?;
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let nibble = |i: usize| u8::from_str_radix(&digits[i..=i], 16).ok().map(|n| n * 17);
        let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
        let alpha = |value: u8| f32::from(value) / 255.0;
        match digits.len() {
            3 => Some(Self::rgb(nibble(0)?, nibble(1)?, nibble(2)?)),
            4 => Some(Self::translucent(
                nibble(0)?,
                nibble(1)?,
                nibble(2)?,
                alpha(nibble(3)?),
            )),
            6 => Some(Self::rgb(byte(0)?, byte(2)?, byte(4)?)),
            8 => Some(Self::translucent(
                byte(0)?,
                byte(2)?,
                byte(4)?,
                alpha(byte(6)?),
            )),
            _ => None,
        }
    }
}

/// An opaque colour from the red, green and blue bytes of a rendered pixel.
impl From<[u8; 3]> for Rgba {
    fn from([r, g, b]: [u8; 3]) -> Self {
        Self::rgb(r, g, b)
    }
}

/// Saved as the hex text a person would type.
impl Serialize for Rgba {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgba {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_hex(&text)
            .ok_or_else(|| serde::de::Error::custom(format!("{text:?} is not a hex colour")))
    }
}

#[cfg(test)]
mod tests {
    use super::Rgba;

    #[test]
    fn a_translucent_colour_composites_over_its_backdrop() {
        let white = Rgba::rgb(255, 255, 255);
        let black = Rgba::rgb(0, 0, 0);
        assert_eq!(white.with_alpha(0.5).over(black), Rgba::rgb(128, 128, 128));
        assert_eq!(white.over(black), white);
        assert_eq!(white.with_alpha(0.0).over(black), black);
    }

    #[test]
    fn mixing_moves_part_of_the_way() {
        let (black, white) = (Rgba::rgb(0, 0, 0), Rgba::rgb(255, 255, 255));
        assert_eq!(black.mix(white, 0.0), black);
        assert_eq!(black.mix(white, 1.0), white);
        assert_eq!(white.mix(black, 0.25), Rgba::rgb(191, 191, 191));
    }

    #[test]
    fn readable_picks_the_higher_contrast() {
        let (white, ink) = (Rgba::rgb(255, 255, 255), Rgba::rgb(11, 16, 32));
        assert_eq!(Rgba::rgb(30, 30, 60).readable(ink, white), white);
        assert_eq!(Rgba::rgb(230, 220, 190).readable(ink, white), ink);
    }

    #[test]
    fn hex_text_round_trips_with_and_without_alpha() {
        for text in ["#0b1020", "#cdb88f", "#00000080"] {
            let colour = Rgba::from_hex(text).unwrap();
            assert_eq!(colour.to_hex(), text);
            let json = serde_json::to_string(&colour).unwrap();
            assert_eq!(serde_json::from_str::<Rgba>(&json).unwrap(), colour);
        }
        assert!(serde_json::from_str::<Rgba>("\"teal\"").is_err());
    }

    #[test]
    fn hex_forms_parse_and_garbage_does_not() {
        assert_eq!(Rgba::from_hex("#fff"), Some(Rgba::rgb(255, 255, 255)));
        assert_eq!(Rgba::from_hex("#0b1020"), Some(Rgba::rgb(11, 16, 32)));
        assert_eq!(
            Rgba::from_hex("#00000080").map(|c| c.a > 0.5 && c.a < 0.51),
            Some(true)
        );
        assert_eq!(Rgba::from_hex("0b1020"), None);
        assert_eq!(
            Rgba::from_hex("#0b10"),
            Some(Rgba::translucent(0, 187, 17, 0.0))
        );
        assert_eq!(Rgba::from_hex("#zzzzzz"), None);
        assert_eq!(Rgba::from_hex("#12345"), None);
    }

    #[test]
    fn contrast_of_black_on_white_is_twenty_one() {
        let ratio = Rgba::rgb(0, 0, 0).contrast(Rgba::rgb(255, 255, 255));
        assert!((ratio - 21.0).abs() < 0.01, "{ratio}");
    }
}
