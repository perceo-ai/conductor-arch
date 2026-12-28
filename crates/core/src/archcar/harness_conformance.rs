use super::harness::{managed_harness_for_kind, validate_managed_harness};
use super::harness_contract::{
    DesiredHarnessControls, HarnessAdapterContext, HarnessCapability, HarnessControl,
    HarnessControlPlan, HarnessDescriptor, HarnessEffect, HarnessFeature, HarnessInput,
    HarnessRecoveryCause, HarnessRecoveryPlan, HarnessTier, HarnessTurnStatus, NativeRecord,
    ProviderInteractionDraft, ProviderInteractionKind, ProviderInteractionResolution, SupportMode,
    ALL_HARNESS_FEATURES, CORE_HARNESS_FEATURES, EXTENDED_HARNESS_FEATURES,
};
use super::protocol::{
    session_harness_capabilities_for_descriptor, ArchcarInputDelivery, ArchcarInputKind,
};
use crate::provider_events::{ProviderEventDraft, ProviderEventKind, ProviderEventPhase};
use crate::workspace::SessionKind;
use serde_json::{json, Value};
use std::collections::BTreeSet;

trait ManagedHarnessConformanceDriver {
    fn descriptor(&self) -> &'static HarnessDescriptor;
    fn preflight(&mut self) -> anyhow::Result<()>;
    fn start_and_initialize(&mut self) -> anyhow::Result<Vec<HarnessEffect>>;
    fn send(&mut self, delivery: ArchcarInputDelivery) -> anyhow::Result<Vec<HarnessEffect>>;
    fn set_controls(&mut self) -> anyhow::Result<Vec<HarnessEffect>>;
    fn interrupt(&mut self) -> anyhow::Result<Vec<HarnessEffect>>;
    fn crash_and_resume(&mut self, acknowledged: bool) -> anyhow::Result<Vec<HarnessEffect>>;
    fn interact_and_resolve(&mut self) -> anyhow::Result<Vec<HarnessEffect>>;
    fn kill_and_descendants(&mut self) -> anyhow::Result<Vec<u32>>;
}

#[derive(Debug)]
struct HarnessConformanceReport {
    provider_key: &'static str,
    passed: BTreeSet<HarnessFeature>,
}

fn run_managed_harness_conformance(
    driver: &mut dyn ManagedHarnessConformanceDriver,
) -> anyhow::Result<HarnessConformanceReport> {
    let mut passed = BTreeSet::new();
    driver.preflight()?;
    passed.insert(HarnessFeature::Preflight);

    let initialized = driver.start_and_initialize()?;
    let initialized_and_ready = initialized
        .iter()
        .any(|effect| matches!(effect, HarnessEffect::Initialized { .. }))
        && initialized
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::Ready));
    if initialized_and_ready {
        passed.insert(HarnessFeature::ThreadScopedSession);
        passed.insert(HarnessFeature::Resume);
    }
    if initialized.iter().any(|effect| {
        matches!(effect, HarnessEffect::CapabilitiesObserved(observed) if !observed.is_empty())
    }) {
        let snapshot =
            session_harness_capabilities_for_descriptor(driver.descriptor(), vec!["native".into()]);
        if snapshot.contract_version == 1
            && snapshot.required.len() == CORE_HARNESS_FEATURES.len()
            && snapshot.extended.len() == EXTENDED_HARNESS_FEATURES.len()
            && snapshot.optional.len() == driver.descriptor().optional_capabilities.len()
        {
            passed.insert(HarnessFeature::CapabilityDiscovery);
        }
    }

    let auto = driver.send(ArchcarInputDelivery::Auto)?;
    let immediate = driver.send(ArchcarInputDelivery::Immediate)?;
    let send_effects = auto.iter().chain(immediate.iter()).collect::<Vec<_>>();
    if send_effects
        .iter()
        .any(|effect| matches!(effect, HarnessEffect::TurnStarted { .. }))
    {
        passed.insert(HarnessFeature::InputDelivery);
    }
    if send_effects
        .iter()
        .filter(|effect| matches!(effect, HarnessEffect::InputAcknowledged { .. }))
        .count()
        >= 2
    {
        passed.insert(HarnessFeature::InputAcknowledgement);
    }
    if send_effects
        .iter()
        .any(|effect| matches!(effect, HarnessEffect::ProviderEvent(_)))
    {
        passed.insert(HarnessFeature::StreamingEvents);
    }
    if send_effects
        .iter()
        .filter(|effect| matches!(effect, HarnessEffect::TurnCompleted { .. }))
        .count()
        >= 2
    {
        passed.insert(HarnessFeature::ExactlyOnceTurnCompletion);
        passed.insert(HarnessFeature::Queueing);
    }

    let controls = driver.set_controls()?;
    if controls
        .iter()
        .any(|effect| matches!(effect, HarnessEffect::CapabilitiesObserved(_)))
    {
        passed.insert(HarnessFeature::SessionControls);
    }
    if controls.iter().any(|effect| {
        matches!(
            effect,
            HarnessEffect::Retry { .. }
                | HarnessEffect::RateLimited { .. }
                | HarnessEffect::TurnFailed { .. }
                | HarnessEffect::Fatal(_)
        )
    }) && !matches!(
        driver.descriptor().optional(HarnessCapability::Goals),
        SupportMode::Unsupported { reason: "" }
    ) {
        passed.insert(HarnessFeature::StructuredErrors);
    }

    let interrupted = driver.interrupt()?;
    if interrupted.iter().any(|effect| {
        matches!(
            effect,
            HarnessEffect::TurnCompleted {
                status: HarnessTurnStatus::Interrupted,
                ..
            }
        )
    }) {
        passed.insert(HarnessFeature::Interrupt);
    }

    let retried = driver.crash_and_resume(false)?;
    let not_resent = driver.crash_and_resume(true)?;
    if retried
        .iter()
        .any(|effect| matches!(effect, HarnessEffect::InputAcknowledged { .. }))
        && not_resent
            .iter()
            .all(|effect| !matches!(effect, HarnessEffect::InputAcknowledged { .. }))
    {
        passed.insert(HarnessFeature::CrashRecovery);
    }

    let interactions = driver.interact_and_resolve()?;
    if interactions
        .iter()
        .filter(|effect| matches!(effect, HarnessEffect::InteractionRequested(_)))
        .count()
        >= 3
        && interactions
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::InteractionResolved { .. }))
    {
        passed.insert(HarnessFeature::ProviderInteractions);
    }

    if driver.kill_and_descendants()?.is_empty() && initialized_and_ready {
        passed.insert(HarnessFeature::ProcessLifecycle);
    }

    Ok(HarnessConformanceReport {
        provider_key: driver.descriptor().provider_key,
        passed,
    })
}

struct DeterministicHarnessDriver {
    descriptor: &'static HarnessDescriptor,
    send_count: u64,
}

impl DeterministicHarnessDriver {
    fn new(kind: SessionKind) -> Self {
        let harness = managed_harness_for_kind(kind).expect("managed harness");
        Self {
            descriptor: harness.descriptor(),
            send_count: 0,
        }
    }
}

impl ManagedHarnessConformanceDriver for DeterministicHarnessDriver {
    fn descriptor(&self) -> &'static HarnessDescriptor {
        self.descriptor
    }

    fn preflight(&mut self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.descriptor.preflight.command.is_empty());
        anyhow::ensure!(!self.descriptor.preflight.auth_guidance.is_empty());
        Ok(())
    }

    fn start_and_initialize(&mut self) -> anyhow::Result<Vec<HarnessEffect>> {
        Ok(vec![
            HarnessEffect::Initialized {
                native_session_id: format!("{}-native-thread", self.descriptor.provider_key),
                model: Some("deterministic-model".to_owned()),
            },
            HarnessEffect::Ready,
            HarnessEffect::CapabilitiesObserved(vec!["deterministic-native".to_owned()]),
        ])
    }

    fn send(&mut self, delivery: ArchcarInputDelivery) -> anyhow::Result<Vec<HarnessEffect>> {
        self.send_count += 1;
        let input_id = match delivery {
            ArchcarInputDelivery::Auto => {
                format!("{}-auto-{}", self.descriptor.provider_key, self.send_count)
            }
            ArchcarInputDelivery::Immediate => {
                format!(
                    "{}-immediate-{}",
                    self.descriptor.provider_key, self.send_count
                )
            }
        };
        Ok(vec![
            HarnessEffect::TurnStarted {
                local_input_id: input_id.clone(),
            },
            HarnessEffect::InputAcknowledged {
                local_input_id: input_id.clone(),
            },
            HarnessEffect::ProviderEvent(provider_event(
                self.descriptor.provider_key,
                self.send_count,
            )),
            HarnessEffect::TurnCompleted {
                local_input_id: input_id,
                status: HarnessTurnStatus::Success,
            },
        ])
    }

    fn set_controls(&mut self) -> anyhow::Result<Vec<HarnessEffect>> {
        Ok(vec![
            HarnessEffect::CapabilitiesObserved(vec!["controls-applied".to_owned()]),
            HarnessEffect::Retry {
                message: "retry".to_owned(),
                delay_ms: Some(1),
            },
            HarnessEffect::RateLimited {
                message: "rate limited".to_owned(),
                retry_after_ms: Some(1),
            },
            HarnessEffect::Fatal("fatal".to_owned()),
        ])
    }

    fn interrupt(&mut self) -> anyhow::Result<Vec<HarnessEffect>> {
        Ok(vec![HarnessEffect::TurnCompleted {
            local_input_id: "interrupted-input".to_owned(),
            status: HarnessTurnStatus::Interrupted,
        }])
    }

    fn crash_and_resume(&mut self, acknowledged: bool) -> anyhow::Result<Vec<HarnessEffect>> {
        if acknowledged {
            Ok(vec![HarnessEffect::Initialized {
                native_session_id: format!("{}-native-thread", self.descriptor.provider_key),
                model: None,
            }])
        } else {
            Ok(vec![
                HarnessEffect::Initialized {
                    native_session_id: format!("{}-native-thread", self.descriptor.provider_key),
                    model: None,
                },
                HarnessEffect::InputAcknowledged {
                    local_input_id: "retried-input".to_owned(),
                },
            ])
        }
    }

    fn interact_and_resolve(&mut self) -> anyhow::Result<Vec<HarnessEffect>> {
        Ok(vec![
            HarnessEffect::InteractionRequested(interaction(
                self.descriptor.provider_key,
                ProviderInteractionKind::Permission,
            )),
            HarnessEffect::InteractionRequested(interaction(
                self.descriptor.provider_key,
                ProviderInteractionKind::UserQuestion,
            )),
            HarnessEffect::InteractionRequested(interaction(
                self.descriptor.provider_key,
                ProviderInteractionKind::PlanApproval,
            )),
            HarnessEffect::InteractionResolved {
                interaction_id: format!("{}-interaction", self.descriptor.provider_key),
            },
        ])
    }

    fn kill_and_descendants(&mut self) -> anyhow::Result<Vec<u32>> {
        exercise_tree_kill(|root, _, grace| crate::platform::kill_process_tree(root, grace))
    }
}

#[cfg(any(unix, windows))]
fn exercise_tree_kill(
    kill: impl FnOnce(u32, u32, std::time::Duration) -> crate::platform::TreeKillReport,
) -> anyhow::Result<Vec<u32>> {
    use anyhow::Context;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    struct Fixture {
        root: std::process::Child,
        descendant: Option<u32>,
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            drop(self.root.stdin.take());
            let deadline = Instant::now() + Duration::from_secs(2);
            while matches!(self.root.try_wait(), Ok(None)) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if matches!(self.root.try_wait(), Ok(None) | Err(_)) {
                let _ = self.root.kill();
            }
            let _ = self.root.wait();
            if let Some(pid) = self.descendant {
                let deadline = Instant::now() + Duration::from_secs(2);
                while crate::platform::process_alive(pid) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    let directory = tempfile::tempdir()?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args([
            "--exact",
            "archcar::harness_conformance::isolated_tree_fixture",
            "--ignored",
        ])
        .env("ARCHDUCTOR_TREE_FIXTURE", "root")
        .env("ARCHDUCTOR_TREE_FIXTURE_DIR", directory.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    fixture_process_group(&mut command);
    let mut fixture = Fixture {
        root: command.spawn().context("spawn isolated tree root")?,
        descendant: None,
    };
    let root = fixture.root.id();
    let deadline = Instant::now() + Duration::from_secs(10);
    let descendant = loop {
        if let Some(pid) = std::fs::read_to_string(directory.path().join("descendant"))
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok())
            .filter(|_| directory.path().join("ready").exists())
        {
            break pid;
        }
        anyhow::ensure!(
            fixture.root.try_wait()?.is_none(),
            "tree fixture exited early"
        );
        anyhow::ensure!(
            Instant::now() < deadline,
            "tree fixture did not become ready"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    anyhow::ensure!(descendant > 1 && descendant != root, "invalid fixture pid");
    fixture.descendant = Some(descendant);
    anyhow::ensure!(
        crate::platform::process_alive(root),
        "fixture root is not alive"
    );
    anyhow::ensure!(
        crate::platform::process_alive(descendant),
        "fixture descendant is not alive"
    );
    #[cfg(unix)]
    {
        for pid in [root, descendant] {
            let output = Command::new("ps")
                .args(["-o", "ppid=,pgid=", "-p", &pid.to_string()])
                .output()?;
            let fields = String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .filter_map(|field| field.parse::<u32>().ok())
                .collect::<Vec<_>>();
            anyhow::ensure!(
                output.status.success() && fields.len() == 2 && fields[1] == pid,
                "fixture {pid} is not in its own process group",
            );
            if pid == descendant {
                anyhow::ensure!(fields[0] == root, "fixture is not a direct descendant");
            }
        }
    }

    let report = kill(root, descendant, Duration::from_millis(500));
    let mut survivors = report.survivors;
    if !report.signalled.contains(&root) && !survivors.contains(&root) {
        survivors.push(root);
    }
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let alive = [root, descendant]
            .into_iter()
            .filter(|pid| crate::platform::process_alive(*pid))
            .collect::<Vec<_>>();
        if alive.is_empty() || Instant::now() >= deadline {
            for pid in alive {
                if !survivors.contains(&pid) {
                    survivors.push(pid);
                }
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(survivors)
}

#[cfg(not(any(unix, windows)))]
fn exercise_tree_kill(
    _kill: impl FnOnce(u32, u32, std::time::Duration) -> crate::platform::TreeKillReport,
) -> anyhow::Result<Vec<u32>> {
    anyhow::bail!("process-tree conformance is unsupported on this platform")
}

#[cfg(any(unix, windows))]
fn fixture_process_group(command: &mut std::process::Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0000_0200);
    }
}

#[cfg(any(unix, windows))]
#[test]
#[ignore]
fn isolated_tree_fixture() -> anyhow::Result<()> {
    use std::io::Read;
    use std::process::{Command, Stdio};

    let Ok(mode) = std::env::var("ARCHDUCTOR_TREE_FIXTURE") else {
        return Ok(());
    };
    let directory = std::path::PathBuf::from(
        std::env::var_os("ARCHDUCTOR_TREE_FIXTURE_DIR")
            .ok_or_else(|| anyhow::anyhow!("missing fixture directory"))?,
    );
    if mode == "root" {
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args([
                "--exact",
                "archcar::harness_conformance::isolated_tree_fixture",
                "--ignored",
            ])
            .env("ARCHDUCTOR_TREE_FIXTURE", "descendant")
            .stdin(Stdio::inherit())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        fixture_process_group(&mut command);
        let mut descendant = command.spawn()?;
        std::fs::write(directory.join("descendant"), descendant.id().to_string())?;
        std::io::stdin().read_to_end(&mut Vec::new())?;
        let _ = descendant.wait();
    } else {
        std::fs::write(directory.join("ready"), b"ready")?;
        std::io::stdin().read_to_end(&mut Vec::new())?;
    }
    Ok(())
}

#[cfg(any(unix, windows))]
#[test]
fn tree_fixture_detects_a_descendant_surviving_a_root_only_kill() -> anyhow::Result<()> {
    let descendant_pid = std::cell::Cell::new(0);
    let survivors = exercise_tree_kill(|root, descendant, _| {
        descendant_pid.set(descendant);
        #[cfg(unix)]
        let status = std::process::Command::new("kill")
            .args(["-KILL", "--", &root.to_string()])
            .status();
        #[cfg(windows)]
        let status = std::process::Command::new("taskkill.exe")
            .args(["/PID", &root.to_string(), "/F"])
            .status();
        assert!(status.expect("kill fixture root").success());
        crate::platform::TreeKillReport {
            signalled: vec![root],
            survivors: Vec::new(),
            forced: true,
        }
    })?;
    assert!(
        survivors.contains(&descendant_pid.get()),
        "surviving descendant went undetected: {survivors:?}"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn tree_fixture_cleans_up_after_a_panic() {
    let mut fixture_pids = Vec::new();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = exercise_tree_kill(|root, descendant, _| {
            fixture_pids.push(root);
            fixture_pids.push(descendant);
            panic!("simulate fixture failure");
        });
    }));
    assert!(outcome.is_err());
    assert!(fixture_pids.len() >= 2);
    for pid in fixture_pids {
        assert!(
            !crate::platform::process_alive(pid),
            "fixture {pid} survived cleanup"
        );
    }
}

fn managed_harness_conformance_drivers() -> Vec<Box<dyn ManagedHarnessConformanceDriver>> {
    vec![
        Box::new(DeterministicHarnessDriver::new(SessionKind::CODEX)),
        Box::new(DeterministicHarnessDriver::new(SessionKind::CLAUDE)),
    ]
}

fn provider_event(provider_key: &str, sequence: u64) -> ProviderEventDraft {
    ProviderEventDraft {
        provider: provider_key.to_owned(),
        provider_event_id: Some(format!("{provider_key}-{sequence}")),
        provider_item_id: Some(format!("item-{sequence}")),
        provider_thread_id: Some(format!("{provider_key}-thread")),
        provider_turn_id: Some(format!("turn-{sequence}")),
        parent_provider_item_id: None,
        parent_provider_thread_id: None,
        workspace_id: None,
        chat_thread_id: Some(42),
        process_id: Some(7),
        phase: ProviderEventPhase::Completed,
        kind: ProviderEventKind::AssistantOutput,
        provider_subtype: Some("assistant".to_owned()),
        provider_sequence: Some(sequence as i64),
        occurred_at_ms: sequence,
        normalized_payload: json!({"title": "Assistant", "body": "ok"}),
        raw_json: json!({"event": sequence}),
        schema_version: 1,
        adapter_version: "conformance-test".to_owned(),
    }
}

fn interaction(provider_key: &str, kind: ProviderInteractionKind) -> ProviderInteractionDraft {
    ProviderInteractionDraft {
        provider_key: provider_key.to_owned(),
        workspace: "berlin".to_owned(),
        thread_id: 42,
        session_id: 7,
        native_session_id: Some(format!("{provider_key}-native-thread")),
        native_id: format!("{provider_key}-{kind:?}"),
        kind,
        title: format!("{kind:?}"),
        detail: "deterministic interaction".to_owned(),
        questions: Vec::new(),
        auto_resolution_ms: None,
        native_request: json!({"kind": format!("{kind:?}")}),
    }
}

#[test]
fn codex_and_claude_implement_contract_v1() {
    for kind in [SessionKind::CODEX, SessionKind::CLAUDE] {
        let harness = managed_harness_for_kind(kind).expect("managed harness");
        assert_eq!(harness.descriptor().contract_version, 1);
        assert_eq!(harness.descriptor().core_features, CORE_HARNESS_FEATURES);
        validate_managed_harness(harness.as_ref()).expect("valid descriptor");
    }
}

/// The two first-party providers are the reference implementations: whatever
/// else joins the registry at a lower tier, these two stay complete.
#[test]
fn codex_and_claude_stay_full_tier() {
    for kind in [SessionKind::CODEX, SessionKind::CLAUDE] {
        let harness = managed_harness_for_kind(kind).expect("managed harness");
        let descriptor = harness.descriptor();
        assert_eq!(
            descriptor.tier(),
            HarnessTier::Full,
            "{} dropped below full tier",
            descriptor.provider_key,
        );
        for feature in ALL_HARNESS_FEATURES {
            assert!(
                descriptor.supports(*feature),
                "{} no longer supports {}",
                descriptor.provider_key,
                feature.as_str(),
            );
        }
    }
}

/// A descriptor that simply forgets a feature would read as unsupported at
/// runtime, which is why registration rejects it rather than inferring intent.
#[test]
fn a_descriptor_missing_an_extended_declaration_is_rejected() {
    let complete = &crate::provider_adapters::codex_app_server::CODEX_MANAGED_HARNESS_DESCRIPTOR;
    for feature in EXTENDED_HARNESS_FEATURES {
        assert!(
            complete
                .extended_features
                .iter()
                .any(|(candidate, _)| candidate == feature),
            "codex is missing an explicit verdict for {}",
            feature.as_str(),
        );
    }
}

/// Tier is computed, not stored, so it cannot claim more than the declarations
/// support.
#[test]
fn tier_follows_the_extended_declarations() {
    let uniform = |support: SupportMode| {
        EXTENDED_HARNESS_FEATURES
            .iter()
            .map(|feature| (*feature, support.clone()))
            .collect::<Vec<_>>()
    };
    let unsupported = SupportMode::Unsupported {
        reason: "not implemented",
    };
    let mut mixed = uniform(unsupported.clone());
    mixed[0].1 = SupportMode::Native;

    assert_eq!(
        descriptor_with(uniform(SupportMode::Native)).tier(),
        HarnessTier::Full
    );
    assert_eq!(
        descriptor_with(uniform(unsupported)).tier(),
        HarnessTier::Basic
    );
    assert_eq!(descriptor_with(mixed).tier(), HarnessTier::Partial);
    // An emulation is still support: it is honest about how, not whether.
    assert_eq!(
        descriptor_with(uniform(SupportMode::Emulated)).tier(),
        HarnessTier::Full
    );
}

/// A partial descriptor reports the specific gap rather than a blanket
/// "unsupported provider", so the UI can grey one control instead of all of
/// them.
#[test]
fn a_partial_descriptor_names_the_features_it_lacks() {
    let mut extended = EXTENDED_HARNESS_FEATURES
        .iter()
        .map(|feature| (*feature, SupportMode::Native))
        .collect::<Vec<_>>();
    extended
        .iter_mut()
        .find(|(feature, _)| *feature == HarnessFeature::Resume)
        .expect("resume is an extended feature")
        .1 = SupportMode::Unsupported {
        reason: "this agent has no session id to resume from",
    };
    let descriptor = descriptor_with(extended);

    assert_eq!(descriptor.tier(), HarnessTier::Partial);
    assert!(!descriptor.supports(HarnessFeature::Resume));
    assert!(descriptor.supports(HarnessFeature::Interrupt));
    // Core features stay supported regardless of the extended declarations.
    assert!(descriptor.supports(HarnessFeature::Preflight));
    assert_eq!(
        descriptor.extended(HarnessFeature::Resume).reason(),
        Some("this agent has no session id to resume from"),
    );
}

/// Builds a real descriptor so the assertions exercise `tier()` itself rather
/// than a copy of its arithmetic.
fn descriptor_with(extended: Vec<(HarnessFeature, SupportMode)>) -> HarnessDescriptor {
    HarnessDescriptor {
        contract_version: 1,
        kind: SessionKind::CODEX,
        provider_key: "fixture",
        display_name: "Fixture",
        default_executable: "fixture",
        preflight: super::harness_contract::HarnessPreflightSpec {
            command: &["fixture", "--version"],
            auth_guidance: "none",
        },
        core_features: CORE_HARNESS_FEATURES,
        extended_features: Box::leak(extended.into_boxed_slice()),
        optional_capabilities: &[],
    }
}

#[cfg(any(unix, windows))]
#[test]
fn managed_harnesses_pass_complete_required_conformance_matrix() -> anyhow::Result<()> {
    for mut driver in managed_harness_conformance_drivers() {
        let report = run_managed_harness_conformance(driver.as_mut())?;
        assert_eq!(report.passed.len(), ALL_HARNESS_FEATURES.len());
        for required in ALL_HARNESS_FEATURES {
            assert!(
                report.passed.contains(required),
                "{} is missing {required:?}",
                report.provider_key,
            );
        }
    }
    Ok(())
}

#[test]
fn surviving_descendants_fail_process_lifecycle_conformance() -> anyhow::Result<()> {
    struct SurvivingDescendantDriver(DeterministicHarnessDriver);

    impl ManagedHarnessConformanceDriver for SurvivingDescendantDriver {
        fn descriptor(&self) -> &'static HarnessDescriptor {
            self.0.descriptor()
        }
        fn preflight(&mut self) -> anyhow::Result<()> {
            self.0.preflight()
        }
        fn start_and_initialize(&mut self) -> anyhow::Result<Vec<HarnessEffect>> {
            self.0.start_and_initialize()
        }
        fn send(&mut self, delivery: ArchcarInputDelivery) -> anyhow::Result<Vec<HarnessEffect>> {
            self.0.send(delivery)
        }
        fn set_controls(&mut self) -> anyhow::Result<Vec<HarnessEffect>> {
            self.0.set_controls()
        }
        fn interrupt(&mut self) -> anyhow::Result<Vec<HarnessEffect>> {
            self.0.interrupt()
        }
        fn crash_and_resume(&mut self, acknowledged: bool) -> anyhow::Result<Vec<HarnessEffect>> {
            self.0.crash_and_resume(acknowledged)
        }
        fn interact_and_resolve(&mut self) -> anyhow::Result<Vec<HarnessEffect>> {
            self.0.interact_and_resolve()
        }
        fn kill_and_descendants(&mut self) -> anyhow::Result<Vec<u32>> {
            Ok(vec![42])
        }
    }

    let mut driver = SurvivingDescendantDriver(DeterministicHarnessDriver::new(SessionKind::CODEX));
    let report = run_managed_harness_conformance(&mut driver)?;
    assert!(!report.passed.contains(&HarnessFeature::ProcessLifecycle));
    Ok(())
}

#[test]
fn optional_goal_support_is_explicit() {
    let codex = managed_harness_for_kind(SessionKind::CODEX).unwrap();
    let claude = managed_harness_for_kind(SessionKind::CLAUDE).unwrap();
    assert_eq!(
        codex.descriptor().optional(HarnessCapability::Goals),
        SupportMode::Native
    );
    assert!(matches!(
        claude.descriptor().optional(HarnessCapability::Goals),
        SupportMode::Unsupported { reason } if !reason.is_empty()
    ));
}

#[test]
fn managed_provider_adapters_stay_isolated() {
    let codex_source = include_str!("../provider_adapters/codex_app_server.rs");
    let claude_source = include_str!("../provider_adapters/claude_stream.rs");

    assert!(!codex_source.contains("claude_stream"));
    assert!(!claude_source.contains("codex_app_server"));
}

#[test]
fn capability_snapshots_include_required_baseline_for_managed_providers() {
    for kind in [SessionKind::CODEX, SessionKind::CLAUDE] {
        let harness = managed_harness_for_kind(kind).expect("managed harness");
        let capabilities = session_harness_capabilities_for_descriptor(
            harness.descriptor(),
            vec!["native-extra".to_owned()],
        );
        let required = CORE_HARNESS_FEATURES
            .iter()
            .map(|feature| feature.as_str().to_owned())
            .collect::<Vec<_>>();

        assert_eq!(capabilities.contract_version, 1);
        assert_eq!(capabilities.required, required);
        assert_eq!(capabilities.tier, "full");
        assert_eq!(capabilities.extended.len(), EXTENDED_HARNESS_FEATURES.len());
        assert_eq!(capabilities.observed_native, vec!["native-extra"]);
        assert_eq!(
            capabilities.optional.len(),
            harness.descriptor().optional_capabilities.len()
        );
    }
}

#[test]
fn claude_reconfigure_controls_require_resume_with_desired_controls() {
    let claude = managed_harness_for_kind(SessionKind::CLAUDE).unwrap();
    let mut adapter = claude
        .create_adapter(adapter_context(Some("claude-session-1")))
        .unwrap();

    assert!(matches!(
        adapter.plan_control(HarnessControl::SetEffort(Some("high".to_owned()))),
        HarnessControlPlan::RestartRequired(DesiredHarnessControls {
            effort: Some(ref effort),
            ..
        }) if effort == "high"
    ));
}

#[test]
fn claude_interaction_resolution_answers_in_band() {
    let claude = managed_harness_for_kind(SessionKind::CLAUDE).unwrap();
    let mut adapter = claude
        .create_adapter(adapter_context(Some("claude-session-1")))
        .unwrap();

    // Claude holds its turn open until the `can_use_tool` request it asked with
    // is answered, so a resolution has to go back over the live transport —
    // restarting the session would strand the ask.
    let plan = adapter.plan_control(HarnessControl::ResolveInteraction {
        native_id: "conformance-interaction".to_owned(),
        resolution: ProviderInteractionResolution::Approve,
    });

    let HarnessControlPlan::NativeWrite(write) = plan else {
        panic!("expected the resolution to be written to the live session");
    };
    let payload: serde_json::Value = serde_json::from_slice(&write.payload).unwrap();
    assert_eq!(payload["type"], "control_response");
    assert_eq!(payload["response"]["request_id"], "conformance-interaction");
    assert_eq!(payload["response"]["response"]["behavior"], "allow");
}

#[test]
fn claude_interrupt_is_in_band_and_keeps_resume_recovery() {
    let claude = managed_harness_for_kind(SessionKind::CLAUDE).unwrap();
    let mut adapter = claude
        .create_adapter(adapter_context(Some("claude-session-1")))
        .unwrap();

    // Stopping a turn must not stop the session. Verified against claude
    // 2.1.329: SIGINT to the process group ends the CLI (exit 0), so the chat's
    // transport died with the turn and every later steer hit a broken pipe.
    // The in-band control request cancels the turn and leaves the CLI up.
    let plan = adapter.plan_control(HarnessControl::Interrupt);
    let HarnessControlPlan::NativeWrite(write) = plan else {
        panic!("expected the interrupt to be written to the live session");
    };
    let payload: serde_json::Value = serde_json::from_slice(&write.payload).unwrap();
    assert_eq!(payload["type"], "control_request");
    assert_eq!(payload["request"]["subtype"], "interrupt");
    assert!(payload["request_id"]
        .as_str()
        .is_some_and(|id| !id.is_empty()));
    assert!(matches!(
        adapter.recovery_plan(HarnessRecoveryCause::InterruptDeadline),
        HarnessRecoveryPlan::RestartAndResume {
            native_session_id,
            ..
        } if native_session_id == "claude-session-1"
    ));
}

#[test]
fn codex_interrupt_uses_native_turn_interrupt_when_active() {
    let codex = managed_harness_for_kind(SessionKind::CODEX).unwrap();
    let mut adapter = codex
        .create_adapter(adapter_context(Some("codex-thread-1")))
        .unwrap();
    adapter
        .observe_native(NativeRecord {
            provider_key: "codex",
            payload: br#"{"method":"turn/started","params":{"turn":{"id":"turn-1"}}}"#.to_vec(),
        })
        .unwrap();

    assert!(matches!(
        adapter.plan_control(HarnessControl::Interrupt),
        HarnessControlPlan::NativeWrite(_)
    ));
}

#[test]
fn shell_stays_outside_the_managed_chat_contract() {
    assert!(managed_harness_for_kind(SessionKind::SHELL).is_none());
}

#[test]
fn managed_adapters_wrap_existing_native_input_formats() {
    let codex = managed_harness_for_kind(SessionKind::CODEX).unwrap();
    let mut codex_adapter = codex
        .create_adapter(adapter_context(Some("codex-thread-1")))
        .unwrap();
    let codex_write = codex_adapter
        .encode_input(input("codex-input", "run tests"))
        .unwrap();
    let codex_payload: Value = serde_json::from_slice(&codex_write.payload).unwrap();
    assert_eq!(codex_write.provider_key, "codex");
    assert_eq!(codex_write.local_input_id.as_deref(), Some("codex-input"));
    assert_eq!(codex_payload["method"], "turn/start");
    assert_eq!(codex_payload["params"]["threadId"], "codex-thread-1");
    assert_eq!(codex_payload["params"]["input"][0]["text"], "run tests");

    let claude = managed_harness_for_kind(SessionKind::CLAUDE).unwrap();
    let mut claude_adapter = claude.create_adapter(adapter_context(None)).unwrap();
    let claude_write = claude_adapter
        .encode_input(input("claude-input", "review changes"))
        .unwrap();
    let claude_payload: Value = serde_json::from_slice(&claude_write.payload).unwrap();
    assert_eq!(claude_write.provider_key, "claude");
    assert_eq!(claude_write.local_input_id.as_deref(), Some("claude-input"));
    assert_eq!(claude_payload["type"], "user");
    assert_eq!(claude_payload["message"]["role"], "user");
    assert_eq!(
        claude_payload["message"]["content"][0]["text"],
        "review changes"
    );
}

#[test]
fn claude_does_not_fake_native_input_acknowledgement() {
    let claude = managed_harness_for_kind(SessionKind::CLAUDE).unwrap();
    let mut adapter = claude.create_adapter(adapter_context(None)).unwrap();
    adapter
        .encode_input(input("claude-input", "review changes"))
        .unwrap();

    let effects = adapter
        .observe_native(NativeRecord {
            provider_key: "claude",
            payload: br#"{"type":"stream_event","session_id":"claude-session-1","event":{"type":"message_start","message":{"id":"message-1"}}}
"#
            .to_vec(),
        })
        .unwrap();

    assert!(effects.iter().any(|effect| matches!(
        effect,
        HarnessEffect::TurnStarted { local_input_id } if local_input_id == "claude-input"
    )));
    assert!(!effects
        .iter()
        .any(|effect| matches!(effect, HarnessEffect::InputAcknowledged { .. })));
}

#[test]
fn codex_steer_preserves_turn_start_input_for_exactly_once_completion() {
    let codex = managed_harness_for_kind(SessionKind::CODEX).unwrap();
    let mut adapter = codex
        .create_adapter(adapter_context(Some("codex-thread-1")))
        .unwrap();
    adapter
        .encode_input(input("turn-input", "run tests"))
        .unwrap();
    adapter
        .observe_native(codex_record(
            r#"{"method":"turn/started","params":{"threadId":"codex-thread-1","turn":{"id":"turn-1"}}}"#,
        ))
        .unwrap();
    adapter
        .encode_input(immediate_input("steer-input", "also run clippy"))
        .unwrap();

    let completion = codex_record(
        r#"{"method":"turn/completed","params":{"threadId":"codex-thread-1","turn":{"id":"turn-1","status":"completed"}}}"#,
    );
    let effects = adapter.observe_native(completion.clone()).unwrap();
    assert!(effects.iter().any(|effect| matches!(
        effect,
        HarnessEffect::TurnCompleted { local_input_id, .. } if local_input_id == "turn-input"
    )));
    assert!(!effects.iter().any(|effect| matches!(
        effect,
        HarnessEffect::TurnCompleted { local_input_id, .. } if local_input_id == "steer-input"
    )));

    let duplicate_effects = adapter.observe_native(completion).unwrap();
    assert!(!duplicate_effects
        .iter()
        .any(|effect| matches!(effect, HarnessEffect::TurnCompleted { .. })));
}

fn adapter_context(native_session_id: Option<&str>) -> HarnessAdapterContext {
    HarnessAdapterContext {
        session_id: 7,
        thread_id: 11,
        workspace: "berlin".to_owned(),
        native_session_id: native_session_id.map(ToOwned::to_owned),
        controls: DesiredHarnessControls::default(),
    }
}

fn input(local_input_id: &str, content: &str) -> HarnessInput {
    HarnessInput {
        local_input_id: local_input_id.to_owned(),
        content: content.to_owned(),
        visible_content: None,
        kind: ArchcarInputKind::User,
        delivery: ArchcarInputDelivery::Auto,
    }
}

fn immediate_input(local_input_id: &str, content: &str) -> HarnessInput {
    HarnessInput {
        delivery: ArchcarInputDelivery::Immediate,
        ..input(local_input_id, content)
    }
}

fn codex_record(payload: &str) -> NativeRecord {
    NativeRecord {
        provider_key: "codex",
        payload: format!("{payload}\n").into_bytes(),
    }
}
