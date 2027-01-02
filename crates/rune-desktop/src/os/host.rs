//! The computer the app runs on, as far as this crate touches it directly:
//! running programs, and handing paths to the file manager.
//!
//! [`Host::System`] is the real thing. [`Host::Scripted`] is for tests and
//! headless renders: it starts nothing, records what was asked, and answers
//! from a script, so a test can never open a person's editor.
//!
//! Every method blocks, and is called off the UI thread through
//! [`super::Os::run`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
#[cfg(target_os = "macos")]
use std::os::unix::fs::MetadataExt;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

use super::system::SystemHost;

/// The program downloads are made with. It ships with macOS, Windows and
/// nearly every Linux, and core already uses it for the same reason.
pub(super) const DOWNLOADER: &str = "curl";

/// A program to run: what, with which arguments, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub program: String,
    pub arguments: Vec<String>,
    pub directory: Option<PathBuf>,
}

impl Invocation {
    #[must_use]
    pub fn new(program: &str, arguments: &[&str]) -> Self {
        Self {
            program: program.to_owned(),
            arguments: arguments
                .iter()
                .map(|&argument| argument.to_owned())
                .collect(),
            directory: None,
        }
    }

    #[must_use]
    pub fn in_directory(mut self, directory: &Path) -> Self {
        self.directory = Some(directory.to_owned());
        self
    }
}

/// Why a program did not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    /// No program of that name on the search path.
    #[error("{program} is not installed")]
    NotFound { program: String },
    /// The operating system would not start it.
    #[error("{program} could not be started: {reason}")]
    NotStarted { program: String, reason: String },
    /// It ran and reported failure. `detail` is what it printed.
    #[error("{program} failed: {detail}")]
    Failed { program: String, detail: String },
    #[error("{program} took too long")]
    TimedOut { program: String },
}

impl RunError {
    pub(super) fn not_found(invocation: &Invocation) -> Self {
        Self::NotFound {
            program: invocation.program.clone(),
        }
    }
}

/// One thing a scripted host was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostCall {
    /// Run a program and read what it prints.
    Run(Invocation),
    /// Start a program and leave it running.
    Launch(Invocation),
    /// Fetch what is at an address.
    Download(String),
    OpenPath(PathBuf),
    RevealPath(PathBuf),
}

/// Why a bounded open was refused before reaching the operating system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenBoundaryError {
    OutsideWorkspace,
    System(String),
}

/// Why a file could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// It is over the limit the caller set.
    TooBig,
    /// It is missing, or not a file this app may read.
    Unreadable,
}

/// What a scripted host answers with. Programs with no scripted answer are
/// reported as not installed.
#[derive(Default)]
pub struct Script {
    calls: Vec<HostCall>,
    /// What `run` prints, by program and first argument (`gh api`).
    outputs: BTreeMap<String, Result<String, RunError>>,
    /// Programs `launch` can find.
    installed: BTreeSet<String>,
    /// Paths that exist.
    paths: BTreeSet<PathBuf>,
    /// What is in the files a test wrote.
    contents: BTreeMap<PathBuf, Vec<u8>>,
    /// What `download` fetches, by address.
    served: BTreeMap<String, Vec<u8>>,
}

/// See the module documentation. Cheap to clone; clones share one host.
#[derive(Clone)]
pub enum Host {
    System(Arc<SystemHost>),
    Scripted(Arc<Mutex<Script>>),
}

impl Host {
    #[must_use]
    pub fn system() -> Self {
        Self::System(Arc::new(SystemHost::default()))
    }

    /// A host that starts nothing and has no programs or paths until a test
    /// scripts them.
    #[must_use]
    pub fn scripted() -> Self {
        Self::Scripted(Arc::new(Mutex::new(Script::default())))
    }

    /// Whether work on this host should leave the UI thread. A scripted host
    /// answers at once, and tests need the order to be repeatable.
    #[must_use]
    pub const fn is_threaded(&self) -> bool {
        matches!(self, Self::System(_))
    }

    fn script<T>(&self, with: impl FnOnce(&mut Script) -> T) -> Option<T> {
        match self {
            Self::System(_) => None,
            Self::Scripted(script) => Some(with(
                &mut script.lock().unwrap_or_else(PoisonError::into_inner),
            )),
        }
    }

    /// Script what `program first-argument` prints, or how it fails.
    pub fn answer(&self, program: &str, first_argument: &str, output: Result<&str, RunError>) {
        self.script(|script| {
            script.outputs.insert(
                format!("{program} {first_argument}"),
                output.map(str::to_owned),
            );
        });
    }

    /// Script that `program` is installed, so `launch` finds it.
    pub fn install(&self, program: &str) {
        self.script(|script| script.installed.insert(program.to_owned()));
    }

    /// Script that `path` exists.
    pub fn create(&self, path: &Path) {
        self.script(|script| script.paths.insert(path.to_owned()));
    }

    /// Everything a scripted host was asked to do, oldest first.
    #[must_use]
    pub fn calls(&self) -> Vec<HostCall> {
        self.script(|script| script.calls.clone())
            .unwrap_or_default()
    }

    /// Script a file and what is in it.
    pub fn write(&self, path: &Path, bytes: &[u8]) {
        self.script(|script| {
            script.paths.insert(path.to_path_buf());
            script.contents.insert(path.to_path_buf(), bytes.to_vec());
        });
    }

    /// Script what is at `url`, so `download` fetches it.
    pub fn serve(&self, url: &str, bytes: &[u8]) {
        self.script(|script| script.served.insert(url.to_owned(), bytes.to_vec()));
    }

    /// Fetch what is at `url`, an `https` address, when it is at most
    /// `limit` bytes.
    ///
    /// # Errors
    /// [`RunError`] when `curl` is missing, the address does not answer in
    /// time or with success, or what it sends is over the limit.
    pub fn download(&self, url: &str, limit: u64) -> Result<Vec<u8>, RunError> {
        let bytes = match self {
            Self::System(system) => system.download(url, limit)?,
            Self::Scripted(_) => self
                .script(|script| {
                    script.calls.push(HostCall::Download(url.to_owned()));
                    script.served.get(url).cloned()
                })
                .flatten()
                .ok_or_else(|| RunError::Failed {
                    program: DOWNLOADER.to_owned(),
                    detail: format!("nothing is served at {url}"),
                })?,
        };
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
            return Err(RunError::Failed {
                program: DOWNLOADER.to_owned(),
                detail: format!("{url} sent more than {limit} bytes"),
            });
        }
        Ok(bytes)
    }

    /// Read a whole file of at most `limit` bytes.
    ///
    /// # Errors
    /// [`ReadError`] when the file is bigger than that or cannot be read.
    pub fn read_file(&self, path: &Path, limit: u64) -> Result<Vec<u8>, ReadError> {
        let scripted = self.script(|script| script.contents.get(path).cloned());
        let bytes = if let Some(found) = scripted {
            found.ok_or(ReadError::Unreadable)?
        } else {
            let size = std::fs::metadata(path)
                .map_err(|_| ReadError::Unreadable)?
                .len();
            if size > limit {
                return Err(ReadError::TooBig);
            }
            std::fs::read(path).map_err(|_| ReadError::Unreadable)?
        };
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
            return Err(ReadError::TooBig);
        }
        Ok(bytes)
    }

    /// Write a file where a person asked for it, over any that is there.
    ///
    /// # Errors
    /// The reason, as the operating system gave it.
    pub fn save_file(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        match self {
            Self::System(_) => std::fs::write(path, bytes).map_err(|error| error.to_string()),
            Self::Scripted(_) => {
                self.write(path, bytes);
                Ok(())
            }
        }
    }

    #[must_use]
    pub fn exists(&self, path: &Path) -> bool {
        self.script(|script| script.paths.contains(path))
            .unwrap_or_else(|| path.exists())
    }

    /// The exact path to hand to the OS after proving it stays inside the
    /// workspace root. On the real host this follows symlinks first, so the
    /// opened path is the same one that was checked.
    #[must_use]
    pub fn path_inside(&self, root: &Path, path: &Path) -> Option<PathBuf> {
        match self {
            Self::System(_) => real_path_inside(root, path),
            Self::Scripted(_) => path.strip_prefix(root).ok().map(|_| path.to_owned()),
        }
    }

    /// Run a program to completion and return what it printed.
    ///
    /// # Errors
    /// [`RunError`] when it is missing, cannot start, fails or hangs.
    pub fn run(&self, invocation: &Invocation) -> Result<String, RunError> {
        match self {
            Self::System(system) => system.run(invocation),
            Self::Scripted(_) => self
                .script(|script| {
                    script.calls.push(HostCall::Run(invocation.clone()));
                    let first = invocation.arguments.first().map_or("", String::as_str);
                    script
                        .outputs
                        .get(&format!("{} {first}", invocation.program))
                        .cloned()
                })
                .flatten()
                .unwrap_or_else(|| Err(RunError::not_found(invocation))),
        }
    }

    /// Start a program and leave it running, detached from the app.
    ///
    /// # Errors
    /// [`RunError::NotFound`] or [`RunError::NotStarted`].
    pub fn launch(&self, invocation: &Invocation) -> Result<(), RunError> {
        match self {
            Self::System(system) => system.launch(invocation),
            Self::Scripted(_) => self
                .script(|script| {
                    script.calls.push(HostCall::Launch(invocation.clone()));
                    script.installed.contains(&invocation.program)
                })
                .filter(|&installed| installed)
                .map(|_| ())
                .ok_or_else(|| RunError::not_found(invocation)),
        }
    }

    /// Whether `program` can be found on the search path.
    #[must_use]
    pub fn has_program(&self, program: &str) -> bool {
        match self {
            Self::System(system) => system.find(program).is_some(),
            Self::Scripted(_) => self
                .script(|script| script.installed.contains(program))
                .unwrap_or_default(),
        }
    }

    /// Open a file or folder with whatever the operating system uses for it.
    ///
    /// # Errors
    /// The reason, as the operating system gave it.
    pub fn open_path(&self, path: &Path) -> Result<(), String> {
        match self {
            Self::System(_) => rune::open_path(path).map_err(|error| error.to_string()),
            Self::Scripted(_) => {
                self.script(|script| script.calls.push(HostCall::OpenPath(path.to_owned())));
                Ok(())
            }
        }
    }

    /// Open a path only if the resolved path stays inside `root`. The real
    /// host opens a private copy made from a non-following file handle, not
    /// the mutable link path that was clicked.
    ///
    /// # Errors
    /// [`OpenBoundaryError::OutsideWorkspace`] if the resolved path escapes
    /// `root`, or [`OpenBoundaryError::System`] if the OS refuses the open.
    pub fn open_path_inside(&self, root: &Path, path: &Path) -> Result<(), OpenBoundaryError> {
        match self {
            Self::System(_) => {
                let copy = copy_inside_to_temp(root, path)?;
                let result = open_private_copy(&copy);
                if result.is_err() {
                    drop(copy.file);
                    let _ = fs::remove_file(&copy.path);
                    if let Some(parent) = copy.path.parent() {
                        let _ = fs::remove_dir(parent);
                    }
                }
                result
            }
            Self::Scripted(_) => {
                let path = self
                    .path_inside(root, path)
                    .ok_or(OpenBoundaryError::OutsideWorkspace)?;
                self.open_path(&path).map_err(OpenBoundaryError::System)
            }
        }
    }

    /// Show a file or folder, selected, in the file manager.
    ///
    /// # Errors
    /// The reason, as the operating system gave it.
    pub fn reveal_path(&self, path: &Path) -> Result<(), String> {
        match self {
            Self::System(_) => rune::reveal_path(path).map_err(|error| error.to_string()),
            Self::Scripted(_) => {
                self.script(|script| script.calls.push(HostCall::RevealPath(path.to_owned())));
                Ok(())
            }
        }
    }
}

struct PrivateOpenCopy {
    path: PathBuf,
    file: File,
}

fn real_path_inside(root: &Path, path: &Path) -> Option<PathBuf> {
    let root = std::fs::canonicalize(root).ok()?;
    let path = std::fs::canonicalize(path).ok()?;
    path.strip_prefix(root).ok()?;
    Some(path)
}

fn copy_inside_to_temp(root: &Path, path: &Path) -> Result<PrivateOpenCopy, OpenBoundaryError> {
    let resolved = real_path_inside(root, path).ok_or(OpenBoundaryError::OutsideWorkspace)?;
    let mut source = open_inside_source(&resolved)?;
    let (copy, mut target) = create_temp_open_copy(path)?;
    io::copy(&mut source, &mut target).map_err(|error| system_error(&error))?;
    target.sync_all().map_err(|error| system_error(&error))?;
    Ok(PrivateOpenCopy {
        path: copy,
        file: target,
    })
}

#[cfg(unix)]
fn open_inside_source(path: &Path) -> Result<File, OpenBoundaryError> {
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|error| match error.raw_os_error() {
            Some(code) if code == libc::ELOOP => OpenBoundaryError::OutsideWorkspace,
            _ => system_error(&error),
        })
}

#[cfg(not(unix))]
fn open_inside_source(path: &Path) -> Result<File, OpenBoundaryError> {
    File::open(path).map_err(|error| system_error(&error))
}

fn create_temp_open_copy(original: &Path) -> Result<(PathBuf, File), OpenBoundaryError> {
    for _ in 0..16 {
        let directory = private_temp_directory()?;
        let path = directory.join(temp_open_file_name(original)?);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        let file = options.mode(0o600).open(&path);
        #[cfg(not(unix))]
        let file = options.open(&path);
        match file {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(system_error(&error)),
        }
    }
    Err(OpenBoundaryError::System(
        "could not create a private temporary file".to_owned(),
    ))
}

fn private_temp_directory() -> Result<PathBuf, OpenBoundaryError> {
    for _ in 0..16 {
        let directory = std::env::temp_dir().join(format!("archductor-open-{}", random_hex()?));
        match create_private_directory(&directory) {
            Ok(()) => return Ok(directory),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(system_error(&error)),
        }
    }
    Err(OpenBoundaryError::System(
        "could not create a private temporary directory".to_owned(),
    ))
}

#[cfg(unix)]
fn create_private_directory(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(not(unix))]
fn create_private_directory(path: &Path) -> io::Result<()> {
    fs::create_dir(path)
}

fn temp_open_file_name(original: &Path) -> Result<String, OpenBoundaryError> {
    let mut name = format!("file-{}", random_hex()?);
    if let Some(extension) = original
        .extension()
        .and_then(|extension| extension.to_str())
    {
        name.push('.');
        name.push_str(extension);
    }
    Ok(name)
}

#[cfg(target_os = "macos")]
fn open_private_copy(copy: &PrivateOpenCopy) -> Result<(), OpenBoundaryError> {
    open_macos_file_reference(copy)
}

#[cfg(not(target_os = "macos"))]
fn open_private_copy(copy: &PrivateOpenCopy) -> Result<(), OpenBoundaryError> {
    let size = copy.file.metadata().map_or(0, |metadata| metadata.len());
    let kind = copy
        .path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("file");
    Err(OpenBoundaryError::System(format!(
        "opening a {size}-byte {kind} workspace file in the default app is only supported on macOS"
    )))
}

#[cfg(target_os = "macos")]
fn open_macos_file_reference(copy: &PrivateOpenCopy) -> Result<(), OpenBoundaryError> {
    use rune_objc::NSString;
    use rune_objc::app_kit::NSWorkspace;
    use rune_objc::foundation::NSURL;

    let path = copy
        .path
        .to_str()
        .ok_or_else(|| OpenBoundaryError::System("path is not valid UTF-8".to_owned()))?;
    let path_url = NSURL::file_url_with_path(&NSString::from_str(path));
    let reference_url = path_url.file_reference_url().ok_or_else(|| {
        OpenBoundaryError::System("could not create a file reference URL".to_owned())
    })?;
    let reference_path = reference_url
        .file_path_url()
        .and_then(|url| url.path())
        .map(|path| PathBuf::from(path.to_string_utf8()))
        .ok_or_else(|| {
            OpenBoundaryError::System("could not resolve the file reference URL".to_owned())
        })?;
    if !same_open_file(&copy.file, &reference_path).map_err(|error| system_error(&error))? {
        return Err(OpenBoundaryError::System(
            "temporary copy changed before it could be opened".to_owned(),
        ));
    }
    if NSWorkspace::shared_workspace().open_url(&reference_url) {
        Ok(())
    } else {
        Err(OpenBoundaryError::System(
            "no app opened the temporary copy".to_owned(),
        ))
    }
}

#[cfg(target_os = "macos")]
fn same_open_file(file: &File, path: &Path) -> io::Result<bool> {
    let file = file.metadata()?;
    let path = fs::metadata(path)?;
    Ok(file.dev() == path.dev() && file.ino() == path.ino())
}

fn random_hex() -> Result<String, OpenBoundaryError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| system_error(&error))?;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut text, "{byte:02x}").map_err(|error| system_error(&error))?;
    }
    Ok(text)
}

fn system_error(error: &impl ToString) -> OpenBoundaryError {
    OpenBoundaryError::System(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Host, HostCall, Invocation, OpenBoundaryError, RunError};

    #[test]
    fn a_scripted_host_records_and_answers() {
        let host = Host::scripted();
        host.answer("gh", "api", Ok("[]"));
        host.install("code");
        let list = Invocation::new("gh", &["api", "user/repos"]);
        let edit = Invocation::new("code", &["/work"]).in_directory(Path::new("/work"));
        assert_eq!(host.run(&list), Ok("[]".to_owned()));
        assert_eq!(host.launch(&edit), Ok(()));
        assert_eq!(
            host.launch(&Invocation::new("cursor", &["/work"])),
            Err(RunError::NotFound {
                program: "cursor".to_owned()
            })
        );
        assert!(host.has_program("code") && !host.has_program("cursor"));
        assert_eq!(
            host.calls().first(),
            Some(&HostCall::Run(list)),
            "calls are recorded in order"
        );
        assert_eq!(host.calls().len(), 3);
    }

    #[test]
    fn a_scripted_host_downloads_only_what_it_serves_and_within_the_limit() {
        let host = Host::scripted();
        host.serve("https://example.test/a.png", &[1, 2, 3]);
        assert_eq!(
            host.download("https://example.test/a.png", 3),
            Ok(vec![1, 2, 3])
        );
        assert!(host.download("https://example.test/a.png", 2).is_err());
        assert!(host.download("https://example.test/b.png", 3).is_err());
        assert_eq!(
            host.calls().first(),
            Some(&HostCall::Download("https://example.test/a.png".to_owned()))
        );
    }

    #[test]
    fn a_scripted_host_only_has_the_paths_it_was_given() {
        let host = Host::scripted();
        host.create(Path::new("/work/tokyo"));
        assert!(host.exists(Path::new("/work/tokyo")));
        assert!(!host.exists(Path::new("/work/osaka")));
        assert_eq!(
            host.path_inside(
                Path::new("/work/tokyo"),
                Path::new("/work/tokyo/docs/report.pdf")
            ),
            Some(PathBuf::from("/work/tokyo/docs/report.pdf"))
        );
        assert_eq!(
            host.path_inside(
                Path::new("/work/tokyo"),
                Path::new("/work/osaka/docs/report.pdf")
            ),
            None
        );
        host.open_path(Path::new("/work/tokyo")).unwrap();
        host.reveal_path(Path::new("/work/tokyo/a.rs")).unwrap();
        assert_eq!(
            host.calls(),
            [
                HostCall::OpenPath(PathBuf::from("/work/tokyo")),
                HostCall::RevealPath(PathBuf::from("/work/tokyo/a.rs")),
            ]
        );
    }

    #[test]
    fn a_scripted_host_opens_only_inside_a_workspace_boundary() {
        let host = Host::scripted();
        host.create(Path::new("/work/tokyo/report.pdf"));
        assert_eq!(
            host.open_path_inside(
                Path::new("/work/tokyo"),
                Path::new("/work/tokyo/report.pdf")
            ),
            Ok(())
        );
        assert_eq!(
            host.open_path_inside(
                Path::new("/work/tokyo"),
                Path::new("/work/osaka/report.pdf")
            ),
            Err(OpenBoundaryError::OutsideWorkspace)
        );
        assert_eq!(
            host.calls(),
            [HostCall::OpenPath(PathBuf::from("/work/tokyo/report.pdf"))]
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_real_host_runs_programs_and_reports_how_they_end() {
        let host = Host::system();
        let printed = host.run(&Invocation::new("sh", &["-c", "printf hello"]));
        assert_eq!(printed, Ok("hello".to_owned()));
        let failed = host.run(&Invocation::new("sh", &["-c", "echo no >&2; exit 3"]));
        assert_eq!(
            failed,
            Err(RunError::Failed {
                program: "sh".to_owned(),
                detail: "no".to_owned()
            })
        );
        let missing = host.run(&Invocation::new("archductor-no-such-program", &[]));
        assert!(matches!(missing, Err(RunError::NotFound { .. })));
        assert!(host.has_program("sh"));
    }

    #[cfg(unix)]
    #[test]
    fn the_real_host_resolves_symlinks_before_opening_inside_a_workspace() {
        use std::fs;
        use std::os::unix::fs as unix_fs;

        let base =
            std::env::temp_dir().join(format!("archductor-host-resolve-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let workspace = base.join("workspace");
        fs::create_dir_all(&workspace).unwrap();
        let target = workspace.join("inside.pdf");
        let linked = workspace.join("linked.pdf");
        fs::write(&target, b"pdf").unwrap();
        unix_fs::symlink(&target, &linked).unwrap();

        let host = Host::system();
        assert_eq!(
            host.path_inside(&workspace, &linked),
            Some(target.canonicalize().unwrap())
        );

        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_real_host_copies_the_checked_file_before_opening_it() {
        use std::fs;
        use std::os::unix::fs as unix_fs;

        let base =
            std::env::temp_dir().join(format!("archductor-host-copy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let workspace = base.join("workspace");
        fs::create_dir_all(&workspace).unwrap();
        let target = workspace.join("inside.pdf");
        let linked = workspace.join("linked.pdf");
        fs::write(&target, b"pdf").unwrap();
        unix_fs::symlink(&target, &linked).unwrap();

        let copy = super::copy_inside_to_temp(&workspace, &linked).unwrap();
        assert!(copy.path.starts_with(std::env::temp_dir()));
        assert_eq!(fs::read(&copy.path).unwrap(), b"pdf");
        fs::remove_file(&copy.path).unwrap();
        fs::remove_dir(copy.path.parent().unwrap()).unwrap();
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    fn private_copy() -> super::PrivateOpenCopy {
        let workspace = super::private_temp_directory().unwrap();
        let file = workspace.join("inside.pdf");
        std::fs::write(&file, b"pdf").unwrap();
        let copy = super::copy_inside_to_temp(&workspace, &file).unwrap();
        std::fs::remove_dir_all(workspace).unwrap();
        copy
    }

    #[cfg(unix)]
    #[test]
    fn the_temporary_copy_is_private() {
        use std::os::unix::fs::PermissionsExt;

        let copy = private_copy();
        let mode = std::fs::metadata(&copy.path).unwrap().permissions().mode();
        std::fs::remove_dir_all(copy.path.parent().unwrap()).unwrap();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_macos_host_detects_when_the_temporary_copy_was_swapped() {
        use std::fs;

        let copy = private_copy();
        assert!(super::same_open_file(&copy.file, &copy.path).unwrap());

        fs::remove_file(&copy.path).unwrap();
        fs::write(&copy.path, b"changed").unwrap();
        assert!(!super::same_open_file(&copy.file, &copy.path).unwrap());

        fs::remove_dir_all(copy.path.parent().unwrap()).unwrap();
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_refused_open_removes_the_temporary_copy_and_directory() {
        use std::fs;

        // Isolate TMPDIR without changing the environment of parallel tests.
        if std::env::var_os("RUNE_OPEN_CLEANUP_CHILD").is_some() {
            let workspace = std::env::temp_dir();
            let file = workspace.join("inside.pdf");
            fs::write(&file, b"pdf").unwrap();
            let result = Host::system().open_path_inside(&workspace, &file);
            assert!(matches!(result, Err(OpenBoundaryError::System(message))
                if message.contains("3-byte pdf")));
            fs::remove_file(file).unwrap();
            assert!(fs::read_dir(workspace).unwrap().next().is_none());
            return;
        }

        let directory = super::private_temp_directory().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg(std::thread::current().name().unwrap())
            .env("TMPDIR", &directory)
            .env("RUNE_OPEN_CLEANUP_CHILD", "1")
            .status()
            .unwrap();
        fs::remove_dir_all(directory).unwrap();
        assert!(status.success());
    }

    #[cfg(unix)]
    #[test]
    fn the_real_host_follows_symlinks_before_allowing_workspace_paths() {
        use std::fs;
        use std::os::unix::fs as unix_fs;

        let base =
            std::env::temp_dir().join(format!("archductor-host-boundary-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let workspace = base.join("workspace");
        let outside = base.join("outside");
        fs::create_dir_all(&workspace).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(workspace.join("inside.pdf"), b"pdf").unwrap();
        fs::write(outside.join("outside.pdf"), b"pdf").unwrap();
        unix_fs::symlink(outside.join("outside.pdf"), workspace.join("linked.pdf")).unwrap();

        let host = Host::system();
        assert_eq!(
            host.path_inside(&workspace, &workspace.join("inside.pdf")),
            Some(workspace.join("inside.pdf").canonicalize().unwrap())
        );
        assert_eq!(
            host.path_inside(&workspace, &workspace.join("linked.pdf")),
            None
        );

        fs::remove_dir_all(base).unwrap();
    }
}
