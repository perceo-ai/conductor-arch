//! Which operating system this build runs on, decided when it is compiled.
//!
//! Electron asked `navigator.userAgent` at run time, in several places. Here
//! the target is known to the compiler, and everything that differs by
//! platform hangs off this one enum, so a test can draw another platform's
//! window frame by passing its variant.

/// The operating systems the desktop app ships for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    MacOs,
    Windows,
    Linux,
}

/// Who draws the window's minimize, maximize and close controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowControls {
    /// The operating system: the macOS traffic lights, inset into our frame.
    Native,
    /// The app: three caption buttons at the end of the toolbar.
    Drawn,
}

impl Platform {
    /// The platform this binary was built for.
    pub const CURRENT: Self = if cfg!(target_os = "macos") {
        Self::MacOs
    } else if cfg!(target_os = "windows") {
        Self::Windows
    } else {
        Self::Linux
    };

    #[must_use]
    pub const fn window_controls(self) -> WindowControls {
        match self {
            Self::MacOs => WindowControls::Native,
            Self::Windows | Self::Linux => WindowControls::Drawn,
        }
    }

    /// The separator between entries of the `PATH` variable.
    #[must_use]
    pub const fn path_separator(self) -> char {
        match self {
            Self::Windows => ';',
            Self::MacOs | Self::Linux => ':',
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Platform, WindowControls};

    #[test]
    fn only_macos_keeps_the_native_window_buttons() {
        assert_eq!(Platform::MacOs.window_controls(), WindowControls::Native);
        assert_eq!(Platform::Windows.window_controls(), WindowControls::Drawn);
        assert_eq!(Platform::Linux.window_controls(), WindowControls::Drawn);
    }
}
