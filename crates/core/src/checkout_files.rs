//! Opening one file of a workspace without leaving the workspace.
//!
//! A repository can hold symbolic links, and an agent can make them, so a path
//! that looks like it is inside a checkout may lead to any file of the
//! person's. A link that stays inside is followed. One that leads outside is
//! refused, in both directions: reading and writing.
//!
//! The check and the use are tied together. [`resolve`] works out where a path
//! really ends, and [`Resolved::read`] and [`Resolved::write`] walk to that
//! place following no link at all. If a link was put in the way in between, the
//! walk stops at it.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};

/// Files over this are not opened as text.
const MAX_BYTES: u64 = 2 * 1024 * 1024;

// The desktop app tells refusals apart by how they start, in
// `rune-desktop/src/domain/workspace_file.rs`: "path escapes workspace" is
// outside, and "not a file" is gone, which lets a save put the file back. A
// link to nothing must therefore never say "not a file".

/// Where a path of a workspace really ends.
#[derive(Debug)]
pub(crate) struct Resolved {
    /// The workspace, with no links in it.
    root: PathBuf,
    /// The file inside `root`, with no links in it when it was resolved.
    inside: PathBuf,
    /// The path as it was asked for, for messages.
    asked: String,
}

/// Follow the links in `relative` and refuse a path that ends outside `root`.
pub(crate) fn resolve(root: &Path, relative: &str) -> Result<Resolved> {
    let path = Path::new(relative);
    if path.is_absolute() {
        bail!("path must be workspace-relative: {relative}");
    }
    let mut parts = path.components().peekable();
    if parts.peek().is_none() || !parts.all(|part| matches!(part, Component::Normal(_))) {
        bail!("path escapes workspace: {relative}");
    }
    let root = root
        .canonicalize()
        .with_context(|| format!("canonicalize workspace root {}", root.display()))?;
    let full = root.join(path);
    let real = match full.canonicalize() {
        Ok(real) => real,
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            return Err(err).with_context(|| format!("open {relative}"));
        }
        // A link to nothing. Writing through it would create a file wherever it
        // points, so it is not treated as a new file.
        Err(_) if fs::symlink_metadata(&full).is_ok() => {
            bail!("{relative} is a link to a file that does not exist");
        }
        // A new file: its folder has to exist and be inside.
        Err(_) => {
            let (Some(folder), Some(name)) = (full.parent(), full.file_name()) else {
                bail!("path escapes workspace: {relative}");
            };
            folder
                .canonicalize()
                .with_context(|| format!("no folder for {relative}"))?
                .join(name)
        }
    };
    let Ok(inside) = real.strip_prefix(&root) else {
        bail!("path escapes workspace: {relative} is a link to a file outside it");
    };
    Ok(Resolved {
        inside: inside.to_path_buf(),
        root,
        asked: relative.to_owned(),
    })
}

impl Resolved {
    /// The file as text. Refuses anything that is not a regular file, is too
    /// large, or is not UTF-8.
    pub(crate) fn read(&self) -> Result<String> {
        let asked = &self.asked;
        let file = self.open(false).map_err(|err| {
            let missing = err
                .downcast_ref::<std::io::Error>()
                .is_some_and(|err| err.kind() == std::io::ErrorKind::NotFound);
            if missing {
                anyhow!("not a file: {asked}")
            } else {
                err
            }
        })?;
        let size = self.regular_size(&file)?;
        if size > MAX_BYTES {
            bail!("file too large to edit ({size} bytes)");
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES)
            .read_to_end(&mut bytes)
            .with_context(|| format!("read {asked}"))?;
        if bytes.contains(&0) {
            bail!("binary file cannot be edited: {asked}");
        }
        String::from_utf8(bytes).map_err(|_| anyhow!("file is not valid UTF-8: {asked}"))
    }

    /// Replace the file's content, creating it if it is new.
    pub(crate) fn write(&self, content: &str) -> Result<()> {
        let mut file = self.open(true)?;
        // Emptied only once it is known to be a file of this workspace.
        self.regular_size(&file)?;
        file.set_len(0)
            .and_then(|()| file.write_all(content.as_bytes()))
            .with_context(|| format!("write {}", self.asked))
    }

    /// Asked of the open file, so it cannot be swapped after the check.
    fn regular_size(&self, file: &File) -> Result<u64> {
        let metadata = file
            .metadata()
            .with_context(|| format!("stat {}", self.asked))?;
        if !metadata.is_file() {
            bail!("not a file: {}", self.asked);
        }
        Ok(metadata.len())
    }

    /// Walk from the workspace to the file one folder at a time, following no
    /// link. Never waits: a named pipe opens at once, or not at all.
    #[cfg(unix)]
    fn open(&self, write: bool) -> Result<File> {
        use rustix::fs::{open, openat, Mode, OFlags};
        let folder_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let file_flags = OFlags::NOFOLLOW
            | OFlags::NONBLOCK
            | OFlags::CLOEXEC
            | if write {
                OFlags::WRONLY | OFlags::CREATE
            } else {
                OFlags::RDONLY
            };
        let Some(name) = self.inside.file_name() else {
            bail!("not a file: {}", self.asked);
        };
        let context = || format!("open {}", self.asked);
        let mut folder = open(&self.root, folder_flags, Mode::empty()).with_context(context)?;
        for part in self.inside.parent().into_iter().flat_map(Path::components) {
            folder = openat(&folder, part.as_os_str(), folder_flags, Mode::empty())
                .with_context(context)?;
        }
        let file = openat(&folder, name, file_flags, Mode::from_raw_mode(0o666))
            .map_err(std::io::Error::from)
            .with_context(context)?;
        Ok(File::from(file))
    }

    /// Windows has no walk that refuses links in the standard library, so a
    /// link swapped in after [`resolve`] is only caught by looking once more.
    #[cfg(not(unix))]
    fn open(&self, write: bool) -> Result<File> {
        let path = self.root.join(&self.inside);
        if path.canonicalize().is_ok_and(|now| now != path) {
            bail!("{} changed while it was being opened", self.asked);
        }
        let mut options = File::options();
        if write {
            options.write(true).create(true).truncate(false);
        } else {
            options.read(true);
        }
        options
            .open(&path)
            .with_context(|| format!("open {}", self.asked))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A workspace beside a folder it must not reach, which holds `secret.txt`.
    struct Place {
        _temp: tempfile::TempDir,
        root: PathBuf,
        outside: PathBuf,
    }

    impl Place {
        fn new() -> Self {
            let temp = tempfile::tempdir().unwrap();
            let (root, outside) = (temp.path().join("work"), temp.path().join("outside"));
            fs::create_dir_all(root.join("docs")).unwrap();
            fs::create_dir(&outside).unwrap();
            fs::write(root.join("docs/a.txt"), "a\n").unwrap();
            fs::write(outside.join("secret.txt"), "secret\n").unwrap();
            Self {
                _temp: temp,
                root,
                outside,
            }
        }

        fn link(&self, target: impl AsRef<Path>, at: &str) {
            symlink(target, self.root.join(at)).unwrap();
        }

        fn read(&self, path: &str) -> Result<String> {
            resolve(&self.root, path)?.read()
        }

        fn write(&self, path: &str) -> Result<()> {
            resolve(&self.root, path)?.write("changed\n")
        }

        /// Refused both ways, and nothing outside was touched or made.
        #[track_caller]
        fn refuses(&self, path: &str, reason: &str) {
            for message in [
                self.read(path).unwrap_err().to_string(),
                self.write(path).unwrap_err().to_string(),
            ] {
                assert!(message.contains(reason), "{message}");
            }
            self.outside_is_untouched();
        }

        #[track_caller]
        fn outside_is_untouched(&self) {
            let secret = fs::read_to_string(self.outside.join("secret.txt")).unwrap();
            assert_eq!(secret, "secret\n");
            assert_eq!(fs::read_dir(&self.outside).unwrap().count(), 1);
        }
    }

    const OUTSIDE: &str = "path escapes workspace: ";

    #[test]
    fn a_link_that_leads_outside_is_refused() {
        let place = Place::new();
        place.link(place.outside.join("secret.txt"), "absolute");
        place.link("../outside/secret.txt", "relative");
        place.link(&place.outside, "folder");
        for path in [
            "absolute",
            "relative",
            "folder/secret.txt",
            "folder/new.txt",
        ] {
            place.refuses(path, OUTSIDE);
        }
    }

    #[test]
    fn a_link_that_stays_inside_is_followed() {
        let place = Place::new();
        place.link("docs/a.txt", "file");
        place.link("docs", "folder");
        place.link(place.root.join("docs/a.txt"), "absolute");
        for path in ["file", "folder/a.txt", "absolute"] {
            assert_eq!(place.read(path).unwrap(), "a\n");
        }
        place.write("file").unwrap();
        assert_eq!(place.read("docs/a.txt").unwrap(), "changed\n");
        let still_a_link = fs::symlink_metadata(place.root.join("file")).unwrap();
        assert!(still_a_link.is_symlink(), "the link itself is kept");
        place.write("folder/new.txt").unwrap();
        assert_eq!(place.read("docs/new.txt").unwrap(), "changed\n");
    }

    #[test]
    fn a_chain_of_links_is_judged_by_where_it_ends() {
        let place = Place::new();
        place.link("docs/a.txt", "in-1");
        place.link("in-1", "in-2");
        assert_eq!(place.read("in-2").unwrap(), "a\n");

        place.link("../outside/secret.txt", "out-1");
        place.link("out-1", "out-2");
        place.link("out-2", "docs/out-3");
        place.refuses("out-2", OUTSIDE);

        // Out of the workspace and back in again ends inside.
        symlink(place.root.join("docs"), place.outside.join("back")).unwrap();
        place.link("../outside/back/a.txt", "round");
        assert_eq!(place.read("round").unwrap(), "a\n");

        place.link("loop-b", "loop-a");
        place.link("loop-a", "loop-b");
        assert!(place.read("loop-a").is_err());
        assert!(place.write("loop-a").is_err());
    }

    #[test]
    fn a_link_to_nothing_never_creates_a_file() {
        let place = Place::new();
        place.link("../outside/made.txt", "outside");
        place.link("docs/made.txt", "inside");
        for path in ["outside", "inside"] {
            place.refuses(path, "is a link to a file that does not exist");
        }
        assert!(!place.root.join("docs/made.txt").exists());
    }

    #[test]
    fn a_link_swapped_in_after_the_check_is_not_followed() {
        let place = Place::new();
        let secret = place.outside.join("secret.txt");

        // The file itself.
        let checked = resolve(&place.root, "docs/a.txt").unwrap();
        fs::remove_file(place.root.join("docs/a.txt")).unwrap();
        symlink(&secret, place.root.join("docs/a.txt")).unwrap();
        assert!(checked.write("changed\n").is_err());
        assert!(checked.read().is_err());

        // A new file that was not there at the check.
        let checked = resolve(&place.root, "docs/secret.txt").unwrap();
        symlink(&secret, place.root.join("docs/secret.txt")).unwrap();
        assert!(checked.write("changed\n").is_err());

        // A folder on the way to it.
        let checked = resolve(&place.root, "docs/secret.txt.new").unwrap();
        fs::rename(place.root.join("docs"), place.root.join("moved")).unwrap();
        symlink(&place.outside, place.root.join("docs")).unwrap();
        assert!(checked.write("changed\n").is_err());
        place.outside_is_untouched();
    }

    #[test]
    fn only_regular_files_are_opened() {
        let place = Place::new();
        let made = std::process::Command::new("mkfifo")
            .arg(place.root.join("pipe"))
            .status()
            .unwrap();
        assert!(made.success());
        assert!(place.read("pipe").is_err(), "a pipe does not wait");
        assert!(place.write("pipe").is_err());
        assert!(place.read("docs").is_err());
        assert!(place.write("docs").is_err());
        for path in [
            "",
            ".",
            "../outside/secret.txt",
            "docs/../../outside/secret.txt",
        ] {
            assert!(place.read(path).is_err());
            assert!(place.write(path).is_err());
        }
    }

    #[test]
    fn a_shorter_text_leaves_nothing_of_the_old_one() {
        let place = Place::new();
        fs::write(place.root.join("docs/a.txt"), "a much longer text\n").unwrap();
        place.write("docs/a.txt").unwrap();
        assert_eq!(place.read("docs/a.txt").unwrap(), "changed\n");
        assert!(place.write("nowhere/a.txt").is_err(), "no folder is made");
    }

    #[test]
    fn a_file_that_is_gone_can_be_told_from_a_link_to_nothing() {
        let place = Place::new();
        let gone = place.read("docs/gone.txt").unwrap_err();
        assert_eq!(gone.to_string(), "not a file: docs/gone.txt");
        place.link("docs/gone.txt", "link");
        let link = place.read("link").unwrap_err().to_string();
        assert!(!link.starts_with("not a file"), "{link}");
    }
}
