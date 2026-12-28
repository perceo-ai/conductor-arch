use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

const ON_BATTERY: &str = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1234)\t8%; discharging; 0:21 remaining present: true\n";
const PLUGGED_IN: &str = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1234)\t100%; charged; 0:00 remaining present: true\n";
const DESKTOP: &str = "Now drawing from 'AC Power'\n";

fn battery(percent: u8) -> Option<Power> {
    Some(Power {
        plugged_in: false,
        percent: Some(percent),
    })
}

fn plugged_in() -> Option<Power> {
    Some(Power {
        plugged_in: true,
        percent: Some(5),
    })
}

#[test]
fn the_power_report_is_read() {
    assert_eq!(parse_power(ON_BATTERY), battery(8));
    let charged = parse_power(PLUGGED_IN).unwrap();
    assert!(charged.plugged_in);
    assert_eq!(charged.percent, Some(100));
    assert!(parse_power(DESKTOP).unwrap().plugged_in);
    assert_eq!(parse_power("nothing it knows"), None);
}

#[test]
fn a_low_battery_lets_go_and_needs_more_to_start_again() {
    assert!(!is_low(battery(10), false), "10% is enough to go on");
    assert!(is_low(battery(9), false));
    assert!(is_low(battery(14), true), "still too little to start again");
    assert!(!is_low(battery(15), true));
    assert!(!is_low(plugged_in(), true), "plugged in is always enough");
    assert!(!is_low(None, true), "a machine that says nothing has mains");
}

#[test]
fn each_reason_is_given_in_order() {
    use KeepAwakeReason::{Idle, LowBattery, Off, Unsupported, Working};
    assert_eq!(reason(false, true, true, false), Unsupported);
    assert_eq!(reason(true, false, true, false), Off);
    assert_eq!(reason(true, true, false, true), Idle);
    assert_eq!(reason(true, true, true, true), LowBattery);
    assert_eq!(reason(true, true, true, false), Working);
}

/// A keeper whose hold is a harmless stand-in, and how many it has taken.
#[cfg(unix)]
struct Bench {
    keeper: KeepAwake,
    taken: Arc<AtomicUsize>,
    power: Arc<Mutex<Option<Power>>>,
    start: Instant,
    _temp: tempfile::TempDir,
}

#[cfg(unix)]
impl Bench {
    fn new() -> Self {
        Self::running(|| {
            let mut command = Command::new("sleep");
            command.arg("300");
            command
        })
    }

    fn running(program: impl Fn() -> Command + Send + Sync + 'static) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let taken = Arc::new(AtomicUsize::new(0));
        let power = Arc::new(Mutex::new(plugged_in()));
        let (count, reading) = (Arc::clone(&taken), Arc::clone(&power));
        let keeper = KeepAwake {
            setting: temp.path().join("state/keep-awake.json"),
            supported: true,
            program: Box::new(move || {
                count.fetch_add(1, Ordering::SeqCst);
                program()
            }),
            power: Box::new(move || *lock(&reading)),
            inner: Mutex::default(),
            asked: Mutex::new(false),
            ask: Condvar::new(),
        };
        Self {
            keeper,
            taken,
            power,
            start: Instant::now(),
            _temp: temp,
        }
    }

    /// Look `after` seconds in, with an agent working in each of `working`.
    fn look(&self, after: u64, working: &[&str]) -> KeepAwakeStatus {
        let working = working.iter().map(|name| (*name).to_owned()).collect();
        let now = self.start + Duration::from_secs(after);
        self.keeper.refresh(working, now);
        self.keeper.status()
    }

    fn taken(&self) -> usize {
        self.taken.load(Ordering::SeqCst)
    }

    /// The process that is the hold now.
    fn pid(&self) -> Option<i32> {
        let inner = lock(&self.keeper.inner);
        let (hold, _) = inner.hold.as_ref()?;
        Some(i32::try_from(hold.0.id()).unwrap())
    }
}

/// Whether the process is gone, not even left for its parent to collect.
#[cfg(unix)]
fn is_gone(pid: i32) -> bool {
    let pid = rustix::process::Pid::from_raw(pid).unwrap();
    rustix::process::test_kill_process(pid).is_err()
}

#[cfg(unix)]
#[test]
fn one_hold_lasts_while_any_agent_works() {
    let bench = Bench::new();
    assert!(!bench.look(0, &[]).held);
    let status = bench.look(1, &["retry", "docs"]);
    assert!(status.held && status.since.is_some());
    assert_eq!(status.workspaces, ["docs", "retry"]);
    assert_eq!(status.reason, KeepAwakeReason::Working);
    let pid = bench.pid().unwrap();
    assert!(bench.look(16, &["docs"]).held);
    assert_eq!(
        (bench.taken(), bench.pid()),
        (1, Some(pid)),
        "it is the same"
    );

    let status = bench.look(31, &[]);
    assert!(!status.held && status.since.is_none());
    assert_eq!(status.reason, KeepAwakeReason::Idle);
    assert!(is_gone(pid));
}

#[cfg(unix)]
#[test]
fn a_hold_is_renewed_before_it_expires() {
    assert!(RENEW_AFTER + LOOK_EVERY + LOOK_GAP < EXPIRES_AFTER);
    let bench = Bench::new();
    let since = bench.look(0, &["retry"]).since;
    let first = bench.pid().unwrap();
    let status = bench.look(RENEW_AFTER.as_secs(), &["retry"]);
    assert!(status.held);
    assert_eq!(status.since, since, "it has been awake since the first");
    assert_eq!(bench.taken(), 2);
    assert!(is_gone(first));
    assert!(!is_gone(bench.pid().unwrap()));
}

#[cfg(unix)]
#[test]
fn a_hold_that_ended_by_itself_is_taken_again() {
    let bench = Bench::new();
    bench.look(0, &["retry"]);
    let first = bench.pid().unwrap();
    lock(&bench.keeper.inner)
        .hold
        .as_mut()
        .unwrap()
        .0
         .0
        .kill()
        .unwrap();
    lock(&bench.keeper.inner)
        .hold
        .as_mut()
        .unwrap()
        .0
         .0
        .wait()
        .unwrap();
    assert!(bench.look(15, &["retry"]).held);
    assert_ne!(bench.pid(), Some(first));
}

#[cfg(unix)]
#[test]
fn turning_it_off_lets_go_and_lasts() {
    let bench = Bench::new();
    assert!(bench.look(0, &["retry"]).enabled, "on until turned off");
    let pid = bench.pid().unwrap();
    bench.keeper.set_enabled(false).unwrap();
    let status = bench.look(1, &["retry"]);
    assert!(!status.held && !status.enabled);
    assert_eq!(status.reason, KeepAwakeReason::Off);
    assert!(is_gone(pid));
    assert!(!is_enabled(&bench.keeper.setting), "it is on disk");
    bench.keeper.set_enabled(true).unwrap();
    assert!(bench.look(2, &["retry"]).held);
}

#[cfg(unix)]
#[test]
fn the_battery_is_read_once_a_minute_and_a_low_one_lets_go() {
    let bench = Bench::new();
    *lock(&bench.power) = battery(12);
    assert!(bench.look(0, &["retry"]).held);
    let pid = bench.pid().unwrap();
    *lock(&bench.power) = battery(8);
    assert!(bench.look(59, &["retry"]).held, "not read again yet");
    let status = bench.look(60, &["retry"]);
    assert!(!status.held);
    assert_eq!(status.reason, KeepAwakeReason::LowBattery);
    assert_eq!(status.battery_percent, Some(8));
    assert!(is_gone(pid));
    *lock(&bench.power) = battery(12);
    assert!(!bench.look(120, &["retry"]).held);
    *lock(&bench.power) = plugged_in();
    let status = bench.look(180, &["retry"]);
    assert!(status.held);
    assert_eq!(status.battery_percent, None);
}

#[cfg(unix)]
#[test]
fn stopping_lets_go_for_good() {
    let bench = Bench::new();
    bench.look(0, &["retry"]);
    let pid = bench.pid().unwrap();
    bench.keeper.close();
    assert!(is_gone(pid));
    assert!(!bench.look(1, &["retry"]).held, "a late look takes nothing");
}

#[cfg(unix)]
#[test]
fn a_program_that_is_missing_is_not_a_hold() {
    let bench = Bench::running(|| Command::new("/nowhere/caffeinate"));
    let status = bench.look(0, &["retry"]);
    assert!(!status.held && status.since.is_none());
    assert_eq!(status.reason, KeepAwakeReason::Working);
}

#[cfg(unix)]
#[test]
fn a_system_that_cannot_says_so_and_runs_nothing() {
    let mut bench = Bench::new();
    bench.keeper.supported = false;
    let status = bench.look(0, &["retry"]);
    assert!(!status.held && !status.supported);
    assert_eq!(status.reason, KeepAwakeReason::Unsupported);
    assert_eq!(bench.taken(), 0);
}

#[test]
fn an_event_ends_the_wait_at_once() {
    let keeper = Arc::new(KeepAwake::new(&AppPaths::from_env()));
    keeper.poke();
    let start = Instant::now();
    keeper.wait();
    assert!(start.elapsed() < LOOK_EVERY / 2);
}
