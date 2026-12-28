use std::path::PathBuf;
use std::process::Command;

pub fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

pub fn shell_program() -> PathBuf {
    #[cfg(windows)]
    {
        std::env::var_os("COMSPEC")
            .filter(|shell| !shell.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("cmd.exe"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("SHELL")
            .filter(|shell| !shell.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/bin/sh"))
    }
}

pub fn shell_command(script: &str) -> Command {
    let mut command = Command::new(shell_program());
    #[cfg(windows)]
    command.args(["/D", "/S", "/C", script]);
    #[cfg(not(windows))]
    command.args(["-c", script]);
    command
}

/// A process whose working directory sits inside some directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInDirectory {
    pub pid: u32,
    pub command: String,
}

/// Every process whose current working directory is `dir` or below it, except
/// this process and its ancestors (a shell that ran us from inside `dir` is not
/// something we should refuse on). Deleting a directory out from under a live
/// process is how a worktree "comes back": the process keeps running there and
/// recreates it on its next write.
///
/// Linux reads `/proc`; other platforms have no cheap equivalent and return an
/// empty list, so this check is best-effort outside Linux.
pub fn processes_with_cwd_under(dir: &std::path::Path) -> Vec<ProcessInDirectory> {
    #[cfg(target_os = "linux")]
    {
        let Ok(dir) = dir.canonicalize() else {
            return Vec::new();
        };
        let excluded = own_process_lineage();
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        let mut found = entries
            .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse::<u32>().ok())
            .filter(|pid| !excluded.contains(pid))
            .filter_map(|pid| {
                let cwd = std::fs::read_link(format!("/proc/{pid}/cwd")).ok()?;
                if !cwd.starts_with(&dir) {
                    return None;
                }
                let raw = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
                let command = String::from_utf8_lossy(&raw)
                    .split('\0')
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                let command: String = command.chars().take(120).collect();
                Some(ProcessInDirectory { pid, command })
            })
            .collect::<Vec<_>>();
        found.sort_by_key(|process| process.pid);
        found
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = dir;
        Vec::new()
    }
}

#[cfg(target_os = "linux")]
fn own_process_lineage() -> std::collections::HashSet<u32> {
    let mut lineage = std::collections::HashSet::new();
    let mut pid = std::process::id();
    while pid > 1 && lineage.insert(pid) {
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            break;
        };
        // `pid (comm) state ppid …`; comm may contain spaces or parens, so
        // parse from the last ')'.
        let Some(ppid) = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().nth(1))
            .and_then(|ppid| ppid.parse::<u32>().ok())
        else {
            break;
        };
        pid = ppid;
    }
    lineage
}

pub fn process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let filter = format!("PID eq {pid}");
        Command::new("tasklist.exe")
            .args(["/FI", &filter, "/FO", "CSV", "/NH"])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| {
                let stdout = String::from_utf8_lossy(&output.stdout);
                !stdout.contains("No tasks are running")
                    && stdout
                        .lines()
                        .any(|line| line.contains(&format!("\"{pid}\"")))
            })
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        // A signal-0 send in-process: forking `kill -0` cost ~10 ms per pid on
        // a loaded machine, and the attention sweep asks about every stopped
        // session on the board. EPERM (someone else's process) reads as not
        // signalable, exactly as `kill -0` exiting non-zero did. Pid 0 and
        // pids past `i32::MAX` mean a process group to kill(2), so those keep
        // going through the command to keep its exact answer.
        let signalable = match i32::try_from(pid)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
        {
            Some(target) => rustix::process::test_kill_process(target).is_ok(),
            None => Command::new("kill")
                .arg("-0")
                .arg(pid.to_string())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|status| status.success())
                .unwrap_or(false),
        };
        let pid = pid.to_string();
        if !signalable {
            return false;
        }

        Command::new("ps")
            .args(["-o", "stat=", "-p", &pid])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| {
                let stat = String::from_utf8_lossy(&output.stdout);
                !stat.trim_start().starts_with('Z')
            })
            .unwrap_or(true)
    }
}

/// When `pid`'s current process started, in clock ticks since boot
/// (`/proc/<pid>/stat` field 22).
///
/// The kernel hands a dead process's pid to the next one it starts, but never
/// its start time, so a recorded (pid, start time) pair names one process: a
/// live pid whose start time differs is a different process. On macOS it is in
/// microseconds since 1970, on Windows in steps of 100 nanoseconds since 1601.
/// `None` when the pid is gone or belongs to another user, and on Windows for
/// this process itself.
pub fn process_start_time(pid: u32) -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        stat_start_time(&std::fs::read(format!("/proc/{pid}/stat")).ok()?)
    }
    #[cfg(target_os = "macos")]
    {
        macos_start_time(pid)
    }
    #[cfg(windows)]
    {
        Some(WindowsTreeProcess::open(pid, 0).ok()?.created)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = pid;
        None
    }
}

/// Whether the process at `pid` was started with `name=value` in its
/// environment. `None` where that cannot be read, which includes processes of
/// other users and some of the system's own.
pub fn process_has_env(pid: u32, name: &str, value: &str) -> Option<bool> {
    let wanted = format!("{name}={value}");
    let has = |block: &[u8]| {
        block
            .split(|&byte| byte == 0)
            .any(|entry| entry == wanted.as_bytes())
    };
    #[cfg(target_os = "linux")]
    {
        Some(has(&std::fs::read(format!("/proc/{pid}/environ")).ok()?))
    }
    #[cfg(target_os = "macos")]
    {
        Some(has(macos_environment(&macos_arguments(pid)?)?))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (pid, has);
        None
    }
}

/// When `pid` started, in microseconds since 1970, from `proc_pidinfo`.
#[cfg(target_os = "macos")]
fn macos_start_time(pid: u32) -> Option<u64> {
    const PROC_PIDTBSDINFO: i32 = 3;
    /// `struct proc_bsdinfo`: 120 bytes of other fields, then the start in
    /// seconds and microseconds.
    #[repr(C)]
    struct BsdInfo {
        other: [u32; 30],
        start_seconds: u64,
        start_microseconds: u64,
    }
    unsafe extern "C" {
        fn proc_pidinfo(pid: i32, flavor: i32, arg: u64, buffer: *mut BsdInfo, size: i32) -> i32;
    }
    let mut info = BsdInfo {
        other: [0; 30],
        start_seconds: 0,
        start_microseconds: 0,
    };
    let size = std::mem::size_of::<BsdInfo>() as i32;
    // SAFETY: the buffer is valid for `size` bytes, and any bytes make a valid
    // `BsdInfo`.
    let read = unsafe {
        proc_pidinfo(
            i32::try_from(pid).ok()?,
            PROC_PIDTBSDINFO,
            0,
            &mut info,
            size,
        )
    };
    // The fourth field is the process id.
    (read == size && info.other[3] == pid)
        .then(|| info.start_seconds * 1_000_000 + info.start_microseconds)
}

/// When the computer was started, in seconds since 1970; only known on macOS.
pub fn booted_at() -> Option<i64> {
    #[cfg(target_os = "macos")]
    {
        const KERN_BOOTTIME: i32 = 21;
        // A `struct timeval`, which begins with the seconds.
        let time = macos_kernel_value(&mut [CTL_KERN, KERN_BOOTTIME], 16)?;
        Some(i64::from_ne_bytes(*time.first_chunk()?))
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// The arguments and environment of `pid` as the kernel keeps them.
#[cfg(target_os = "macos")]
fn macos_arguments(pid: u32) -> Option<Vec<u8>> {
    const KERN_PROCARGS2: i32 = 49;
    let pid = i32::try_from(pid).ok()?;
    // The most that a process can be started with.
    macos_kernel_value(&mut [CTL_KERN, KERN_PROCARGS2, pid], 1 << 20)
}

#[cfg(target_os = "macos")]
const CTL_KERN: i32 = 1;

/// What the kernel answers to `name`, up to `size` bytes.
#[cfg(target_os = "macos")]
fn macos_kernel_value(name: &mut [i32], size: usize) -> Option<Vec<u8>> {
    unsafe extern "C" {
        fn sysctl(
            name: *mut i32,
            name_len: u32,
            old: *mut u8,
            old_len: *mut usize,
            new: *mut u8,
            new_len: usize,
        ) -> i32;
    }
    let mut buffer = vec![0u8; size];
    let mut length = size;
    let parts = u32::try_from(name.len()).ok()?;
    // SAFETY: `name` holds `parts` numbers and `buffer` holds `length` bytes.
    let failed = unsafe {
        sysctl(
            name.as_mut_ptr(),
            parts,
            buffer.as_mut_ptr(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    buffer.truncate(length);
    (failed == 0).then_some(buffer)
}

/// The part of [`macos_arguments`] behind the arguments: their number comes
/// first, then the program's path and padding, then each of them.
#[cfg(any(target_os = "macos", test))]
fn macos_environment(block: &[u8]) -> Option<&[u8]> {
    let (count, rest) = block.split_first_chunk::<4>()?;
    let path_end = rest.iter().position(|&byte| byte == 0)?;
    let mut rest = &rest[path_end..];
    rest = &rest[rest.iter().position(|&byte| byte != 0)?..];
    for _ in 0..u32::from_ne_bytes(*count) {
        rest = &rest[rest.iter().position(|&byte| byte == 0)? + 1..];
    }
    // Left out altogether for a process that may not be looked into.
    (!rest.is_empty()).then_some(rest)
}

/// Field 22 (starttime) of a `/proc/<pid>/stat` line.
///
/// Field 2 is `(comm)`, the process name exactly as the kernel holds it: it can
/// contain spaces, newlines and `)`, and need not be UTF-8 (a file name that
/// isn't, or a multibyte name cut at the kernel's 15-byte limit). So the line
/// is read as bytes, comm is skipped by finding the last `)`, and only the
/// numeric fields after it are read as text. The first of those is field 3,
/// so field 22 is the 20th.
#[cfg(any(target_os = "linux", test))]
fn stat_start_time(stat: &[u8]) -> Option<u64> {
    let comm_end = stat.iter().rposition(|&byte| byte == b')')?;
    std::str::from_utf8(&stat[comm_end + 1..])
        .ok()?
        .split_ascii_whitespace()
        .nth(19)?
        .parse()
        .ok()
}

#[cfg(unix)]
pub fn configure_new_process_group(command: &mut Command) {
    use std::os::unix::process::CommandExt;

    command.process_group(0);
}

#[cfg(not(unix))]
pub fn configure_new_process_group(_command: &mut Command) {}

/// Send `signal` (e.g. `"-TERM"`) to the process group led by `pid`.
///
/// The `--` matters: procps-ng 4.0.4 (Ubuntu 24.04) reads `kill -TERM -1234`
/// as options, exits 0, and signals nothing, so every group stop silently
/// fell through to killing the leader alone and left the rest of its group —
/// an agent's tool shells — running. pid 0 and 1 are refused outright:
/// `kill -- -0` is our own group and `-1` is every process we may signal.
#[cfg(unix)]
pub fn signal_process_group(pid: u32, signal: &str) -> std::io::Result<bool> {
    if pid <= 1 {
        return Ok(false);
    }
    Command::new("kill")
        .arg(signal)
        .arg("--")
        .arg(format!("-{pid}"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
}

#[cfg(unix)]
/// Sends SIGINT to the process group rooted at `pid`.
pub fn interrupt_process_group(pid: u32) -> std::io::Result<bool> {
    signal_process_group(pid, "-INT")
}

#[cfg(windows)]
/// Best-effort interruption for a Windows process tree.
///
/// Archductor does not currently attach managed providers to a Windows console
/// control group that can receive CTRL_C_EVENT, so this falls back to the same
/// non-forced tree termination used elsewhere.
pub fn interrupt_process_group(pid: u32) -> std::io::Result<bool> {
    terminate_process_tree(pid, false)
}

#[cfg(not(any(unix, windows)))]
/// Best-effort interruption for platforms without process-group support.
pub fn interrupt_process_group(_pid: u32) -> std::io::Result<bool> {
    Ok(false)
}

#[cfg(unix)]
pub fn terminate_process_group(pid: u32, force: bool) -> std::io::Result<bool> {
    signal_process_group(pid, if force { "-KILL" } else { "-TERM" })
}

#[cfg(windows)]
pub fn terminate_process_group(pid: u32, force: bool) -> std::io::Result<bool> {
    terminate_process_tree(pid, force)
}

#[cfg(not(any(unix, windows)))]
pub fn terminate_process_group(_pid: u32, _force: bool) -> std::io::Result<bool> {
    Ok(false)
}

#[cfg(windows)]
pub fn terminate_process_tree(pid: u32, force: bool) -> std::io::Result<bool> {
    let mut command = Command::new("taskkill.exe");
    command.args(["/PID", &pid.to_string(), "/T"]);
    if force {
        command.arg("/F");
    }
    command.status().map(|status| status.success())
}

/// What a process-tree kill did: enough to log, and to tell the person who
/// asked whether anything survived it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TreeKillReport {
    /// Processes successfully signalled, root first when possible.
    pub signalled: Vec<u32>,
    /// Known survivors, plus the root when completion could not be verified.
    pub survivors: Vec<u32>,
    /// Forceful termination was used.
    pub forced: bool,
}

/// `ps -axo pid=,ppid=` output as (pid, ppid) pairs. Unreadable lines are
/// skipped, never guessed at.
fn parse_parent_table(text: &str) -> Vec<(u32, u32)> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let ppid = fields.next()?.parse().ok()?;
            Some((pid, ppid))
        })
        .collect()
}

/// Every descendant of `root` in `table`, parents before their children.
fn descendants_in(root: u32, table: &[(u32, u32)]) -> Vec<u32> {
    let mut found = Vec::new();
    let mut frontier = vec![root];
    while let Some(parent) = frontier.pop() {
        for &(pid, ppid) in table {
            // `pid != root` guards a table that (wrongly) loops back.
            if ppid == parent && pid != root && !found.contains(&pid) {
                found.push(pid);
                frontier.push(pid);
            }
        }
    }
    found
}

/// Every live descendant of `root`, found through the parent links.
///
/// A process group is not enough: Claude Code starts each Bash tool in a
/// process group of its own, so signalling the agent's group leaves every
/// tool shell (and whatever it started) running once the agent is gone.
#[cfg(unix)]
pub fn descendant_pids(root: u32) -> Vec<u32> {
    let Ok(output) = Command::new("ps")
        .args(["-axo", "pid=,ppid="])
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    descendants_in(
        root,
        &parse_parent_table(&String::from_utf8_lossy(&output.stdout)),
    )
}

#[cfg(unix)]
#[derive(Clone, Debug)]
struct TreeProcess {
    pid: u32,
    ppid: u32,
    /// Not on Linux: `ps` works it out from the time of day there, so it moves
    /// by a second or more when the clock is corrected, for a process that is
    /// still the same.
    #[cfg(not(target_os = "linux"))]
    started: String,
    state: String,
    /// When the kernel started it, in ticks since boot. Never changes.
    #[cfg(target_os = "linux")]
    start_ticks: Option<u64>,
    /// Ticks since boot when the table it was found in had been read.
    #[cfg(target_os = "linux")]
    listed_ticks: u64,
}

/// The time since boot in the ticks of `/proc/<pid>/stat`, rounded down as the
/// kernel does. Asked of the kernel, not read from `/proc/uptime`: in an LXC
/// container that file is commonly replaced and says how old the container is.
#[cfg(target_os = "linux")]
fn ticks_since_boot() -> u64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
    ticks_of(
        now.tv_sec as u64,
        now.tv_nsec as u64,
        rustix::param::clock_ticks_per_second(),
    )
}

#[cfg(any(target_os = "linux", all(test, unix)))]
fn ticks_of(seconds: u64, nanoseconds: u64, ticks_per_second: u64) -> u64 {
    seconds * ticks_per_second + nanoseconds * ticks_per_second / 1_000_000_000
}

#[cfg(unix)]
fn tree_process_table() -> Result<Vec<TreeProcess>, String> {
    let output = Command::new("ps")
        .args(["-axo", "pid=,ppid=,lstart=,stat="])
        .stderr(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("cannot discover processes: {error}"))?;
    if !output.status.success() {
        return Err(format!("process discovery failed: {}", output.status));
    }
    #[cfg(target_os = "linux")]
    let listed_ticks = ticks_since_boot();
    let text = std::str::from_utf8(&output.stdout)
        .map_err(|error| format!("invalid process table: {error}"))?;
    let mut table = Vec::new();
    for line in text.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.len() != 8 {
            return Err("invalid process table row".into());
        }
        table.push(TreeProcess {
            pid: fields[0].parse().map_err(|_| "invalid process id")?,
            ppid: fields[1].parse().map_err(|_| "invalid parent process id")?,
            #[cfg(not(target_os = "linux"))]
            started: fields[2..7].join(" "),
            state: fields[7].to_owned(),
            #[cfg(target_os = "linux")]
            start_ticks: None,
            #[cfg(target_os = "linux")]
            listed_ticks,
        });
    }
    if !table
        .iter()
        .any(|process| process.pid == std::process::id())
    {
        return Err("process table does not contain this process".into());
    }
    Ok(table)
}

#[cfg(any(target_os = "linux", all(test, unix)))]
fn linux_tree_start_time(pid: u32, stat: std::io::Result<Vec<u8>>) -> Result<Option<u64>, String> {
    match stat {
        Ok(stat) => stat_start_time(&stat)
            .map(Some)
            .ok_or_else(|| format!("cannot read identity of process {pid}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let pid = i32::try_from(pid)
                .ok()
                .filter(|pid| *pid > 1)
                .ok_or_else(|| format!("invalid process id {pid}"))?;
            unsafe extern "C" {
                fn kill(pid: i32, signal: i32) -> i32;
            }
            if unsafe { kill(pid, 0) } == 0 {
                return Err(format!("cannot verify identity of process {pid}"));
            }
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(rustix::io::Errno::SRCH.raw_os_error()) {
                Ok(None)
            } else {
                Err(format!("cannot verify process {pid}: {error}"))
            }
        }
        Err(error) => Err(format!("cannot read identity of process {pid}: {error}")),
    }
}

#[cfg(unix)]
fn capture_tree_process(process: TreeProcess) -> Result<TreeProcess, String> {
    #[cfg(target_os = "linux")]
    {
        let mut process = process;
        process.start_ticks = linux_tree_start_time(
            process.pid,
            std::fs::read(format!("/proc/{}/stat", process.pid)),
        )?;
        // Started after the table was read: its number was given out again.
        if process.start_ticks > Some(process.listed_ticks) {
            return Err(format!("process {} identity changed", process.pid));
        }
        Ok(process)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(process)
    }
}

#[cfg(unix)]
fn tree_process_alive(process: &TreeProcess, table: &[TreeProcess]) -> Result<bool, String> {
    let Some(current) = table.iter().find(|current| current.pid == process.pid) else {
        return Ok(false);
    };
    #[cfg(not(target_os = "linux"))]
    if current.started != process.started {
        return Err(format!("process {} identity changed", process.pid));
    }
    #[cfg(target_os = "linux")]
    {
        if process.start_ticks.is_none() {
            return Err(format!("process {} identity changed", process.pid));
        }
        let Some(start_ticks) = linux_tree_start_time(
            process.pid,
            std::fs::read(format!("/proc/{}/stat", process.pid)),
        )?
        else {
            return Ok(false);
        };
        if Some(start_ticks) != process.start_ticks {
            return Err(format!("process {} identity changed", process.pid));
        }
    }
    Ok(!current.state.starts_with('Z'))
}

#[cfg(unix)]
fn signal_tree_process(process: &TreeProcess, signal: &str) -> Result<bool, String> {
    if process.pid <= 1 || process.pid == std::process::id() {
        return Err(format!("refusing to signal process {}", process.pid));
    }
    if !tree_process_alive(process, &tree_process_table()?)? {
        return Ok(false);
    }
    let status = Command::new("kill")
        .arg(signal)
        .arg("--")
        .arg(process.pid.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|error| format!("cannot signal process {}: {error}", process.pid))?;
    if status.success() {
        return Ok(true);
    }
    if tree_process_alive(process, &tree_process_table()?)? {
        return Err(format!("cannot signal process {}: {status}", process.pid));
    }
    Ok(false)
}

#[cfg(unix)]
fn wait_for_tree(
    processes: &[TreeProcess],
    timeout: std::time::Duration,
) -> Result<Vec<TreeProcess>, String> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let table = tree_process_table()?;
        let mut alive = Vec::new();
        for process in processes {
            if tree_process_alive(process, &table)? {
                alive.push(process.clone());
            }
        }
        if alive.is_empty() || std::time::Instant::now() >= deadline {
            return Ok(alive);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// [`kill_process_tree_if`] for a `root` the caller holds itself.
pub fn kill_process_tree(root: u32, grace: std::time::Duration) -> TreeKillReport {
    kill_process_tree_if(root, grace, &|| true)
}

/// Stop `root` and its discovered descendants, if `sure` says so once they are
/// known. From there on each is followed by its identity, which is checked
/// before each signal. Fail closed if discovery or verification fails.
///
/// The tree is read before anything is signalled: once `root` dies its
/// children are reparented and can no longer be found from it. A zombie counts
/// as gone, so an unreaped `root` does not read as a survivor; the caller still
/// has to reap it.
#[cfg(unix)]
pub fn kill_process_tree_if(
    root: u32,
    grace: std::time::Duration,
    sure: &dyn Fn() -> bool,
) -> TreeKillReport {
    let mut report = TreeKillReport::default();
    let result = (|| -> Result<(), String> {
        if root <= 1 || root == std::process::id() {
            return Err(format!("refusing to signal process tree {root}"));
        }
        let table = tree_process_table()?;
        // A root that is already gone was never signalled here, so there is
        // no identity to have mistaken: the tree has nothing left to stop.
        // Its orphans were reparented on exit and are unreachable from `root`
        // either way.
        if !table.iter().any(|process| process.pid == root) {
            return Ok(());
        }
        let links: Vec<_> = table
            .iter()
            .map(|process| (process.pid, process.ppid))
            .collect();
        let mut pids = vec![root];
        pids.extend(descendants_in(root, &links));
        if pids.contains(&std::process::id()) {
            return Err("process tree contains this process".into());
        }
        let mut processes = Vec::new();
        for pid in pids {
            let process = table
                .iter()
                .find(|process| process.pid == pid)
                .ok_or_else(|| format!("process {pid} not found during discovery"))?;
            processes.push(capture_tree_process(process.clone())?);
        }
        if !sure() {
            return Err(format!("process {root} is not the one to stop"));
        }
        for process in &processes {
            if signal_tree_process(process, "-TERM")? {
                report.signalled.push(process.pid);
            }
        }
        let mut alive = wait_for_tree(&processes, grace)?;
        if !alive.is_empty() {
            let table = tree_process_table()?;
            let links: Vec<_> = table
                .iter()
                .map(|process| (process.pid, process.ppid))
                .collect();
            for process in alive.clone() {
                if !tree_process_alive(&process, &table)? {
                    continue;
                }
                for pid in descendants_in(process.pid, &links) {
                    if pid == std::process::id() {
                        return Err("process tree contains this process".into());
                    }
                    if let Some(known) = processes.iter().find(|process| process.pid == pid) {
                        tree_process_alive(known, &table)?;
                    } else {
                        let child = table
                            .iter()
                            .find(|process| process.pid == pid)
                            .ok_or_else(|| format!("process {pid} not found during discovery"))?;
                        let child = capture_tree_process(child.clone())?;
                        processes.push(child.clone());
                        alive.push(child);
                    }
                }
            }
            for process in &alive {
                if signal_tree_process(process, "-KILL")? {
                    report.forced = true;
                    if !report.signalled.contains(&process.pid) {
                        report.signalled.push(process.pid);
                    }
                }
            }
            alive = wait_for_tree(&alive, std::time::Duration::from_millis(500))?;
        }
        report.survivors = alive.iter().map(|process| process.pid).collect();
        Ok(())
    })();
    if let Err(error) = result {
        tracing::warn!(root, %error, "process tree termination incomplete");
        if !report.survivors.contains(&root) {
            report.survivors.push(root);
        }
    }
    report
}

#[cfg(windows)]
struct WindowsTreeProcess {
    pid: u32,
    ppid: u32,
    created: u64,
    handle: std::os::windows::io::OwnedHandle,
}

#[cfg(windows)]
fn windows_process_table() -> Result<Vec<(u32, u32)>, String> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(format!(
            "cannot discover processes: {}",
            std::io::Error::last_os_error()
        ));
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) } == 0 {
        return Err(format!(
            "cannot enumerate processes: {}",
            std::io::Error::last_os_error()
        ));
    }
    let mut table = Vec::new();
    loop {
        table.push((entry.th32ProcessID, entry.th32ParentProcessID));
        if unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) } == 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_NO_MORE_FILES as i32) {
                return Err(format!("cannot enumerate processes: {error}"));
            }
            break;
        }
    }
    if !table.iter().any(|(pid, _)| *pid == std::process::id()) {
        return Err("process table does not contain this process".into());
    }
    Ok(table)
}

#[cfg(windows)]
impl WindowsTreeProcess {
    fn open(pid: u32, ppid: u32) -> Result<Self, String> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE,
        };

        if pid <= 1 || pid == std::process::id() {
            return Err(format!("refusing to signal process {pid}"));
        }
        let raw = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
                0,
                pid,
            )
        };
        if raw.is_null() {
            return Err(format!(
                "cannot open process {pid}: {}",
                std::io::Error::last_os_error()
            ));
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if unsafe {
            GetProcessTimes(
                handle.as_raw_handle(),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )
        } == 0
        {
            return Err(format!(
                "cannot identify process {pid}: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(Self {
            pid,
            ppid,
            created: (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime),
            handle,
        })
    }

    fn alive(&self) -> Result<bool, String> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows_sys::Win32::System::Threading::WaitForSingleObject;

        match unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 => Ok(false),
            WAIT_TIMEOUT => Ok(true),
            _ => Err(format!(
                "cannot verify process {}: {}",
                self.pid,
                std::io::Error::last_os_error()
            )),
        }
    }

    fn terminate(&self) -> Result<bool, String> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Threading::TerminateProcess;

        if !self.alive()? {
            return Ok(false);
        }
        if unsafe { TerminateProcess(self.handle.as_raw_handle(), 1) } != 0 {
            return Ok(true);
        }
        let error = std::io::Error::last_os_error();
        if self.alive()? {
            return Err(format!("cannot terminate process {}: {error}", self.pid));
        }
        Ok(false)
    }
}

/// Whether an already-captured process should be dropped from the tree
/// because it has genuinely exited, or an error if it changed identity.
///
/// `process` holds an open handle from when it was first captured, so
/// `WAIT_OBJECT_0` on that handle is authoritative proof *that specific*
/// process exited: the pid cannot have been recycled underneath it. A tool
/// finishing normally between discovery passes must read as "gone", not as
/// the identity change the remaining checks exist to catch — mirrors the
/// `NotFound` -> `Ok(None)` treatment `linux_tree_start_time` gives an
/// `ESRCH`-confirmed exit.
#[cfg(windows)]
fn windows_tree_process_gone(
    process: &WindowsTreeProcess,
    root: u32,
    pids: &[u32],
    table: &[(u32, u32)],
) -> Result<bool, String> {
    if !process.alive()? {
        return Ok(true);
    }
    if !pids.contains(&process.pid) {
        return Err(format!("process {} changed during discovery", process.pid));
    }
    if process.pid != root && !table.contains(&(process.pid, process.ppid)) {
        return Err(format!(
            "process {} parent changed during discovery",
            process.pid
        ));
    }
    Ok(false)
}

#[cfg(all(windows, test))]
thread_local! {
    /// Test-only seam: lets a test deterministically land a process exit
    /// inside the exact window `windows_capture_tree` cannot otherwise be
    /// made to race on purpose (a handle-confirmed exit landing between
    /// this pass's table snapshot and the liveness check a few lines
    /// later). Invoked once per discovery pass, after `pids` is built for
    /// that pass, with the zero-based pass index and a snapshot of
    /// `pids`. No-op in every non-test build; absent entirely from the
    /// compiled artifact outside `cfg(test)`.
    static WINDOWS_CAPTURE_TREE_PASS_HOOK: std::cell::RefCell<Option<Box<dyn FnMut(usize, &[u32])>>> =
        std::cell::RefCell::new(None);
}

#[cfg(all(windows, test))]
fn set_windows_capture_tree_pass_hook(hook: impl FnMut(usize, &[u32]) + 'static) {
    WINDOWS_CAPTURE_TREE_PASS_HOOK.with(|cell| *cell.borrow_mut() = Some(Box::new(hook)));
}

#[cfg(all(windows, test))]
fn clear_windows_capture_tree_pass_hook() {
    WINDOWS_CAPTURE_TREE_PASS_HOOK.with(|cell| *cell.borrow_mut() = None);
}

#[cfg(all(windows, test))]
fn invoke_windows_capture_tree_pass_hook(pass: usize, pids: &[u32]) {
    WINDOWS_CAPTURE_TREE_PASS_HOOK.with(|cell| {
        if let Some(hook) = cell.borrow_mut().as_mut() {
            hook(pass, pids);
        }
    });
}

#[cfg(all(windows, not(test)))]
#[inline(always)]
fn invoke_windows_capture_tree_pass_hook(_pass: usize, _pids: &[u32]) {}

#[cfg(all(windows, test))]
thread_local! {
    /// Test-only seam: records every pid `windows_capture_tree`'s re-add
    /// loop actually hands to `WindowsTreeProcess::open`. This is the
    /// direct, OS-independent signal for criterion 1 ("a pid confirmed
    /// exited during the pass is never re-opened in the re-add loop") --
    /// whether the real `OpenProcess` call on an exited-but-not-yet-
    /// recycled pid succeeds or fails is an OS scheduling detail outside
    /// anyone's control from a test; whether the pid is attempted at all
    /// is exactly what the one-line fix in this pass changes. No-op in
    /// every non-test build; absent entirely from the compiled artifact
    /// outside `cfg(test)`.
    static WINDOWS_CAPTURE_TREE_REOPEN_HOOK: std::cell::RefCell<Option<Box<dyn FnMut(u32)>>> =
        std::cell::RefCell::new(None);
}

#[cfg(all(windows, test))]
fn set_windows_capture_tree_reopen_hook(hook: impl FnMut(u32) + 'static) {
    WINDOWS_CAPTURE_TREE_REOPEN_HOOK.with(|cell| *cell.borrow_mut() = Some(Box::new(hook)));
}

#[cfg(all(windows, test))]
fn clear_windows_capture_tree_reopen_hook() {
    WINDOWS_CAPTURE_TREE_REOPEN_HOOK.with(|cell| *cell.borrow_mut() = None);
}

#[cfg(all(windows, test))]
fn invoke_windows_capture_tree_reopen_hook(pid: u32) {
    WINDOWS_CAPTURE_TREE_REOPEN_HOOK.with(|cell| {
        if let Some(hook) = cell.borrow_mut().as_mut() {
            hook(pid);
        }
    });
}

#[cfg(all(windows, not(test)))]
#[inline(always)]
fn invoke_windows_capture_tree_reopen_hook(_pid: u32) {}

#[cfg(windows)]
fn windows_capture_tree(root: u32) -> Result<Vec<WindowsTreeProcess>, String> {
    if root <= 1 || root == std::process::id() {
        return Err(format!("refusing to signal process tree {root}"));
    }
    let mut processes: Vec<WindowsTreeProcess> = Vec::new();
    for pass in 0..4 {
        let table = windows_process_table()?;
        if !table.iter().any(|(pid, _)| *pid == root) {
            return Err(format!("process {root} not found during discovery"));
        }
        let mut pids = vec![root];
        pids.extend(descendants_in(root, &table));
        if pids.contains(&std::process::id()) {
            return Err("process tree contains this process".into());
        }
        invoke_windows_capture_tree_pass_hook(pass, &pids);
        let mut gone = Vec::new();
        for process in &processes {
            if windows_tree_process_gone(process, root, &pids, &table)? {
                gone.push(process.pid);
            }
        }
        processes.retain(|process| !gone.contains(&process.pid));
        // `root` itself has no exemption in `windows_tree_process_gone`'s
        // handle-liveness check (only the parent-table check a few lines
        // below it has a `pid != root` guard), so root's own captured
        // handle can land it in `gone` here. Fail closed immediately
        // rather than letting the loop run another pass looking for it:
        // every other identity check in this function trusts `pid == root`
        // unconditionally (see the `!added && !dropped` walk below, which
        // explicitly skips verifying root's own identity), so a later pass
        // that re-discovers `root`'s pid would adopt whatever process now
        // holds it -- including an unrelated process the OS recycled that
        // exact pid to in the meantime -- with no check that it is the
        // same process, and go on to terminate it. Erroring here instead
        // keeps that recycled-pid window at zero: once root is confirmed
        // gone, nothing past this point ever looks its pid up again.
        if gone.contains(&root) {
            return Err(format!("process {root} exited during discovery"));
        }
        // A pass that drops a confirmed-gone pid must not be allowed to
        // converge on this same pass's now-stale `table`/`pids` snapshot:
        // that snapshot cannot see a pid getting recycled, in this same
        // window, by a new live process (the dropped pid would never be
        // captured again — it is skipped below on pid equality, and the
        // stale table has no later record of its replacement). `dropped`
        // forces one more pass with a fresh `windows_process_table()` so
        // the replacement is re-verified instead of silently going
        // uncaptured. The existing 4-pass cap bounds how long a
        // steadily-dropping tree can keep forcing extra passes; exhausting
        // it is itself fail-closed via the `Err` below. (Root landing in
        // `gone` is handled above, before reaching this point, precisely
        // so it cannot also go through this forced-extra-pass path.)
        let dropped = !gone.is_empty();
        let mut added = false;
        for pid in pids {
            // A pid confirmed exited via its own held handle earlier in
            // THIS pass was just dropped out of `processes` above (and
            // its only handle closed with it). It is still present in
            // `pids` because that snapshot was taken before the exit was
            // observed. Re-opening it here would be reviving a process we
            // just concluded had exited — on a released pid this fails
            // and aborts discovery via `?` before any `terminate()` runs,
            // which is exactly the forbidden outcome this function exists
            // to avoid. Skip it: `dropped` (above) keeps this pass from
            // converging on it. A *live* descendant of the exited process
            // is not silently abandoned either — but not because it is
            // re-added. It stays in `processes` with its captured `ppid` still
            // pointing at the dropped parent, but the Err does not come
            // from the `!added && !dropped` walk below: `dropped` is true
            // on this pass, so the pass cannot converge, and the NEXT
            // pass's fresh table no longer lists the dropped parent, so
            // the descendant is no longer in that pass's `pids` and
            // `windows_tree_process_gone`'s membership check returns
            // Err("process {pid} changed during discovery") (or
            // "... parent changed ..." if the OS re-parented it).
            // `kill_process_tree`'s error arm turns either into
            // survivors = [root]. That is the same route and the same
            // error base took, so nothing observable regresses here.
            if gone.contains(&pid) {
                continue;
            }
            if !processes.iter().any(|process| process.pid == pid) {
                let ppid = table
                    .iter()
                    .find(|(candidate, _)| *candidate == pid)
                    .map(|(_, ppid)| *ppid)
                    .ok_or_else(|| format!("process {pid} not found during discovery"))?;
                invoke_windows_capture_tree_reopen_hook(pid);
                processes.push(WindowsTreeProcess::open(pid, ppid)?);
                added = true;
            }
        }
        if !added && !dropped {
            for process in &processes {
                if process.pid == root {
                    continue;
                }
                let parent = processes
                    .iter()
                    .find(|parent| parent.pid == process.ppid)
                    .ok_or_else(|| format!("cannot verify parent of process {}", process.pid))?;
                if process.created <= parent.created {
                    return Err(format!(
                        "cannot verify parent identity of process {}",
                        process.pid
                    ));
                }
            }
            return Ok(processes);
        }
    }
    Err("process tree did not stabilize during discovery".into())
}

#[cfg(windows)]
pub fn kill_process_tree_if(
    root: u32,
    grace: std::time::Duration,
    sure: &dyn Fn() -> bool,
) -> TreeKillReport {
    let mut report = TreeKillReport::default();
    let result = (|| -> Result<(), String> {
        let processes = windows_capture_tree(root)?;
        if !sure() {
            return Err(format!("process {root} is not the one to stop"));
        }
        for process in &processes {
            if process.terminate()? {
                report.signalled.push(process.pid);
                report.forced = true;
            }
        }
        let deadline = std::time::Instant::now() + grace.max(std::time::Duration::from_millis(500));
        loop {
            let mut alive = Vec::new();
            for process in &processes {
                if process.alive()? {
                    alive.push(process.pid);
                }
            }
            if alive.is_empty() || std::time::Instant::now() >= deadline {
                report.survivors = alive;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let table = windows_process_table()?;
        for process in &processes {
            for pid in descendants_in(process.pid, &table) {
                let known = processes
                    .iter()
                    .find(|known| known.pid == pid)
                    .ok_or_else(|| {
                        format!("unverified descendant {pid} appeared during termination")
                    })?;
                if !known.alive()? {
                    return Err(format!("process {pid} identity changed during termination"));
                }
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        tracing::warn!(root, %error, "process tree termination incomplete");
        if !report.survivors.contains(&root) {
            report.survivors.push(root);
        }
    }
    report
}

#[cfg(not(any(unix, windows)))]
pub fn kill_process_tree_if(
    root: u32,
    _grace: std::time::Duration,
    _sure: &dyn Fn() -> bool,
) -> TreeKillReport {
    TreeKillReport {
        signalled: Vec::new(),
        survivors: vec![root],
        forced: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn windows_tree_fixture() {
        use std::io::Read;
        let role = std::env::var("ARCHDUCTOR_WINDOWS_TREE_ROLE").unwrap();
        let directory = PathBuf::from(std::env::var_os("ARCHDUCTOR_WINDOWS_TREE_DIR").unwrap());
        if role == "root" || role == "root_guard" {
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "platform::tests::windows_tree_fixture",
                    "--ignored",
                ])
                .env(
                    "ARCHDUCTOR_WINDOWS_TREE_ROLE",
                    if role == "root_guard" {
                        "child_guard"
                    } else {
                        "child"
                    },
                )
                .env(
                    "ARCHDUCTOR_WINDOWS_TREE_PARENT",
                    std::process::id().to_string(),
                )
                .stdin(std::process::Stdio::inherit())
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            std::fs::write(directory.join("child"), child.id().to_string()).unwrap();
            let _ = std::io::stdin().read_to_end(&mut Vec::new());
            assert!(child.wait().unwrap().success());
        } else if role == "child_guard" {
            let parent = std::env::var("ARCHDUCTOR_WINDOWS_TREE_PARENT")
                .unwrap()
                .parse()
                .unwrap();
            let report = kill_process_tree(parent, std::time::Duration::ZERO);
            assert!(report.signalled.is_empty());
            assert!(report.survivors.contains(&parent));
            std::fs::write(directory.join("ready"), "ready").unwrap();
        } else {
            std::fs::write(directory.join("ready"), "ready").unwrap();
            let _ = std::io::stdin().read_to_end(&mut Vec::new());
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_tree_kill_stops_disposable_root_and_child() {
        use std::time::{Duration, Instant};
        let directory = tempfile::tempdir().unwrap();
        let mut root = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "platform::tests::windows_tree_fixture",
                "--ignored",
            ])
            .env("ARCHDUCTOR_WINDOWS_TREE_ROLE", "root")
            .env("ARCHDUCTOR_WINDOWS_TREE_DIR", directory.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let child = loop {
            if directory.path().join("ready").exists() {
                if let Ok(pid) = std::fs::read_to_string(directory.path().join("child")) {
                    if let Ok(pid) = pid.parse::<u32>() {
                        break pid;
                    }
                }
            }
            assert!(Instant::now() < deadline, "fixture did not become ready");
            std::thread::sleep(Duration::from_millis(20));
        };
        let root_pid = root.id();
        let report = kill_process_tree(root_pid, Duration::from_secs(2));
        drop(root.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(2);
        while root.try_wait().unwrap().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        if root.try_wait().unwrap().is_none() {
            let _ = root.kill();
        }
        let _ = root.wait();
        assert!(report.signalled.contains(&root_pid), "{report:?}");
        assert!(report.signalled.contains(&child), "{report:?}");
        assert!(report.survivors.is_empty(), "{report:?}");
        assert!(report.forced);
    }

    #[cfg(windows)]
    #[test]
    fn windows_tree_kill_refuses_itself() {
        let root = std::process::id();
        let report = kill_process_tree(root, std::time::Duration::ZERO);
        assert!(report.signalled.is_empty());
        assert!(report.survivors.contains(&root));
    }

    #[cfg(windows)]
    #[test]
    fn windows_tree_kill_refuses_an_ancestor_of_itself() {
        use std::time::{Duration, Instant};
        let directory = tempfile::tempdir().unwrap();
        let mut root = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "platform::tests::windows_tree_fixture",
                "--ignored",
            ])
            .env("ARCHDUCTOR_WINDOWS_TREE_ROLE", "root_guard")
            .env("ARCHDUCTOR_WINDOWS_TREE_DIR", directory.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !directory.path().join("ready").exists() && Instant::now() < deadline {
            if root.try_wait().unwrap().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let ready = directory.path().join("ready").exists();
        drop(root.stdin.take());
        let status = root.wait().unwrap();
        assert!(ready, "ancestor guard fixture did not finish");
        assert!(status.success(), "disposable ancestor failed: {status}");
    }

    #[cfg(windows)]
    #[test]
    fn windows_terminated_handle_is_not_signalled_again() {
        let directory = tempfile::tempdir().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "platform::tests::windows_tree_fixture",
                "--ignored",
            ])
            .env("ARCHDUCTOR_WINDOWS_TREE_ROLE", "child")
            .env("ARCHDUCTOR_WINDOWS_TREE_DIR", directory.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let process = WindowsTreeProcess::open(child.id(), std::process::id()).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(!process.alive().unwrap());
        assert!(!process.terminate().unwrap());
    }

    // Greptile 10:47Z P1 / qa B1: a captured tool that exits normally during
    // discovery must be dropped from the tree, not read as an identity
    // change that aborts the whole stop before anything is terminated. This
    // is the Windows half of the Linux fix in `daa6027d`
    // (`linux_tree_start_time` maps `NotFound` -> `Ok(None)` after an ESRCH
    // confirmation).
    #[cfg(windows)]
    #[test]
    fn windows_capture_tree_drops_a_tool_that_exited_during_discovery() {
        let directory = tempfile::tempdir().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "platform::tests::windows_tree_fixture",
                "--ignored",
            ])
            .env("ARCHDUCTOR_WINDOWS_TREE_ROLE", "child")
            .env("ARCHDUCTOR_WINDOWS_TREE_DIR", directory.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let process = WindowsTreeProcess::open(child.id(), std::process::id()).unwrap();
        // The tool finishes normally, same as a short-lived Bash command
        // completing mid-discovery.
        child.kill().unwrap();
        child.wait().unwrap();
        let root = std::process::id();
        // Confirmed exited via its own held handle: must read as "gone", not
        // as a membership/identity change, regardless of whether a fresh
        // discovery pass's pids/table even mention it any more.
        assert_eq!(
            windows_tree_process_gone(&process, root, &[], &[]),
            Ok(true),
            "a normally-exited tool must be dropped, not treated as an error"
        );
    }

    // The flip side of the fix above: a captured process that is still
    // alive but has genuinely left the discovered tree (reparented out, or
    // some other membership change) must still fail closed.
    #[cfg(windows)]
    #[test]
    fn windows_capture_tree_still_fails_closed_on_a_real_identity_change() {
        let directory = tempfile::tempdir().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "platform::tests::windows_tree_fixture",
                "--ignored",
            ])
            .env("ARCHDUCTOR_WINDOWS_TREE_ROLE", "child")
            .env("ARCHDUCTOR_WINDOWS_TREE_DIR", directory.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let process = WindowsTreeProcess::open(child.id(), std::process::id()).unwrap();
        let root = std::process::id();
        // Still alive (handle confirms it), but missing from this pass's
        // discovered pids: a genuine membership change, not a normal exit.
        let result = windows_tree_process_gone(&process, root, &[], &[]);
        drop(child.stdin.take());
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            result.is_err(),
            "a still-alive process missing from the discovered tree must fail closed"
        );
    }

    // Post-merge finding A1 (t_9d5fb53d), composition-level regression test
    // for criterion 1: round 2's `windows_tree_process_gone` fix dropped a
    // handle-confirmed-exited pid into `gone` and retained it out of
    // `processes`, but did not exclude it from the re-add loop a few lines
    // later, which still iterates the pass's original `pids` snapshot. A
    // pid present in that snapshot, confirmed exited, and just retained out
    // (closing its only handle) would be re-opened from the stale list --
    // on a released pid `WindowsTreeProcess::open` fails and the `?`
    // propagates out of `windows_capture_tree` before any `terminate()`
    // runs, which is the exact outcome this whole function exists to avoid.
    //
    // There is no Windows runtime on the box this was written on, and the
    // crate cannot be cross-compiled there (`libsqlite3-sys` wants
    // `x86_64-w64-mingw32-gcc`), so this could not be run locally; the
    // "Windows core CLI build and smoke" CI job is the only execution
    // proof. The underlying defect is a narrow OS-scheduling race (the
    // child must exit between this pass's process-table snapshot and the
    // liveness check a few lines later) that cannot be landed on purpose
    // from a test by timing alone. `windows_capture_tree`'s per-pass test
    // hook closes that gap deterministically: it fires once `pids` for a
    // pass is built (the same data the production race needs), and kills
    // the fixture child synchronously at that exact point, so the pid is
    // guaranteed present in this pass's `pids` *and* confirmed exited by
    // the time the gone/retain/re-add sequence that follows actually runs
    // -- landing the same sequence finding A1 describes without depending
    // on real-world timing. The hook is `#[cfg(test)]`-only and absent
    // from every non-test build.
    //
    // Pass 0 is skipped on purpose: `processes` starts empty, so pass 0
    // only ever freshly opens pids for the first time (nothing has been
    // retained yet to resurrect). The re-add-after-retain path this finding
    // is about only exists from pass 1 onward, once the child is already a
    // captured `WindowsTreeProcess` holding its own handle.
    //
    // The assertion itself does not rely on `OpenProcess` actually failing
    // on the resurrected pid: Windows does not forbid opening a fresh
    // handle to an already-exited-but-not-yet-recycled process (that is
    // the whole reason the pid can't be reused yet), so whether the real
    // syscall succeeds or fails here is an OS allocator detail no test
    // can control, and a successful-but-wasted reopen converges to the
    // same `TreeKillReport` as the fix. The deterministic, OS-independent
    // signal for criterion 1 is whether the re-add loop *attempts* to
    // open the gone pid at all -- a second `#[cfg(test)]`-only hook
    // records every pid passed to `WindowsTreeProcess::open` from that
    // loop, and the test asserts the gone pid is opened exactly once
    // (its original pass-0 capture) for the whole run.
    #[cfg(windows)]
    #[test]
    fn windows_tree_kill_does_not_resurrect_a_pid_confirmed_gone_mid_pass() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        let directory = tempfile::tempdir().unwrap();
        let mut root = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "platform::tests::windows_tree_fixture",
                "--ignored",
            ])
            .env("ARCHDUCTOR_WINDOWS_TREE_ROLE", "root")
            .env("ARCHDUCTOR_WINDOWS_TREE_DIR", directory.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let child_pid = loop {
            if directory.path().join("ready").exists() {
                if let Ok(pid) = std::fs::read_to_string(directory.path().join("child")) {
                    if let Ok(pid) = pid.parse::<u32>() {
                        break pid;
                    }
                }
            }
            assert!(Instant::now() < deadline, "fixture did not become ready");
            std::thread::sleep(Duration::from_millis(20));
        };
        let root_pid = root.id();

        // Reopen-count signal (the RED/GREEN discriminator for criterion
        // 1): whether the real `OpenProcess` call on an exited-but-not-
        // yet-recycled pid happens to succeed or fail is an OS pid-
        // allocator detail no test can control -- Windows does not
        // forbid opening a fresh handle to an already-exited process, so
        // asserting on `report` alone cannot reliably distinguish the bug
        // from the fix. Counting how many times the re-add loop *attempts*
        // to open `child_pid` is the direct, deterministic signal: without
        // the fix it is opened once in pass 0 and resurrected a second
        // time in the pass where it is confirmed gone; with the fix it is
        // opened exactly once, ever.
        let child_reopens = Arc::new(AtomicUsize::new(0));
        let child_reopens_hook = child_reopens.clone();
        set_windows_capture_tree_reopen_hook(move |pid| {
            if pid == child_pid {
                child_reopens_hook.fetch_add(1, Ordering::SeqCst);
            }
        });

        let killed = Arc::new(AtomicBool::new(false));
        let killed_hook = killed.clone();
        set_windows_capture_tree_pass_hook(move |pass, pids| {
            if pass >= 1 && pids.contains(&child_pid) && !killed_hook.swap(true, Ordering::SeqCst) {
                let status = Command::new("taskkill")
                    .args(["/F", "/PID", &child_pid.to_string()])
                    .status();
                assert!(
                    matches!(status, Ok(s) if s.success()),
                    "failed to kill fixture child {child_pid}: {status:?}"
                );
                // `taskkill` returning success only means the termination
                // request was accepted, not that the OS has finished
                // tearing the process down. The production code's own
                // liveness check (on the handle it already holds from an
                // earlier pass) runs a few lines after this hook returns;
                // for the race this test exists to land, that check must
                // see the process as dead on THIS pass, not a later one.
                // Opening a second, independent handle here and polling it
                // confirms the OS-level exit before we hand control back --
                // the production handle stays valid throughout (it is not
                // dropped until `retain` runs, after this hook returns), so
                // this probe cannot race the pid being recycled underneath
                // it; it is only waiting out `taskkill`'s own asynchrony.
                let confirm_deadline = Instant::now() + Duration::from_secs(5);
                loop {
                    let dead = match WindowsTreeProcess::open(child_pid, 0) {
                        Ok(probe) => !probe.alive().unwrap_or(true),
                        Err(_) => true,
                    };
                    if dead {
                        break;
                    }
                    assert!(
                        Instant::now() < confirm_deadline,
                        "fixture child {child_pid} did not die after taskkill"
                    );
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        });

        let report = kill_process_tree(root_pid, Duration::from_secs(2));
        clear_windows_capture_tree_pass_hook();
        clear_windows_capture_tree_reopen_hook();

        drop(root.stdin.take());
        let wait_deadline = Instant::now() + Duration::from_secs(2);
        while root.try_wait().unwrap().is_none() && Instant::now() < wait_deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        if root.try_wait().unwrap().is_none() {
            let _ = root.kill();
        }
        let _ = root.wait();

        assert!(
            killed.load(Ordering::SeqCst),
            "hook never fired; test did not exercise the retain+re-add pass"
        );
        // Criterion 1, direct signal: the pid confirmed gone mid-pass must
        // never be handed to `WindowsTreeProcess::open` a second time. It
        // is opened exactly once -- the original pass-0 capture -- for the
        // whole run.
        assert_eq!(
            child_reopens.load(Ordering::SeqCst),
            1,
            "child pid {child_pid} was re-opened in the re-add loop after being \
             confirmed gone; it must be skipped, not resurrected"
        );
        // Sanity check on the externally observable outcome: root is still
        // signalled and nothing survives, exactly as before the fix (the
        // report shape does not by itself distinguish RED from GREEN here,
        // since a successful-but-wasted reopen of an already-exited pid
        // still converges to the same report -- see the reopen-count
        // assertion above for that).
        assert!(report.signalled.contains(&root_pid), "{report:?}");
        assert!(report.survivors.is_empty(), "{report:?}");
    }

    #[cfg(unix)]
    #[test]
    fn tree_kill_refuses_to_signal_itself() {
        const FIXTURE: &str = "ARCHDUCTOR_TREE_SELF_FIXTURE";
        if std::env::var_os(FIXTURE).is_some() {
            let root = std::process::id();
            let report = kill_process_tree(root, std::time::Duration::ZERO);
            assert!(report.signalled.is_empty());
            assert!(report.survivors.contains(&root));
            return;
        }
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "platform::tests::tree_kill_refuses_to_signal_itself",
            ])
            .env(FIXTURE, "1")
            .status()
            .unwrap();
        assert!(status.success(), "disposable test process failed: {status}");
    }

    #[cfg(unix)]
    #[test]
    fn tree_kill_of_an_already_exited_root_succeeds_without_signalling() {
        let mut child = Command::new("/bin/true").spawn().unwrap();
        let root = child.id();
        assert!(child.wait().unwrap().success());

        let report = kill_process_tree(root, std::time::Duration::ZERO);

        assert!(report.signalled.is_empty(), "{report:?}");
        assert!(report.survivors.is_empty(), "{report:?}");
        assert!(!report.forced, "{report:?}");
    }

    #[cfg(unix)]
    #[test]
    fn tree_kill_fails_closed_without_ps() {
        const FIXTURE: &str = "ARCHDUCTOR_TREE_NO_PS_FIXTURE";
        if std::env::var_os(FIXTURE).is_some() {
            let mut child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
            let root = child.id();
            let report = kill_process_tree(root, std::time::Duration::ZERO);
            let still_running = child.try_wait().unwrap().is_none();
            if still_running {
                let _ = child.kill();
            }
            let _ = child.wait();
            assert!(still_running, "discovery failure signalled the child");
            assert!(report.signalled.is_empty());
            assert!(report.survivors.contains(&root));
            return;
        }
        let directory = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("/bin/kill", directory.path().join("kill")).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "platform::tests::tree_kill_fails_closed_without_ps",
            ])
            .env(FIXTURE, "1")
            .env("PATH", directory.path())
            .status()
            .unwrap();
        assert!(status.success(), "disposable test process failed: {status}");
    }

    #[cfg(unix)]
    #[test]
    fn tree_kill_refuses_an_ancestor_of_itself() {
        const FIXTURE: &str = "ARCHDUCTOR_TREE_ANCESTOR_FIXTURE";
        if std::env::var_os(FIXTURE).is_some() {
            let output = Command::new("ps")
                .args(["-o", "ppid=", "-p", &std::process::id().to_string()])
                .output()
                .unwrap();
            let root: u32 = std::str::from_utf8(&output.stdout)
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            let report = kill_process_tree(root, std::time::Duration::ZERO);
            assert!(report.signalled.is_empty());
            assert!(report.survivors.contains(&root));
            return;
        }
        let status = Command::new("/bin/sh")
            .arg("-c")
            .arg("\"$1\" --exact platform::tests::tree_kill_refuses_an_ancestor_of_itself; exit $?")
            .arg("fixture")
            .arg(std::env::current_exe().unwrap())
            .env(FIXTURE, "1")
            .status()
            .unwrap();
        assert!(status.success(), "disposable test process failed: {status}");
    }

    #[cfg(unix)]
    #[test]
    fn tree_kill_fails_closed_when_verification_fails() {
        const FIXTURE: &str = "ARCHDUCTOR_TREE_BAD_VERIFY_FIXTURE";
        if std::env::var_os(FIXTURE).is_some() {
            let mut child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
            let root = child.id();
            let report = kill_process_tree(root, std::time::Duration::ZERO);
            let still_running = child.try_wait().unwrap().is_none();
            if still_running {
                let _ = child.kill();
            }
            let _ = child.wait();
            assert!(still_running, "verification failure signalled the child");
            assert!(report.signalled.is_empty());
            assert!(report.survivors.contains(&root));
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let ps = directory.path().join("ps");
        std::fs::write(
            &ps,
            "#!/bin/sh\nif [ -e \"$ARCHDUCTOR_PS_SEEN\" ]; then exit 1; fi\n: > \"$ARCHDUCTOR_PS_SEEN\"\nexec /bin/ps \"$@\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&ps, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink("/bin/kill", directory.path().join("kill")).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "platform::tests::tree_kill_fails_closed_when_verification_fails",
            ])
            .env(FIXTURE, "1")
            .env("ARCHDUCTOR_PS_SEEN", directory.path().join("seen"))
            .env("PATH", directory.path())
            .status()
            .unwrap();
        assert!(status.success(), "disposable test process failed: {status}");
    }

    #[cfg(unix)]
    #[test]
    fn tree_kill_refuses_a_changed_process_identity() {
        let mut child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let table = tree_process_table().unwrap();
        let process = table
            .iter()
            .find(|process| process.pid == child.id())
            .unwrap();
        let mut process = capture_tree_process(process.clone()).unwrap();
        #[cfg(not(target_os = "linux"))]
        process.started.push_str(" different");
        #[cfg(target_os = "linux")]
        {
            process.start_ticks = process.start_ticks.map(|ticks| ticks - 1);
        }
        let result = signal_tree_process(&process, "-KILL");
        let still_running = child.try_wait().unwrap().is_none();
        let _ = child.kill();
        let _ = child.wait();
        assert!(result.is_err());
        assert!(still_running, "identity mismatch signalled the child");
    }

    #[cfg(unix)]
    #[test]
    fn tree_kill_escalates_only_after_verifying_a_survivor() {
        use std::io::BufRead;
        let mut child = Command::new("/bin/sh")
            .args(["-c", "trap '' TERM; echo ready; exec /bin/sleep 30"])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut ready = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        assert_eq!(ready.trim(), "ready");
        let report = kill_process_tree(child.id(), std::time::Duration::from_millis(100));
        let _ = child.kill();
        let _ = child.wait();
        assert!(report.forced);
        assert!(
            report.survivors.is_empty(),
            "survivors: {:?}",
            report.survivors
        );
    }

    #[cfg(unix)]
    #[test]
    fn tree_kill_escalation_checks_that_the_process_is_still_the_same() {
        const FIXTURE: &str = "ARCHDUCTOR_TREE_BAD_ESCALATION_FIXTURE";
        if std::env::var_os(FIXTURE).is_some() {
            use std::io::BufRead;
            let mut child = Command::new("/bin/sh")
                .args(["-c", "trap '' TERM; echo ready; exec /bin/sleep 30"])
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let mut ready = String::new();
            std::io::BufReader::new(child.stdout.take().unwrap())
                .read_line(&mut ready)
                .unwrap();
            let root = child.id();
            let mut env = crate::test_support::EnvGuard::lock();
            env.set("ARCHDUCTOR_PS_ROOT", root.to_string());
            let report = kill_process_tree(root, std::time::Duration::ZERO);
            let still_running = child.try_wait().unwrap().is_none();
            let _ = child.kill();
            let _ = child.wait();
            assert_eq!(ready.trim(), "ready");
            // On Linux the start time from `ps` moves with the clock. Refusing
            // over it left a session's own agent running, and its stop waiting.
            if cfg!(target_os = "linux") {
                assert!(!still_running, "a moved clock kept the process alive");
                assert!(report.forced);
                assert!(report.survivors.is_empty(), "{:?}", report.survivors);
                return;
            }
            assert!(still_running, "changed identity was sent SIGKILL");
            assert!(report.signalled.contains(&root));
            assert!(report.survivors.contains(&root));
            assert!(!report.forced);
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let ps = directory.path().join("ps");
        std::fs::write(
            &ps,
            "#!/bin/sh\ncount=0\nif [ -e \"$ARCHDUCTOR_PS_COUNT\" ]; then read -r count < \"$ARCHDUCTOR_PS_COUNT\"; fi\ncount=$((count + 1))\necho \"$count\" > \"$ARCHDUCTOR_PS_COUNT\"\n/bin/ps \"$@\" | /usr/bin/awk -v pid=\"$ARCHDUCTOR_PS_ROOT\" -v count=\"$count\" '$1 == pid && count >= 5 { $4 = \"changed\" } { print }'\n",
        )
        .unwrap();
        std::fs::set_permissions(&ps, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink("/bin/kill", directory.path().join("kill")).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "platform::tests::tree_kill_escalation_checks_that_the_process_is_still_the_same",
            ])
            .env(FIXTURE, "1")
            .env("ARCHDUCTOR_PS_COUNT", directory.path().join("count"))
            .env("PATH", directory.path())
            .status()
            .unwrap();
        assert!(status.success(), "disposable test process failed: {status}");
    }

    #[cfg(unix)]
    #[test]
    fn ticks_are_rounded_down() {
        assert_eq!(ticks_of(0, 0, 100), 0);
        assert_eq!(ticks_of(142, 59_999_999, 100), 14_205);
        assert_eq!(ticks_of(142, 999_999_999, 100), 14_299);
        assert_eq!(ticks_of(3, 999_999_999, 1024), 4_095);
    }

    #[test]
    fn parent_table_skips_lines_it_cannot_read() {
        assert_eq!(
            parse_parent_table("  10     1\n  11 10\nnope\n12\n 13 11 extra\n"),
            vec![(10, 1), (11, 10), (13, 11)]
        );
    }

    #[test]
    fn descendants_follow_every_generation_and_nothing_else() {
        let table = [(10, 1), (11, 10), (12, 10), (13, 11), (14, 99), (10, 13)];
        let mut found = descendants_in(10, &table);
        found.sort_unstable();
        assert_eq!(found, vec![11, 12, 13], "a loop back to the root stops");
        assert!(descendants_in(99_999, &table).is_empty());
    }

    #[cfg(unix)]
    #[test]
    #[ignore]
    fn separate_process_group_fixture() {
        use std::io::Read;
        use std::os::unix::process::CommandExt;

        let directory = PathBuf::from(std::env::var_os("ARCHDUCTOR_GROUP_FIXTURE_DIR").unwrap());
        if std::env::var_os("ARCHDUCTOR_GROUP_FIXTURE_CHILD").is_some() {
            std::fs::write(directory.join("ready"), "ready").unwrap();
            let _ = std::io::stdin().read_to_end(&mut Vec::new());
        } else {
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "platform::tests::separate_process_group_fixture",
                    "--ignored",
                ])
                .env("ARCHDUCTOR_GROUP_FIXTURE_CHILD", "1")
                .stdin(std::process::Stdio::inherit())
                .stdout(std::process::Stdio::null())
                .process_group(0)
                .spawn()
                .unwrap();
            std::fs::write(directory.join("child"), child.id().to_string()).unwrap();
            let _ = std::io::stdin().read_to_end(&mut Vec::new());
            let _ = child.wait();
        }
    }

    #[cfg(unix)]
    #[test]
    fn kill_process_tree_reaches_children_in_their_own_process_groups() {
        use std::os::unix::process::CommandExt;
        let dir = tempfile::tempdir().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "platform::tests::separate_process_group_fixture",
                "--ignored",
            ])
            .env("ARCHDUCTOR_GROUP_FIXTURE_DIR", dir.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        let root = child.id();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let grandchild: u32 = loop {
            if dir.path().join("ready").exists() {
                if let Some(pid) = std::fs::read_to_string(dir.path().join("child"))
                    .ok()
                    .and_then(|text| text.trim().parse().ok())
                {
                    break pid;
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "tool shell never started"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert!(descendant_pids(root).contains(&grandchild));
        let group = Command::new("ps")
            .args(["-o", "pgid=", "-p", &grandchild.to_string()])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&group.stdout).trim(),
            grandchild.to_string(),
            "the fixture child must lead its own process group"
        );
        assert_ne!(grandchild, root);

        let report = kill_process_tree(root, std::time::Duration::from_secs(2));
        let grandchild_gone = !process_alive(grandchild);
        drop(child.stdin.take());
        let _ = child.wait();

        assert!(report.signalled.contains(&root));
        assert!(report.signalled.contains(&grandchild));
        assert!(
            report.survivors.is_empty(),
            "survivors: {:?}",
            report.survivors
        );
        assert!(grandchild_gone, "the fixture child outlived the kill");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_revalidation_skips_a_child_that_exited_after_the_snapshot() {
        let mut exited = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let mut other = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let table = tree_process_table().unwrap();
        let exited_process = capture_tree_process(
            table
                .iter()
                .find(|process| process.pid == exited.id())
                .unwrap()
                .clone(),
        )
        .unwrap();
        let other_process = capture_tree_process(
            table
                .iter()
                .find(|process| process.pid == other.id())
                .unwrap()
                .clone(),
        )
        .unwrap();
        exited.kill().unwrap();
        exited.wait().unwrap();
        let gone = tree_process_alive(&exited_process, &table);
        let other_signalled = signal_tree_process(&other_process, "-TERM");
        let _ = other.kill();
        let _ = other.wait();
        assert_eq!(gone, Ok(false));
        assert_eq!(other_signalled, Ok(true));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_capture_refuses_a_number_given_out_again_after_the_snapshot() {
        let mut child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let table = tree_process_table().unwrap();
        let mut process = table
            .iter()
            .find(|process| process.pid == child.id())
            .unwrap()
            .clone();
        let ours = capture_tree_process(process.clone());
        // As if the table had been read before this process started.
        process.listed_ticks = ours.as_ref().unwrap().start_ticks.unwrap() - 1;
        let reused = capture_tree_process(process);
        let _ = child.kill();
        let _ = child.wait();
        assert!(reused.is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_capture_skips_a_child_that_exited_after_the_snapshot() {
        let mut exited = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let mut other = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let table = tree_process_table().unwrap();
        let exited_process = table
            .iter()
            .find(|process| process.pid == exited.id())
            .unwrap()
            .clone();
        let other_process = table
            .iter()
            .find(|process| process.pid == other.id())
            .unwrap()
            .clone();
        exited.kill().unwrap();
        exited.wait().unwrap();
        let captured = capture_tree_process(exited_process);
        let other_process = capture_tree_process(other_process).unwrap();
        let other_signalled = signal_tree_process(&other_process, "-TERM");
        let _ = other.kill();
        let _ = other.wait();
        assert!(captured.is_ok());
        assert_eq!(signal_tree_process(&captured.unwrap(), "-TERM"), Ok(false));
        assert_eq!(other_signalled, Ok(true));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_does_not_signal_a_pid_reappearing_after_capture() {
        let mut child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let table = tree_process_table().unwrap();
        let process = table
            .iter()
            .find(|process| process.pid == child.id())
            .unwrap();
        let mut process = capture_tree_process(process.clone()).unwrap();
        process.start_ticks = None;
        let result = signal_tree_process(&process, "-TERM");
        let still_running = child.try_wait().unwrap().is_none();
        let _ = child.kill();
        let _ = child.wait();
        assert!(result.is_err());
        assert!(still_running, "unverified PID was signalled");
    }

    #[cfg(unix)]
    #[test]
    fn missing_stat_is_only_ignored_when_the_process_has_exited() {
        let mut exited = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let mut alive = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let exited_pid = exited.id();
        let alive_pid = alive.id();
        exited.kill().unwrap();
        exited.wait().unwrap();
        let missing = || Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        let gone = linux_tree_start_time(exited_pid, missing());
        let reused_or_unverifiable = linux_tree_start_time(alive_pid, missing());
        let denied = linux_tree_start_time(
            alive_pid,
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
        );
        let still_running = alive.try_wait().unwrap().is_none();
        let _ = alive.kill();
        let _ = alive.wait();
        assert_eq!(gone, Ok(None));
        assert!(reused_or_unverifiable.is_err());
        assert!(denied.is_err());
        assert!(still_running);
    }

    /// A `/proc/<pid>/stat` line for `comm`, whose starttime (field 22) is
    /// 987654.
    fn stat_line(comm: &[u8]) -> Vec<u8> {
        let mut line = b"4242 (".to_vec();
        line.extend_from_slice(comm);
        line.extend_from_slice(
            b") S 1 4242 4242 0 -1 4194560 120 0 0 0 3 1 0 0 20 0 1 0 987654 \
              2400000 200 18446744073709551615 1 1 0 0 0 0 0 0 0 0 0 0 17 3 0 0 0 0 0\n",
        );
        line
    }

    #[test]
    fn stat_start_time_reads_past_a_comm_that_is_not_utf8() {
        let line = stat_line(b"bad\xff\xfename");
        assert!(std::str::from_utf8(&line).is_err());
        assert_eq!(stat_start_time(&line), Some(987654));
    }

    #[test]
    fn stat_start_time_reads_past_spaces_and_parens_in_comm() {
        assert_eq!(stat_start_time(&stat_line(b"my proc)name")), Some(987654));
        assert_eq!(
            stat_start_time(&stat_line(
                b"x) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19"
            )),
            Some(987654),
            "fields spoofed inside comm are skipped"
        );
        assert_eq!(stat_start_time(&stat_line(b"two\nlines (")), Some(987654));
    }

    #[test]
    fn stat_start_time_rejects_a_line_it_cannot_read() {
        assert_eq!(stat_start_time(b"4242 (sleep"), None);
        assert_eq!(stat_start_time(b"4242 (sleep) S 1 4242"), None);
        assert_eq!(stat_start_time(b""), None);
    }

    #[test]
    fn the_environment_is_told_from_the_arguments() {
        let block = |rest: &[u8]| [&2u32.to_ne_bytes(), rest].concat();
        let whole = block(b"/bin/a\0\0\0a\0M=arg\0M=env\0X=\0");
        assert_eq!(macos_environment(&whole), Some(&b"M=env\0X=\0"[..]));
        for cut in [
            &b"/bin/a\0\0\0a\0M=arg\0"[..],
            b"/bin/a\0\0a",
            b"/bin/a",
            b"",
        ] {
            assert_eq!(macos_environment(&block(cut)), None, "{cut:?}");
        }
        assert_eq!(macos_environment(b"12"), None);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn process_has_env_reads_this_process() {
        let pid = std::process::id();
        let home = std::env::var("HOME").unwrap();
        assert_eq!(process_has_env(pid, "HOME", &home), Some(true));
        assert_eq!(process_has_env(pid, "HOME", "elsewhere"), Some(false));
        assert_eq!(process_has_env(0, "HOME", &home), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_start_time_is_a_time_here() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let began = (process_start_time(std::process::id()).unwrap() / 1_000_000) as i64;
        assert!((now - 24 * 3600..=now).contains(&began), "{began} {now}");
        let booted = booted_at().unwrap();
        assert!(0 < booted && booted <= began, "{booted} {began}");
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn process_start_time_reads_this_process() {
        let pid = std::process::id();
        let start = process_start_time(pid).expect("this process has a start time");
        assert_eq!(process_start_time(pid), Some(start), "stable across reads");
    }

    #[test]
    fn shell_program_has_a_platform_default() {
        assert!(!shell_program().as_os_str().is_empty());
    }

    #[test]
    fn shell_command_accepts_a_script() {
        let command = shell_command("echo archductor");
        assert!(!command.get_program().is_empty());
        assert!(!command.get_args().collect::<Vec<_>>().is_empty());
        #[cfg(windows)]
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["/D", "/S", "/C", "echo archductor"]
        );
    }

    #[cfg(unix)]
    fn gone_within(pid: u32, timeout: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        while std::time::Instant::now() < deadline {
            if !process_alive(pid) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        !process_alive(pid)
    }

    #[cfg(unix)]
    #[test]
    fn terminating_a_group_stops_every_member_not_just_the_leader() {
        use std::io::BufRead;
        use std::os::unix::process::CommandExt;

        // A leader with a backgrounded member, like an agent and its tool shell.
        let mut leader = Command::new("sh")
            .args(["-c", "sleep 30 & echo $!; wait"])
            .stdout(std::process::Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufReader::new(leader.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let member: u32 = line.trim().parse().unwrap();

        assert!(terminate_process_group(leader.id(), false).unwrap());

        let timeout = std::time::Duration::from_secs(2);
        let leader_gone = gone_within(leader.id(), timeout);
        let member_gone = gone_within(member, timeout);
        for pid in [leader.id(), member] {
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
        }
        let _ = leader.wait();
        assert!(leader_gone, "group leader survived SIGTERM to its group");
        assert!(
            member_gone,
            "group member {member} survived SIGTERM to its group"
        );
    }

    #[cfg(unix)]
    #[test]
    fn our_own_and_every_group_are_never_signalled() {
        // Would be `kill -- -0` (this test's own group) and `kill -- -1`.
        assert!(!signal_process_group(0, "-TERM").unwrap());
        assert!(!signal_process_group(1, "-TERM").unwrap());
    }
}
