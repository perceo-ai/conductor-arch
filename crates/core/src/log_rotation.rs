//! A size-capped log file that keeps a fixed number of older generations.
//!
//! archcar appends to one `archcar.log` for the life of the install. On a
//! daemon that has run for months that file reached 1.6 GB, which is slow to
//! read, impossible to attach to a bug report, and eventually a disk problem.
//! Rotation by time (what `tracing-appender` offers) does not bound the total,
//! and it also renames the live file, which every tool and doc that points at
//! `archcar.log` would have to learn about.
//!
//! So: the live path never changes. When a write would take the file past
//! `max_bytes` it is renamed to `<path>.1` (and `.1` to `.2`, up to `keep`,
//! oldest discarded) and a fresh file takes its place.
//!
//! Another process can rotate the same path: a daemon opens its log before
//! it waits out a rival daemon still serving the endpoint, and the rival may
//! rotate meanwhile. The handle then points at an archive (or a deleted
//! inode), so before each record the file checks that its handle is still
//! the live path and reopens it when it is not.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Rotate once the live file passes this. Big enough to hold a long debugging
/// session, small enough to open in an editor.
pub const DEFAULT_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Older generations kept beside the live file. With the default size that
/// bounds the logs at about 256 MB.
pub const DEFAULT_KEEP: u32 = 3;

/// The name of generation `index` (1 being the newest archive).
pub fn archive_path(path: &Path, index: u32) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{index}"));
    path.with_file_name(name)
}

/// An append-only log file that rotates itself by size.
#[derive(Debug)]
pub struct RotatingLogFile {
    path: PathBuf,
    max_bytes: u64,
    keep: u32,
    file: File,
    /// The `(device, inode)` the handle was opened on, to notice the live
    /// path being replaced underneath it.
    identity: Option<(u64, u64)>,
    written: u64,
    /// Whether the last write ended a record, so the next one may rotate.
    /// A file reopened at startup starts at a boundary: the previous process
    /// wrote whole records.
    at_record_start: bool,
}

impl RotatingLogFile {
    /// Open (or create) `path` for appending, rotating when it would pass
    /// `max_bytes`. `keep` is how many older generations to retain; 0 means
    /// the live file is simply truncated when it fills.
    pub fn open(path: impl Into<PathBuf>, max_bytes: u64, keep: u32) -> io::Result<Self> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let meta = file.metadata().ok();
        Ok(Self {
            path,
            max_bytes: max_bytes.max(1),
            keep,
            file,
            identity: meta.as_ref().and_then(file_identity),
            written: meta.map_or(0, |meta| meta.len()),
            at_record_start: true,
        })
    }

    /// `open` with the defaults.
    pub fn open_default(path: impl Into<PathBuf>) -> io::Result<Self> {
        Self::open(path, DEFAULT_MAX_BYTES, DEFAULT_KEEP)
    }

    /// Whether this write starts a generation of its own: the file is full and
    /// the previous record ended.
    ///
    /// A formatted log event does not always arrive in one `write` call — the
    /// trailing newline in particular comes separately — so rotating purely on
    /// size would cut records in half. Waiting for a record boundary keeps
    /// every record whole, at the cost of overshooting the cap by the last
    /// record written.
    fn full_at_a_record_boundary(&self) -> bool {
        self.written >= self.max_bytes && self.at_record_start
    }

    /// Whether `path` no longer names the file this handle writes to: some
    /// other process renamed or removed it (a rival daemon rotating it, say).
    fn live_path_replaced(&self) -> bool {
        let Some(held) = self.identity else {
            return false;
        };
        match fs::metadata(&self.path) {
            Ok(meta) => file_identity(&meta) != Some(held),
            Err(err) => err.kind() == io::ErrorKind::NotFound,
        }
    }

    /// Point the handle back at the live path, appending to whatever is
    /// there now.
    fn reopen(&mut self) -> io::Result<()> {
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        self.adopt_metadata();
        Ok(())
    }

    fn adopt_metadata(&mut self) {
        let meta = self.file.metadata().ok();
        self.identity = meta.as_ref().and_then(file_identity);
        self.written = meta.map_or(0, |meta| meta.len());
    }

    fn rotate(&mut self) -> io::Result<()> {
        // Oldest first, so each rename lands on a free name.
        for index in (1..=self.keep).rev() {
            let from = if index == 1 {
                self.path.clone()
            } else {
                archive_path(&self.path, index - 1)
            };
            if !from.exists() {
                continue;
            }
            let to = archive_path(&self.path, index);
            if index == self.keep {
                let _ = fs::remove_file(&to);
            }
            fs::rename(&from, &to)?;
        }
        // `keep == 0`: nothing to preserve, so the live file is replaced.
        self.file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(self.keep == 0)
            .append(self.keep > 0)
            .open(&self.path)?;
        self.adopt_metadata();
        self.at_record_start = true;
        Ok(())
    }
}

impl Write for RotatingLogFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // Only between records, so a record is never split across files.
        if self.at_record_start && self.live_path_replaced() {
            self.reopen()?;
        }
        if self.full_at_a_record_boundary() {
            self.rotate()?;
        }
        let written = self.file.write(buf)?;
        self.written = self.written.saturating_add(written as u64);
        self.at_record_start = buf.last() == Some(&b'\n');
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(unix)]
fn file_identity(meta: &fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((meta.dev(), meta.ino()))
}

/// No stable file identity in std off Unix; Windows also refuses to rename a
/// file another process holds open, so the live path cannot move under us.
#[cfg(not(unix))]
fn file_identity(_meta: &fs::Metadata) -> Option<(u64, u64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_line(log: &mut RotatingLogFile, line: &str) {
        log.write_all(line.as_bytes()).unwrap();
        log.write_all(b"\n").unwrap();
        log.flush().unwrap();
    }

    #[test]
    fn archive_names_sit_beside_the_live_file() {
        let path = Path::new("/var/log/archcar.log");
        assert_eq!(archive_path(path, 1), Path::new("/var/log/archcar.log.1"));
        assert_eq!(archive_path(path, 3), Path::new("/var/log/archcar.log.3"));
    }

    #[test]
    fn the_live_path_stays_put_and_older_generations_shift_down() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("archcar.log");
        // 10 bytes: every 9-character line plus its newline fills the file.
        let mut log = RotatingLogFile::open(&path, 10, 2).unwrap();

        write_line(&mut log, "aaaaaaaaa");
        write_line(&mut log, "bbbbbbbbb");
        write_line(&mut log, "ccccccccc");
        write_line(&mut log, "ddddddddd");

        // The newest record is always in the live file, under its own name,
        // and each full file moved down one generation whole.
        assert_eq!(fs::read_to_string(&path).unwrap(), "ddddddddd\n");
        assert_eq!(
            fs::read_to_string(archive_path(&path, 1)).unwrap(),
            "ccccccccc\n"
        );
        assert_eq!(
            fs::read_to_string(archive_path(&path, 2)).unwrap(),
            "bbbbbbbbb\n"
        );
        // The oldest was discarded rather than kept as a third generation.
        assert!(!archive_path(&path, 3).exists());
        assert!(!archive_path(&path, 4).exists());
    }

    #[test]
    fn the_total_is_bounded_by_the_generations_kept() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("archcar.log");
        let mut log = RotatingLogFile::open(&path, 64, 2).unwrap();

        for index in 0..500 {
            write_line(&mut log, &format!("line {index:03}"));
        }

        let total: u64 = [path.clone(), archive_path(&path, 1), archive_path(&path, 2)]
            .iter()
            .filter_map(|path| fs::metadata(path).ok())
            .map(|meta| meta.len())
            .sum();
        // Three generations of at most 64 bytes, where 1.6 GB used to grow
        // without a ceiling.
        // Three generations, each at most the cap plus the record that filled
        // it, where 1.6 GB used to grow without a ceiling.
        assert!(total <= (64 + 16) * 3, "logs grew to {total} bytes");
        // Nothing older than the kept generations is left behind.
        assert!(!archive_path(&path, 3).exists());
        // And the newest line is still readable at the stable path.
        assert!(fs::read_to_string(&path).unwrap().contains("line 499"));
    }

    #[test]
    fn reopening_counts_what_is_already_there() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("archcar.log");
        fs::write(&path, "x".repeat(40)).unwrap();

        let mut log = RotatingLogFile::open(&path, 32, 1).unwrap();
        write_line(&mut log, "new");

        // The restart did not append to an already-full file.
        assert_eq!(fs::read_to_string(&path).unwrap(), "new\n");
        assert_eq!(
            fs::read_to_string(archive_path(&path, 1)).unwrap().len(),
            40
        );
    }

    #[test]
    fn a_record_larger_than_the_cap_still_lands_whole() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("archcar.log");
        let mut log = RotatingLogFile::open(&path, 8, 1).unwrap();

        // Written the way a formatted event arrives: the record first, its
        // newline in a separate call.
        let long = "l".repeat(100);
        write_line(&mut log, &long);

        // A record bigger than the cap is never split across generations.
        assert_eq!(fs::read_to_string(&path).unwrap(), format!("{long}\n"));
        assert!(!archive_path(&path, 1).exists());
    }

    /// A daemon opens its log, then waits out a rival that still serves the
    /// endpoint. The rival rotates the shared log meanwhile. Once the waiting
    /// daemon takes over, its lines belong in the live file, not in the
    /// archive its old handle now points at.
    #[cfg(unix)]
    #[test]
    fn a_rival_rotating_the_log_does_not_strand_later_lines_in_an_archive() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("archcar.log");
        let mut waiting = RotatingLogFile::open(&path, 1024, 2).unwrap();
        write_line(&mut waiting, "waiting for the rival to exit");

        // The rival fills and rotates the same path.
        let mut rival = RotatingLogFile::open(&path, 10, 2).unwrap();
        write_line(&mut rival, "rival line");
        write_line(&mut rival, "rival last");
        drop(rival);

        write_line(&mut waiting, "took over the endpoint");

        let live = fs::read_to_string(&path).unwrap();
        assert!(
            live.contains("took over the endpoint"),
            "post-takeover line missing from the live log: {live:?}"
        );
        for index in 1..=2 {
            let archive = fs::read_to_string(archive_path(&path, index)).unwrap_or_default();
            assert!(
                !archive.contains("took over the endpoint"),
                "post-takeover line went to archive {index}: {archive:?}"
            );
        }
    }

    /// The live file deleted outright (by hand, or a log cleaner): later
    /// lines recreate it instead of going into an unlinked inode.
    #[cfg(unix)]
    #[test]
    fn a_deleted_live_file_is_recreated() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("archcar.log");
        let mut log = RotatingLogFile::open(&path, 1024, 2).unwrap();
        write_line(&mut log, "before");
        fs::remove_file(&path).unwrap();

        write_line(&mut log, "after");

        assert_eq!(fs::read_to_string(&path).unwrap(), "after\n");
    }

    #[test]
    fn keeping_nothing_truncates_in_place() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("archcar.log");
        let mut log = RotatingLogFile::open(&path, 10, 0).unwrap();

        write_line(&mut log, "aaaaaaaaa");
        write_line(&mut log, "bbbbbbbbb");

        assert_eq!(fs::read_to_string(&path).unwrap(), "bbbbbbbbb\n");
        assert!(!archive_path(&path, 1).exists());
    }
}
