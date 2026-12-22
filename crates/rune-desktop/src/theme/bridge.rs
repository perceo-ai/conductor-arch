//! The one place theme tokens turn into Rune and rune-kit types.

use rune::Color;
use rune_kit::Kit;

use super::typography::{Family, MONO_FAMILY, SANS_FAMILY, TextStyle};
use super::{Rgba, Shadow, Theme, radius};

impl From<Rgba> for Color {
    fn from(color: Rgba) -> Self {
        Self::srgb_u8(color.r, color.g, color.b).alpha(color.a)
    }
}

impl From<TextStyle> for rune::TextStyle {
    fn from(style: TextStyle) -> Self {
        let base = Self::new(style.size, f32::from(style.weight.value()))
            .lh(style.size * style.line_height)
            .tracking(style.tracking);
        match style.family {
            Family::Sans => base,
            Family::Mono => base.mono(),
        }
    }
}

/// The font files the app ships, and the families they register as. Passed
/// to `AppSpec` so the window and headless renders use the same faces.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../../../../packaging/assets/fonts/MonaSansVF.ttf"),
    include_bytes!("../../../../packaging/assets/fonts/CommitMono-400-Regular.otf"),
    include_bytes!("../../../../packaging/assets/fonts/CommitMono-700-Regular.otf"),
];
pub const FAMILIES: (&str, &str) = (SANS_FAMILY, MONO_FAMILY);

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
        let mut kit = Kit::neutral(matches!(self.mode, super::Mode::Dark));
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
