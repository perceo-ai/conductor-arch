//! The icon set: Lucide outlines on a 24-point grid, drawn in the current
//! text colour. One `static` per glyph; add new ones here, never inline SVG in
//! a screen.

use rune::Icon;

/// A stroked 24-point outline icon.
macro_rules! outline {
    ($(#[$meta:meta])* $name:ident, $id:literal, $body:literal) => {
        $(#[$meta])*
        pub static $name: Icon = Icon {
            name: concat!("archductor-", $id),
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}

outline!(
    ALERT,
    "alert",
    r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#
);
outline!(
    ALERT_CIRCLE,
    "alert-circle",
    r#"<circle cx="12" cy="12" r="10"/><path d="M12 8v4"/><path d="M12 16h.01"/>"#
);
outline!(
    ARROW_LEFT,
    "arrow-left",
    r#"<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>"#
);
outline!(
    ARROW_RIGHT,
    "arrow-right",
    r#"<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>"#
);
outline!(
    ARROW_UP,
    "arrow-up",
    r#"<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>"#
);
outline!(
    ARROW_UP_CIRCLE,
    "arrow-up-circle",
    r#"<circle cx="12" cy="12" r="10"/><path d="m16 12-4-4-4 4"/><path d="M12 16V8"/>"#
);
outline!(
    ARROW_DOWN_CIRCLE,
    "arrow-down-circle",
    r#"<circle cx="12" cy="12" r="10"/><path d="M12 8v8"/><path d="m8 12 4 4 4-4"/>"#
);
outline!(
    /// "Nothing here yet": lighter than any solid ring, so an untouched
    /// workspace recedes in a long list.
    CIRCLE_DASHED, "circle-dashed", r#"<path d="M10.1 2.182a10 10 0 0 1 3.8 0"/><path d="M13.9 21.818a10 10 0 0 1-3.8 0"/><path d="M17.609 3.721a10 10 0 0 1 2.69 2.7"/><path d="M2.182 13.9a10 10 0 0 1 0-3.8"/><path d="M20.279 17.609a10 10 0 0 1-2.7 2.69"/><path d="M21.818 10.1a10 10 0 0 1 0 3.8"/><path d="M3.721 6.391a10 10 0 0 1 2.7-2.69"/><path d="M6.391 20.279a10 10 0 0 1-2.69-2.7"/>"#);
outline!(
    CIRCLE_DOT,
    "circle-dot",
    r#"<circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="1"/>"#
);
outline!(
    CIRCLE_SLASH,
    "circle-slash",
    r#"<circle cx="12" cy="12" r="10"/><path d="m9 15 6-6"/>"#
);
outline!(
    CIRCLE_X,
    "circle-x",
    r#"<circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/>"#
);
outline!(
    CIRCLE_CHECK,
    "circle-check",
    r#"<circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/>"#
);
outline!(
    EYE,
    "eye",
    r#"<path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"/><circle cx="12" cy="12" r="3"/>"#
);
outline!(
    GIT_BRANCH,
    "git-branch",
    r#"<path d="M15 6a9 9 0 0 0-9 9V3"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/>"#
);
outline!(
    GIT_MERGE,
    "git-merge",
    r#"<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M6 21V9a9 9 0 0 0 9 9"/>"#
);
outline!(
    GIT_PULL_REQUEST,
    "git-pull-request",
    r#"<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M13 6h3a2 2 0 0 1 2 2v7"/><path d="M6 9v12"/>"#
);
outline!(
    HISTORY,
    "history",
    r#"<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/>"#
);
outline!(
    LAYOUT_DASHBOARD,
    "layout-dashboard",
    r#"<rect width="7" height="9" x="3" y="3" rx="1"/><rect width="7" height="5" x="14" y="3" rx="1"/><rect width="7" height="9" x="14" y="12" rx="1"/><rect width="7" height="5" x="3" y="16" rx="1"/>"#
);
outline!(
    /// A broken ring: the gap is what makes "in progress" legible.
    LOADER_CIRCLE, "loader-circle", r#"<path d="M21 12a9 9 0 1 1-6.219-8.56"/>"#);
outline!(
    /// Two stacked windows: "restore" on a maximized window.
    RESTORE, "restore", r#"<rect width="14" height="14" x="3" y="7" rx="2"/><path d="M7 7V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-2"/>"#);
outline!(MINUS, "minus", r#"<path d="M5 12h14"/>"#);
outline!(PLUS, "plus", r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#);
outline!(
    RADAR,
    "radar",
    r#"<path d="M19.07 4.93A10 10 0 0 0 6.99 3.34"/><path d="M4 6h.01"/><path d="M2.29 9.62A10 10 0 1 0 21.31 8.35"/><path d="M16.24 7.76A6 6 0 1 0 8.23 16.67"/><path d="M12 18h.01"/><path d="M17.99 11.66A6 6 0 0 1 15.77 16.67"/><circle cx="12" cy="12" r="2"/><path d="m13.41 10.59 5.66-5.66"/>"#
);
outline!(
    SEARCH,
    "search",
    r#"<path d="m21 21-4.34-4.34"/><circle cx="11" cy="11" r="8"/>"#
);
outline!(
    SETTINGS,
    "settings",
    r#"<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"/><circle cx="12" cy="12" r="3"/>"#
);
outline!(
    SQUARE,
    "square",
    r#"<rect width="18" height="18" x="3" y="3" rx="2"/>"#
);
outline!(
    TROPHY,
    "trophy",
    r#"<path d="M6 9H4.5a2.5 2.5 0 0 1 0-5H6"/><path d="M18 9h1.5a2.5 2.5 0 0 0 0-5H18"/><path d="M4 22h16"/><path d="M10 14.66V17c0 .55-.47.98-.97 1.21C7.85 18.75 7 20.24 7 22"/><path d="M14 14.66V17c0 .55.47.98.97 1.21C16.15 18.75 17 20.24 17 22"/><path d="M18 2H6v7a6 6 0 0 0 12 0z"/>"#
);
outline!(X, "x", r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#);
outline!(
    COPY,
    "copy",
    r#"<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>"#
);
outline!(
    FILE,
    "file",
    r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/>"#
);
outline!(
    GIT_COMMIT,
    "git-commit",
    r#"<circle cx="12" cy="12" r="3"/><line x1="3" x2="9" y1="12" y2="12"/><line x1="15" x2="21" y1="12" y2="12"/>"#
);
outline!(
    GIT_COMPARE,
    "git-compare",
    r#"<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M13 6h3a2 2 0 0 1 2 2v7"/><path d="M11 18H8a2 2 0 0 1-2-2V9"/>"#
);
outline!(
    BOLT,
    "bolt",
    r#"<path d="M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z"/>"#
);
outline!(CHEVRON_DOWN, "chevron-down", r#"<path d="m6 9 6 6 6-6"/>"#);
outline!(CHEVRON_UP, "chevron-up", r#"<path d="m18 15-6-6-6 6"/>"#);
outline!(
    PLAY,
    "play",
    r#"<path d="M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"/>"#
);
outline!(
    TERMINAL,
    "terminal",
    r#"<path d="M12 19h8"/><path d="m4 17 6-6-6-6"/>"#
);
