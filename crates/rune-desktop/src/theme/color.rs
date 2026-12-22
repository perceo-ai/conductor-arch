//! The colour token type. Screen code never constructs one: it reads tokens
//! from [`super::Theme`]. Only this module tree may spell a colour literal,
//! and `tests/quality/no_raw_literals.rs` enforces that.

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

#[cfg(test)]
mod tests {
    use super::Rgba;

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
