//! The one place theme tokens turn into Rune and rune-kit types.

use rune::{Anim, Color, Curve, Spring};
use rune_kit::Kit;

use super::motion::{Easing, Motion};
use super::typography::{self, DEFAULT_MONO, DEFAULT_SANS, Family, TextStyle};
use super::{Rgba, Shadow, Theme, radius};

impl From<Rgba> for Color {
    fn from(color: Rgba) -> Self {
        Self::srgb_u8(color.r, color.g, color.b).alpha(color.a)
    }
}

/// A named style becomes a Rune style at the font sizes in force (see
/// [`typography::activate`]), so no caller can draw text that ignores them.
impl From<TextStyle> for rune::TextStyle {
    fn from(style: TextStyle) -> Self {
        let scale = typography::active();
        let style = style.scaled(scale);
        let base = Self::new(style.size, f32::from(style.weight.value()))
            .lh(style.size * style.line_height)
            .tracking(style.tracking);
        match (style.family, scale.terminal_family) {
            (Family::Sans, _) => base,
            (Family::Mono, _) | (Family::Terminal, None) => base.mono(),
            (Family::Terminal, Some(list)) => Self {
                family: rune::Family::Named(list),
                ..base
            },
        }
    }
}

/// Keep a family list a person typed for as long as the app runs, so a
/// text style can name it. Rune's pool is bounded: `None` means it is full,
/// and the caller falls back to the code font.
#[must_use]
pub fn intern_family(list: &str) -> Option<&'static str> {
    match rune::Family::try_intern(list)? {
        rune::Family::Named(interned) => Some(interned),
        _ => None,
    }
}

/// The font files the app ships. Passed to `AppSpec` so the window and
/// headless renders have the same faces to fall back on.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../../../../packaging/assets/fonts/MonaSansVF.ttf"),
    include_bytes!("../../../../packaging/assets/fonts/CommitMono-400-Regular.otf"),
    include_bytes!("../../../../packaging/assets/fonts/CommitMono-700-Regular.otf"),
];
/// The families the app starts in, before any setting has been read.
pub const FAMILIES: (&str, &str) = (DEFAULT_SANS, DEFAULT_MONO);

impl From<Easing> for rune::Easing {
    fn from(easing: Easing) -> Self {
        let (x1, y1, x2, y2) = easing.control_points();
        Self::cubic(x1, y1, x2, y2)
    }
}

impl Motion {
    /// A timed change: `theme.motion.tween(theme.motion.fast, Easing::Enter)`.
    #[must_use]
    pub fn tween(self, seconds: f32, easing: Easing) -> Anim {
        Anim::new(Curve::tween(seconds, easing.into()))
    }

    /// The one motion of everything that opens over the page, and of a
    /// control changing state: quick, and no overshoot.
    #[must_use]
    pub fn quick(self) -> Spring {
        settle(self.fast)
    }

    /// The same for a side panel or a folded group.
    #[must_use]
    pub fn panel(self) -> Spring {
        settle(self.base)
    }
}

fn settle(seconds: f32) -> Spring {
    if seconds > 0.0 {
        Spring::new(seconds, 0.0)
    } else {
        Spring::NONE
    }
}

impl Shadow {
    /// Paint this shadow under an element.
    #[must_use]
    pub fn apply(self, element: rune::El) -> rune::El {
        let contact = self.contact;
        let element = element.shadow(contact.offset_y, contact.blur, contact.color.into());
        match self.ambient {
            Some(ambient) => element.shadow(ambient.offset_y, ambient.blur, ambient.color.into()),
            None => element,
        }
    }
}

impl Theme {
    /// A rune-kit `Kit` that draws its components in this theme, so kit
    /// buttons, inputs and menus match hand-built elements.
    #[must_use]
    pub fn kit(&self) -> Kit {
        // Scale first: it resizes the controls that hold a line of text.
        // The styles themselves are set from ours below, already scaled.
        let mut kit = Kit::neutral(matches!(self.mode, super::Mode::Dark))
            .with_text_scale(self.type_scale.factor(Family::Sans));
        let palette = &mut kit.c;
        palette.page = self.surface.window.into();
        palette.bg_base = self.surface.panel.into();
        palette.bg_deep = self.surface.window.into();
        palette.layer_01 = self.surface.content.into();
        palette.layer_02 = self.surface.raised.into();
        palette.layer_03 = self.surface.overlay.into();
        palette.layer_04 = self.surface.overlay.into();
        palette.surface_base = self.surface.content.into();
        palette.surface_weak = self.surface.panel.into();
        palette.surface_raised = self.surface.raised.into();
        palette.surface_raised_base = self.surface.raised.into();
        palette.surface_float = self.surface.overlay.into();
        palette.bg_button_neutral = self.surface.raised.into();
        palette.bg_accent = self.accent.fill.into();
        palette.text_base = self.text.body.into();
        palette.text_strong = self.text.heading.into();
        palette.text_muted = self.text.label.into();
        palette.text_weak = self.text.label.into();
        palette.text_faint = self.text.faint.into();
        palette.text_accent = self.accent.fill.into();
        palette.icon_base = self.text.body.into();
        palette.icon_muted = self.text.label.into();
        palette.icon_faint = self.text.faint.into();
        palette.icon_accent = self.accent.fill.into();
        palette.border_muted = self.border.hairline.into();
        palette.border_weak = self.border.hairline.into();
        palette.border_base = self.border.hairline.into();
        palette.border_strong = self.border.strong.into();
        palette.border_hover = self.border.strong.into();
        palette.border_focus = self.accent.fill.into();
        palette.border_active = self.accent.fill.into();
        palette.hover = self.overlay.hover.into();
        palette.surface_hover = self.overlay.hover.into();
        palette.pressed = self.overlay.selected.into();
        palette.scrim = self.overlay.scrim.into();
        palette.success.fg = self.status.success.into();
        palette.success.bg = self.tint.positive.background.into();
        palette.warning.fg = self.status.warning.into();
        palette.warning.bg = self.tint.warning.background.into();
        palette.danger.fg = self.status.error.into();
        palette.danger.bg = self.tint.negative.background.into();
        palette.info.fg = self.accent.fill.into();
        palette.info.bg = self.accent.wash.into();
        kit.motion.control = self.motion.quick();
        kit.motion.overlay = self.motion.quick();
        kit.motion.disclosure = self.motion.panel();
        kit.radius.xs = radius::XS;
        kit.radius.sm = radius::SM;
        kit.radius.md = radius::MD;
        kit.radius.lg = radius::LG;
        kit.ty.ui = super::typography::BODY.into();
        kit.ty.ui_medium = super::typography::BODY_STRONG.into();
        kit.ty.ui_compact = super::typography::SMALL.into();
        kit.ty.small = super::typography::SMALL.into();
        kit.ty.small_medium = super::typography::SMALL_STRONG.into();
        kit.ty.body = super::typography::BODY.into();
        kit.ty.body_medium = super::typography::BODY_STRONG.into();
        kit.ty.mono = super::typography::CODE.into();
        kit
    }
}
