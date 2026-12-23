//! Every app icon, and a sample of the file icons.

use rune::{El, Icon, col, icon, row};

use super::view::section;
use crate::strings::gallery as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Ui, icons, label};

/// File and folder names that show the range of the file icon set. These
/// are data (names on disk), not copy.
const FILES: [&str; 30] = [
    "main.rs", "Cargo.toml", "Cargo.lock", "index.ts", "index.d.ts", "App.tsx", "app.js",
    "package.json", "tsconfig.json", "vite.config.ts", "styles.css", "index.html", "README.md",
    "CLAUDE.md", "LICENSE", "Makefile", "Dockerfile", ".gitignore", ".env", "schema.sql",
    "main.py", "main.go", "Main.java", "main.swift", "build.gradle", "logo.svg", "photo.png",
    "notes.txt", "archive.zip", "unknown.zzz",
];
const FOLDERS: [&str; 10] = [
    "src", "tests", "docs", "scripts", "assets", "components", "node_modules", ".github",
    "target", "my-folder",
];

fn swatch(ui: &Ui, glyph: &'static Icon, name: &str, tinted: bool) -> El {
    let drawn = icon(glyph, size::ICON + size::ICON_SM / 2.0);
    let drawn = if tinted {
        drawn.color(ui.theme.text.body.into())
    } else {
        drawn
    };
    row()
        .w(size::SWATCH)
        .items_center()
        .gap(space::MD)
        .child(drawn)
        .child(label(name, typography::CAPTION, ui.theme.text.label).truncate())
}

fn grid(children: Vec<El>) -> El {
    row().w_full().gap(space::MD).flex_wrap().children(children)
}

pub fn icons(ui: &Ui) -> El {
    let all = icons::ALL
        .iter()
        .map(|glyph| swatch(ui, glyph, glyph.name.trim_start_matches("archductor-"), true))
        .collect();
    col().w_full().child(section(ui, copy::ICONS, grid(all)))
}

pub fn file_icons(ui: &Ui) -> El {
    let files = FILES
        .iter()
        .map(|name| swatch(ui, ui::file_icon(name), name, false));
    let folders = FOLDERS.iter().flat_map(|name| {
        [
            swatch(ui, ui::folder_icon(name, false), name, false),
            swatch(ui, ui::folder_icon(name, true), name, false),
        ]
    });
    col()
        .w_full()
        .gap(space::XL)
        .child(section(ui, copy::FILE_ICONS, grid(files.collect())))
        .child(section(ui, copy::FOLDER_ICONS, grid(folders.collect())))
}
