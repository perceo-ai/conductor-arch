//! Saved machines against real files in a scratch state directory, read
//! back the way the CLI reads them.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use archductor_core::archcar::remote;

use super::*;
use crate::daemon::address::MachineAddress;
use crate::testing::scratch::Scratch;

fn address(text: &str) -> MachineAddress {
    MachineAddress::parse(text).unwrap()
}

#[test]
fn the_cli_and_the_app_agree_on_the_selection_after_the_app_switches() {
    let scratch = Scratch::new("machines-agree");
    let paths = scratch.paths();
    let id = save(&paths, Some("Devbox"), &address("devbox:7420"), "s3cret").unwrap();
    assert_eq!(selected(&paths, None), DaemonId::Local);
    assert_eq!(
        remote::load_profile(&paths).unwrap(),
        None,
        "the CLI is on this computer"
    );

    activate(&paths, &DaemonId::Saved(id.clone()), |_| Ok(())).unwrap();
    // `remote.json` is what every CLI command resolves its connection from.
    let cli = remote::load_profile(&paths).unwrap().unwrap();
    assert_eq!(
        (cli.address.as_str(), cli.token.as_str()),
        ("devbox:7420", "s3cret")
    );
    assert_eq!(selected(&paths, None), DaemonId::Saved(id));

    activate(&paths, &DaemonId::Local, |_| Ok(())).unwrap();
    assert_eq!(remote::load_profile(&paths).unwrap(), None);
    assert_eq!(selected(&paths, None), DaemonId::Local);
}

#[test]
fn the_app_follows_a_selection_the_cli_made() {
    let scratch = Scratch::new("machines-follow");
    let paths = scratch.paths();
    // What `archductor remote connect` does.
    let mut file = remote::load_clients(&paths).unwrap();
    let id = file.upsert(Some("Rack"), "ssh://me@rack", "");
    file.active_id = Some(id.clone());
    remote::save_clients(&paths, &file).unwrap();

    let machines = list(&paths).unwrap();
    assert_eq!(machines.saved.len(), 1);
    let rack = &machines.saved[0];
    assert_eq!(
        (rack.id.as_str(), rack.label.as_str()),
        (id.as_str(), "Rack")
    );
    assert!(matches!(rack.parsed, Some(MachineAddress::Ssh(_))));
    assert_eq!(selected(&paths, None), DaemonId::Saved(id));
}

#[test]
fn a_machine_that_does_not_answer_is_not_selected() {
    let scratch = Scratch::new("machines-refuse");
    let paths = scratch.paths();
    let id = save(&paths, None, &address("devbox:7420"), "s3cret").unwrap();
    let outcome = activate(&paths, &DaemonId::Saved(id), |_| Err(DaemonError::TimedOut));
    assert_eq!(outcome, Err(DaemonError::TimedOut));
    assert_eq!(selected(&paths, None), DaemonId::Local);
    assert_eq!(
        remote::load_profile(&paths).unwrap(),
        None,
        "nothing was written"
    );
}

#[test]
fn an_environment_pin_outranks_the_saved_selection() {
    let scratch = Scratch::new("machines-pin");
    let paths = scratch.paths();
    let id = save(&paths, None, &address("devbox:7420"), "s3cret").unwrap();
    activate(&paths, &DaemonId::Saved(id), |_| Ok(())).unwrap();
    assert_eq!(
        selected(&paths, Some("other:7420")),
        DaemonId::EnvPinned("other:7420".into())
    );
    assert_eq!(
        activate(
            &paths,
            &DaemonId::EnvPinned("other:7420".into()),
            |_| Ok(())
        ),
        Err(DaemonError::Pinned)
    );
}

#[test]
fn saving_validates_and_never_duplicates_an_address() {
    let scratch = Scratch::new("machines-save");
    let paths = scratch.paths();
    assert_eq!(
        save(&paths, None, &address("devbox:7420"), "  "),
        Err(DaemonError::Invalid(copy::TOKEN_NEEDED))
    );
    let ssh = save(&paths, None, &address("ssh://me@rack"), "").unwrap();
    let first = save(&paths, Some("Devbox"), &address("devbox:7420"), "old").unwrap();
    let again = save(&paths, None, &address("devbox:7420"), "new").unwrap();
    assert_eq!(first, again);
    assert_ne!(first, ssh);
    let file = remote::load_clients(&paths).unwrap();
    assert_eq!(file.clients.len(), 2);
    assert_eq!(file.find(&first).unwrap().token, "new");
    assert_eq!(file.find(&first).unwrap().label, "Devbox");
}

#[test]
fn rename_and_forget_work_by_id_and_forgetting_the_selected_one_goes_home() {
    let scratch = Scratch::new("machines-forget");
    let paths = scratch.paths();
    let id = save(&paths, None, &address("devbox:7420"), "s3cret").unwrap();
    activate(&paths, &DaemonId::Saved(id.clone()), |_| Ok(())).unwrap();

    assert_eq!(
        rename(&paths, &id, " "),
        Err(DaemonError::Invalid(copy::NAME_NEEDED))
    );
    assert_eq!(
        rename(&paths, "nobody", "X"),
        Err(DaemonError::UnknownMachine)
    );
    rename(&paths, &id, "Build box").unwrap();
    assert_eq!(label_of(&paths, &id).as_deref(), Some("Build box"));

    assert_eq!(forget(&paths, "nobody"), Err(DaemonError::UnknownMachine));
    forget(&paths, &id).unwrap();
    assert_eq!(selected(&paths, None), DaemonId::Local);
    assert_eq!(remote::load_profile(&paths).unwrap(), None);
    assert_eq!(list(&paths).unwrap().saved, Vec::new());
}

#[test]
fn a_damaged_file_is_reported_and_left_alone() {
    let scratch = Scratch::new("machines-damaged");
    let paths = scratch.paths();
    std::fs::create_dir_all(&paths.state_dir).unwrap();
    let path = remote::clients_path(&paths);
    std::fs::write(&path, "{ not json").unwrap();
    assert!(matches!(list(&paths), Err(DaemonError::Storage(_))));
    assert!(matches!(
        save(&paths, None, &address("ssh://rack"), ""),
        Err(DaemonError::Storage(_))
    ));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
}

#[test]
fn summaries_carry_no_token() {
    let scratch = Scratch::new("machines-token");
    let paths = scratch.paths();
    save(&paths, None, &address("devbox:7420"), "s3cret-token").unwrap();
    let shown = format!("{:?}", list(&paths).unwrap());
    assert!(!shown.contains("s3cret-token"), "{shown}");
}

/// Where the real CLI is. `ARCHDUCTOR_CLI` names one already built;
/// otherwise it is built here from this repository, once per test run, into
/// its own folder so it never waits on the build that is running the tests.
fn cli_binary() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        if let Some(given) = std::env::var_os("ARCHDUCTOR_CLI") {
            return PathBuf::from(given);
        }
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/cli-for-tests");
        let status = std::process::Command::new(env!("CARGO"))
            .args([
                "build",
                "--locked",
                "--package",
                "archductor",
                "--bin",
                "archductor",
            ])
            .arg("--manifest-path")
            .arg(repository.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", &target)
            .status()
            .expect("run cargo to build the archductor CLI");
        assert!(status.success(), "the archductor CLI did not build");
        target
            .join("debug")
            .join(format!("archductor{}", std::env::consts::EXE_SUFFIX))
    })
}

/// The real CLI, pointed at the scratch directories only.
fn cli(scratch: &Scratch, args: &[&str]) -> String {
    let output = std::process::Command::new(cli_binary())
        .args(args)
        .env("HOME", scratch.root())
        .env("XDG_STATE_HOME", scratch.xdg("state"))
        .env("XDG_CONFIG_HOME", scratch.xdg("config"))
        .env("XDG_DATA_HOME", scratch.xdg("data"))
        .env("XDG_CACHE_HOME", scratch.xdg("cache"))
        .env_remove(remote::REMOTE_ENV)
        .env_remove(remote::TOKEN_ENV)
        .output()
        .expect("run the archductor CLI");
    assert!(output.status.success(), "{output:?}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Whether `archductor remote list` stars (selects) the machine at
/// `address`.
fn starred(listing: &str, address: &str) -> bool {
    let line = listing
        .lines()
        .find(|line| line.contains(address))
        .unwrap_or_else(|| panic!("{address} is not in:\n{listing}"));
    line.trim_start().starts_with('*')
}

/// The same agreement as above, with the real CLI binary on the other side.
/// Touches only scratch files.
#[test]
fn the_real_cli_and_the_app_agree_in_both_directions() {
    let scratch = Scratch::new("machines-cli");
    let paths = scratch.paths();

    // The CLI saves and selects; the app sees it.
    cli(
        &scratch,
        &[
            "remote",
            "connect",
            "devbox:7420",
            "--token",
            "s3cret",
            "--label",
            "Devbox",
            "--no-verify",
        ],
    );
    let machines = list(&paths).unwrap();
    let id = machines.saved[0].id.clone();
    assert_eq!(machines.saved[0].label, "Devbox");
    assert_eq!(selected(&paths, None), DaemonId::Saved(id.clone()));
    assert!(starred(&cli(&scratch, &["remote", "list"]), "devbox:7420"));

    // The app goes back to this computer; the CLI sees it.
    activate(&paths, &DaemonId::Local, |_| Ok(())).unwrap();
    assert!(!starred(&cli(&scratch, &["remote", "list"]), "devbox:7420"));

    // The app selects the machine again; the CLI sees that too.
    activate(&paths, &DaemonId::Saved(id), |_| Ok(())).unwrap();
    assert!(starred(&cli(&scratch, &["remote", "list"]), "devbox:7420"));

    // The CLI goes home; the app follows.
    cli(&scratch, &["remote", "use", "local"]);
    assert_eq!(selected(&paths, None), DaemonId::Local);
}
