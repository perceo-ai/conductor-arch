//! Rendering the theme's token sheet to a PNG, with no app around it.

use std::path::PathBuf;

use rune::{AppSpec, Cx, El, Env};

use super::snapshot;
use crate::theme::{self, Mode, Rgba, Theme, sheet, typography};

struct Sheet {
    theme: Theme,
    title: String,
}

fn view(state: &Sheet, _: &mut Cx<Sheet>) -> El {
    typography::activate(state.theme.type_scale);
    sheet::view(&state.theme, &state.title)
}

/// What a rendered sheet looked like.
pub struct RenderedSheet {
    pub path: PathBuf,
    /// Every element key on the sheet.
    pub keys: Vec<String>,
    /// The colour of the sheet's top-left pixel: its background.
    pub ground: Rgba,
}

/// Draw the token sheet for `theme` to `target/rune-snapshots/<name>.png`.
#[must_use]
pub fn render_token_sheet(name: &str, title: &str, theme: &Theme) -> RenderedSheet {
    let spec = AppSpec {
        fonts: theme::FONTS,
        families: theme::FAMILIES,
        ..AppSpec::without_init("Token sheet", sheet::SIZE, view)
    };
    let state = Sheet {
        theme: *theme,
        title: title.to_owned(),
    };
    let env = Env::new(matches!(theme.mode, Mode::Dark), 1.0);
    let mut runtime = spec.with_state(state).headless_runtime(sheet::SIZE, env);
    snapshot::prepare(&mut runtime);
    runtime.frame(0.0);
    runtime.settle_all();
    runtime.frame(1.0 / 60.0);
    let keys = runtime
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .collect();
    let (pixels, size) = snapshot::paint(&mut runtime);
    let ground = match pixels.first_chunk::<3>() {
        Some(&pixel) => Rgba::from(pixel),
        None => panic!("the token sheet {name:?} drew no pixels"),
    };
    RenderedSheet {
        path: snapshot::write(name, &pixels, size),
        keys,
        ground,
    }
}
