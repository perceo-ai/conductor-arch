//! What kind of file a path names.
//!
//! Electron kept three hand-written tables for this: one for syntax colours,
//! one for which files have a preview, and one for the footer's language
//! name (which was the highlighter's id, so TOML read "ini"). Here the path
//! is looked up once: the syntax grammar is the kit's own table, and the
//! name and the preview hang off that grammar.
//!
//! File icons are not here on purpose. They follow the Material icon
//! theme's rules (`ui::file_icon`), which key on whole file names and are
//! data shipped with the icons.

use rune_kit::syntax;

/// A rendered view a file can have besides its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preview {
    Markdown,
}

/// What is known about a file from its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Language {
    /// The grammar that colours it; `None` for plain text.
    pub grammar: Option<&'static str>,
    /// What people call the language, when it has a name worth showing.
    pub name: Option<&'static str>,
    pub preview: Option<Preview>,
}

/// One row per grammar that has a name people use. A grammar missing here
/// still colours its files; the footer just says nothing more specific.
const NAMED: &[(&str, &str, Option<Preview>)] = &[
    ("bash", "Shell", None),
    ("c", "C", None),
    ("cpp", "C++", None),
    ("csharp", "C#", None),
    ("css", "CSS", None),
    ("diff", "Diff", None),
    ("dockerfile", "Dockerfile", None),
    ("go", "Go", None),
    ("graphql", "GraphQL", None),
    ("html", "HTML", None),
    ("ini", "INI", None),
    ("java", "Java", None),
    ("javascript", "JavaScript", None),
    ("json", "JSON", None),
    ("jsonc", "JSON", None),
    ("jsx", "JavaScript", None),
    ("kotlin", "Kotlin", None),
    ("less", "Less", None),
    ("lua", "Lua", None),
    ("makefile", "Makefile", None),
    ("markdown", "Markdown", Some(Preview::Markdown)),
    ("mdx", "MDX", Some(Preview::Markdown)),
    ("php", "PHP", None),
    ("python", "Python", None),
    ("ruby", "Ruby", None),
    ("rust", "Rust", None),
    ("scss", "SCSS", None),
    ("shellscript", "Shell", None),
    ("sql", "SQL", None),
    ("svelte", "Svelte", None),
    ("swift", "Swift", None),
    ("toml", "TOML", None),
    ("tsx", "TypeScript", None),
    ("typescript", "TypeScript", None),
    ("vue", "Vue", None),
    ("xml", "XML", None),
    ("yaml", "YAML", None),
    ("zig", "Zig", None),
];

impl Language {
    const PLAIN: Self = Self {
        grammar: None,
        name: None,
        preview: None,
    };

    /// Look a file up by its path or name.
    #[must_use]
    pub fn of(path: &str) -> Self {
        let Some(grammar) = syntax::lang_for_path(path) else {
            return Self::PLAIN;
        };
        let named = NAMED.iter().find(|(id, _, _)| *id == grammar);
        Self {
            grammar: Some(grammar),
            name: named.map(|(_, name, _)| *name),
            preview: named.and_then(|(_, _, preview)| *preview),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Language, NAMED, Preview};

    #[test]
    fn a_path_gives_its_grammar_name_and_preview() {
        let rust = Language::of("crates/core/src/lib.rs");
        assert_eq!(rust.grammar, Some("rust"));
        assert_eq!(rust.name, Some("Rust"));
        assert_eq!(rust.preview, None);

        let readme = Language::of("docs/README.md");
        assert_eq!(readme.name, Some("Markdown"));
        assert_eq!(readme.preview, Some(Preview::Markdown));
        assert_eq!(Language::of("page.mdx").preview, Some(Preview::Markdown));
    }

    #[test]
    fn toml_is_toml_and_not_an_approximation() {
        assert_eq!(Language::of("Cargo.toml").name, Some("TOML"));
        assert_eq!(Language::of("App.vue").name, Some("Vue"));
        assert_eq!(Language::of("src/App.tsx").name, Some("TypeScript"));
        assert_eq!(Language::of("Dockerfile").name, Some("Dockerfile"));
        assert_eq!(Language::of("Makefile").name, Some("Makefile"));
    }

    #[test]
    fn a_file_with_no_grammar_is_plain_text() {
        for path in ["LICENSE", "notes.txt", ".gitignore", ""] {
            assert_eq!(Language::of(path), Language::PLAIN, "{path}");
        }
    }

    #[test]
    fn every_named_grammar_is_one_the_highlighter_has() {
        let unknown: Vec<_> = NAMED
            .iter()
            .map(|(id, _, _)| *id)
            .filter(|id| !rune_kit::syntax::known(id))
            .collect();
        assert!(unknown.is_empty(), "not grammars: {unknown:?}");
    }

    #[test]
    fn each_grammar_is_listed_once() {
        let mut ids: Vec<_> = NAMED.iter().map(|(id, _, _)| *id).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before);
    }
}
