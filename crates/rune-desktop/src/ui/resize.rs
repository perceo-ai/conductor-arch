//! Two panes with a handle between them. The handle drags, and with the
//! keyboard: arrow keys move it a little, Shift+arrow further, Home and End
//! to the limits.

use rune::El;
use rune_kit::shell::{SplitAxis, SplitPane};

use super::Ui;
use crate::state::AppState;
use crate::theme::size;

pub struct Split {
    key: String,
    label: String,
    axis: SplitAxis,
    ratio: f32,
    extent: Option<f32>,
    min: (f32, f32),
}

impl Split {
    /// Panes side by side. `ratio` is the first pane's share, 0 to 1;
    /// `label` names the handle for a screen reader ("Resize sidebar").
    #[must_use]
    pub fn columns(key: &str, label: &str, ratio: f32) -> Self {
        Self::new(key, label, SplitAxis::Horizontal, ratio)
    }

    /// Panes stacked.
    #[must_use]
    pub fn rows(key: &str, label: &str, ratio: f32) -> Self {
        Self::new(key, label, SplitAxis::Vertical, ratio)
    }

    fn new(key: &str, label: &str, axis: SplitAxis, ratio: f32) -> Self {
        Self {
            key: key.to_owned(),
            label: label.to_owned(),
            axis,
            ratio,
            extent: None,
            min: (0.0, 0.0),
        }
    }

    /// The split's size along its axis, in points, from last frame's layout
    /// (`cx.layout(key)`). With it, an arrow key moves the handle a fixed
    /// distance whatever the window size.
    #[must_use]
    pub const fn extent(mut self, points: Option<f32>) -> Self {
        self.extent = points;
        self
    }

    /// The smallest each pane may get, in points.
    #[must_use]
    pub const fn min_sizes(mut self, first: f32, second: f32) -> Self {
        self.min = (first, second);
        self
    }

    /// The handle is keyed `<key>-handle`. `on_change` gets the new ratio.
    pub fn build(
        self,
        ui: &Ui,
        first: El,
        second: El,
        on_change: impl Fn(&mut AppState, f32) + 'static,
    ) -> El {
        let split = SplitPane::new(self.axis, self.ratio, first, second)
            .key(&self.key)
            .handle_key(format!("{}-handle", self.key))
            .label(self.label)
            .tab_stop(true)
            .handle_size(size::ICON_BUTTON)
            .min_sizes(self.min.0, self.min.1)
            .on_change(on_change);
        let split = match self.extent {
            Some(extent) if extent > 0.0 => split.step(
                size::RESIZE_STEP / extent,
                size::RESIZE_STEP_COARSE / extent,
            ),
            _ => split,
        };
        split.build(&ui.kit)
    }
}
