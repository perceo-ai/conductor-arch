//! Motion tokens. Reduced motion is a property of the tokens, not a rule
//! applied afterwards: a view reads `theme.motion` and gets durations that
//! are already right for the person in front of it.
//!
//! Electron had two reduced-motion overrides with different values, and
//! durations written as literals that only a `*` selector could catch.

/// Durations in seconds, and whether indicators may loop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    /// A press or toggle acknowledging itself.
    pub instant: f32,
    /// Menus, dialogs and cards opening and closing, and a control changing
    /// state. Short enough that the next key or click never waits for it.
    pub fast: f32,
    /// Side panels and folded groups, which travel further.
    pub base: f32,
    /// The longest change there is.
    pub slow: f32,
    /// The delay between staggered list items.
    pub stagger: f32,
    /// One cycle of a looping indicator.
    pub cycle: f32,
    pub cycle_fast: f32,
    pub cycle_slow: f32,
    /// Whether indicators animate at all. When `false`, draw them still:
    /// "working" is then said by presence and a label, not by movement.
    pub loops: bool,
}

impl Motion {
    pub const STANDARD: Self = Self {
        instant: 0.08,
        fast: 0.14,
        base: 0.22,
        slow: 0.38,
        stagger: 0.018,
        cycle: 1.8,
        cycle_fast: 1.2,
        cycle_slow: 2.6,
        loops: true,
    };

    /// What a person who asked their system to reduce motion gets: every
    /// change lands at once, nothing staggers or loops. Cycle
    /// lengths are kept so code that divides by one stays finite.
    pub const REDUCED: Self = Self {
        instant: 0.0,
        fast: 0.0,
        base: 0.0,
        slow: 0.0,
        stagger: 0.0,
        loops: false,
        ..Self::STANDARD
    };

    #[must_use]
    pub const fn resolve(reduced: bool) -> Self {
        if reduced {
            Self::REDUCED
        } else {
            Self::STANDARD
        }
    }

    /// The opacity a looping indicator holds when it may not loop.
    pub const STILL_OPACITY: f32 = 0.55;
    /// The opacity of a control that keeps out of the way inside a row or a
    /// tab: shown at this once the pointer or the keyboard reaches its row.
    pub const QUIET_OPACITY: f32 = 0.55;
    /// The opacity of a message the agent has not read yet: plainly less
    /// than the others, and still easy to read.
    pub const UNREAD_OPACITY: f32 = 0.7;
}

/// The chat's generation loader: a wave crossing a grid of dots.
pub mod loader {
    /// One dot's loop: `(fraction of the loop, opacity)`. One crest per
    /// loop, with a long quiet tail so the crest reads as moving.
    pub const WAVE: &[(f32, f32)] = &[(0.0, 0.22), (0.18, 1.0), (0.5, 0.22), (1.0, 0.22)];
    /// How much of one loop is spread across the grid. At `1.0` the first
    /// and last dots are in phase and the wave disappears.
    pub const SPREAD: f32 = 0.62;
    /// Row-to-row phase offset, as a share of the column step. `0.0` gives
    /// vertical bars marching sideways; more tilts the crest.
    pub const SKEW: f32 = 0.55;
}

/// The three curves. Each has one job; do not pick by feel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Easing {
    /// Something arriving: fast start, long settle.
    Enter,
    /// Something moving between two places it can rest.
    Move,
    /// A confirmation: overshoots once. Not for layout.
    Confirm,
}

impl Easing {
    /// The cubic-bezier control points, `(x1, y1, x2, y2)`.
    #[must_use]
    pub const fn control_points(self) -> (f32, f32, f32, f32) {
        match self {
            Self::Enter => (0.22, 1.0, 0.36, 1.0),
            Self::Move => (0.4, 0.0, 0.2, 1.0),
            Self::Confirm => (0.34, 1.56, 0.64, 1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Motion;

    #[test]
    fn reduced_motion_has_no_duration_and_no_loops() {
        let motion = Motion::resolve(true);
        for duration in [
            motion.instant,
            motion.fast,
            motion.base,
            motion.slow,
            motion.stagger,
        ] {
            assert!(duration.abs() < f32::EPSILON);
        }
        assert!(!motion.loops);
        assert!(motion.cycle > 0.0, "a cycle length stays divisible");
        assert_eq!(Motion::resolve(false), Motion::STANDARD);
    }

    #[test]
    fn durations_are_ordered() {
        let motion = Motion::STANDARD;
        assert!(motion.instant < motion.fast);
        assert!(motion.fast < motion.base);
        assert!(motion.base < motion.slow);
        assert!(motion.cycle_fast < motion.cycle);
        assert!(motion.cycle < motion.cycle_slow);
    }
}
