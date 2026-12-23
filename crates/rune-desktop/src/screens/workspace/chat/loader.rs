//! The generation loader: a grid of dots with a wave passing through it,
//! and a word saying what the agent is doing.

use rune::{Cycle, El, col, el, row};

use crate::strings::chat as copy;
use crate::domain::chat::Generation;
use crate::theme::motion::loader as wave;
use crate::theme::{Motion, Theme, radius, size, space, typography};
use crate::ui;

/// The loader for `state`, or `None` when the agent is idle.
#[must_use]
pub fn view(theme: &Theme, state: Generation, slow: bool) -> Option<El> {
    let caption = copy::generation(state, slow)?;
    Some(
        row()
            .key("chat-loader")
            .items_center()
            .gap(space::MD)
            .pt(space::XL)
            .role("status")
            .label(caption)
            .child(grid(theme))
            .child(ui::label(caption, typography::SMALL, theme.text.label).a11y_hidden()),
    )
}

/// The dots. Each runs the same wave, later the further right and down it
/// sits, so a slanted crest crosses the grid. With motion reduced the dots
/// hold still and the caption alone says what is happening.
fn grid(theme: &Theme) -> El {
    let (rows, columns) = size::LOADER_GRID;
    let inset = (size::LOADER_CELL - size::LOADER_DOT) / 2.0;
    let mut grid = col().a11y_hidden();
    for line in 0..rows {
        let mut dots = row();
        for column in 0..columns {
            let dot = el()
                .w(size::LOADER_DOT)
                .h(size::LOADER_DOT)
                .radius(radius::PILL)
                .fill(theme.accent.fill.into());
            let dot = if theme.motion.loops {
                dot.cycle(Cycle {
                    period: theme.motion.cycle,
                    phase: phase(line, column, columns) * theme.motion.cycle,
                    stops: wave::WAVE,
                    still: Motion::STILL_OPACITY,
                    fps: Cycle::DISPLAY_RATE,
                })
            } else {
                dot.opacity(Motion::STILL_OPACITY)
            };
            dots = dots.child(el().padding(inset).child(dot));
        }
        grid = grid.child(dots);
    }
    grid
}

/// Where in the loop a dot starts, as a share of one loop (so under `1.0`
/// across the grid). Negative so the
/// crest travels left to right.
fn phase(line: usize, column: usize, columns: usize) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let (line, column, columns) = (line as f32, column as f32, columns.max(1) as f32);
    let step = wave::SPREAD / columns;
    -(column + line * wave::SKEW) * step
}

#[cfg(test)]
mod tests {
    use super::phase;
    use crate::theme::size;

    #[test]
    fn the_wave_never_wraps_into_phase_with_itself() {
        let (rows, columns) = size::LOADER_GRID;
        let first = phase(0, 0, columns);
        let last = phase(rows - 1, columns - 1, columns);
        assert!(first > last, "later dots lag");
        assert!(
            (first - last) < 1.0,
            "the grid spans less than one loop, so the crest reads as moving"
        );
    }
}
