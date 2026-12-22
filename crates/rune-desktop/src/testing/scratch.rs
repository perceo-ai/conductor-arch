//! A scratch state directory for tests that touch real files: created
//! empty, removed on drop, and never the person's own.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use archductor_core::paths::AppPaths;

static NEXT: AtomicU32 = AtomicU32::new(0);

pub struct Scratch {
    root: PathBuf,
}

impl Scratch {
    /// A fresh directory. `name` only helps a person find it while a test
    /// is being debugged.
    ///
    /// # Panics
    /// When the directory cannot be created.
    #[must_use]
    pub fn new(name: &str) -> Self {
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "archductor-rune-{}-{unique}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        if let Err(error) = std::fs::create_dir_all(&root) {
            panic!("could not create {}: {error}", root.display());
        }
        Self { root }
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Archductor's directories, all inside the scratch root, laid out as
    /// the CLI would find them with each `XDG_*_HOME` set to [`Self::xdg`].
    #[must_use]
    pub fn paths(&self) -> AppPaths {
        let home = |kind: &str| self.xdg(kind).join("archductor");
        let (state_dir, data_dir) = (home("state"), home("data"));
        AppPaths {
            config_dir: home("config"),
            database_path: data_dir.join("archductor.db"),
            logs_dir: state_dir.join("logs"),
            cache_dir: home("cache"),
            data_dir,
            state_dir,
        }
    }

    /// The base directory of one kind: `config`, `data`, `state`, `cache`.
    #[must_use]
    pub fn xdg(&self, kind: &str) -> PathBuf {
        self.root.join(kind)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
