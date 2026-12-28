//! A fake daemon that keeps settings files in memory, and the harness
//! started on the settings screen against it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use archductor_core::archcar::protocol::{AgentProviderSummary, ArchcarRequest, ArchcarResponse};
use archductor_core::disk_care::{DiskCareActivity, DiskCarePlan, DiskCareResult, DiskCareStatus};
use archductor_core::keep_awake::{KeepAwakeReason, KeepAwakeStatus};

use crate::screens::settings::repository::{Layer, Scope, Target};
use crate::state::Route;
use crate::testing::{FakeDaemon, Harness, fixtures};

pub const GLOBAL: &str = "# Defaults for every repository.\n\
[scripts]\ntest = \"make test\" # the slow one\n\n\
[customization.workspace_defaults]\nbase_branch = \"main\"\n";

pub const SHARED: &str = "# Kept in the repository.\n\
[scripts]\nsetup = \"pnpm install\"\n\n\
[experimental]\nflag = [1, 2]\n";

const EFFECTIVE: &str = "[scripts]\nrun_mode = \"concurrent\"\n\n\
[customization.workspace_defaults]\nport_block_size = 10\n\n\
[git]\narchive_on_merge = true\n";

/// The settings files the fake daemon holds, by repository and layer.
#[derive(Clone, Default)]
pub struct Files(Arc<Mutex<HashMap<Slot, String>>>);

/// A repository (or none, for every repository) and a layer.
type Slot = (Option<String>, String);

impl Files {
    fn slot(repository: Option<&String>, layer: Option<&String>) -> Slot {
        let layer = match repository {
            Some(_) => layer.cloned().unwrap_or_else(|| "repository".to_owned()),
            None => "global".to_owned(),
        };
        (repository.cloned(), layer)
    }

    pub fn read(&self, repository: Option<&str>, layer: &str) -> String {
        let slot = (repository.map(str::to_owned), layer.to_owned());
        self.0.lock().unwrap().get(&slot).cloned().unwrap_or_default()
    }

    pub fn write(&self, repository: Option<&str>, layer: &str, text: &str) {
        let slot = (repository.map(str::to_owned), layer.to_owned());
        self.0.lock().unwrap().insert(slot, text.to_owned());
    }
}

pub fn provider(key: &str, name: &str) -> AgentProviderSummary {
    AgentProviderSummary {
        provider_key: key.to_owned(),
        display_name: name.to_owned(),
        default_command: key.to_owned(),
        launchable: true,
        managed: true,
        tier: "full".to_owned(),
        auth_guidance: String::new(),
    }
}

/// What a machine says about its disk: 3.9 GB of conversations, 6 GB of logs.
pub fn disk_care(activity: DiskCareActivity, freed_bytes: Option<u64>) -> ArchcarResponse {
    ArchcarResponse::DiskCareStatus {
        status: DiskCareStatus {
            database_bytes: 4_187_593_114,
            log_bytes: 6_442_450_944,
            activity,
            last: freed_bytes.map(|freed_bytes| DiskCareResult {
                finished_at: 1,
                freed_bytes,
                problem: None,
            }),
        },
    }
}

/// What a machine says would go.
pub const fn disk_plan() -> DiskCarePlan {
    DiskCarePlan {
        older_than_days: 30,
        logs: 412,
        log_bytes: 5_368_709_120,
        questions: 38,
        raw_copies: 2_200_000,
    }
}

/// What a machine says about being kept awake.
pub fn keep_awake(enabled: bool, supported: bool) -> ArchcarResponse {
    let reason = match (supported, enabled) {
        (false, _) => KeepAwakeReason::Unsupported,
        (true, false) => KeepAwakeReason::Off,
        (true, true) => KeepAwakeReason::Idle,
    };
    ArchcarResponse::KeepAwakeStatus {
        status: KeepAwakeStatus {
            enabled,
            supported,
            held: false,
            since: None,
            workspaces: Vec::new(),
            reason,
            battery_percent: None,
        },
    }
}

pub fn daemon(files: &Files) -> FakeDaemon {
    files.write(None, "global", GLOBAL);
    files.write(Some("conductor"), "repository", SHARED);
    let files = files.clone();
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    // A healthy machine behind the cards under Machines, Agents and Usage.
    // What follows is asked first, so its answers win where both have one.
    crate::screens::host_setup::tests::respond(&daemon);
    daemon.respond(move |request| match request {
        ArchcarRequest::GetSettingsSource { repository, layer } => {
            let (repository, layer) = Files::slot(repository.as_ref(), layer.as_ref());
            Some(ArchcarResponse::SettingsSource {
                scope: repository.clone().unwrap_or_else(|| "global".to_owned()),
                toml: files.read(repository.as_deref(), &layer),
                layer,
            })
        }
        ArchcarRequest::SaveSettings { repository, layer, toml } => {
            let (repository, layer) = Files::slot(repository.as_ref(), layer.as_ref());
            files.write(repository.as_deref(), &layer, toml.as_str());
            Some(ArchcarResponse::SettingsSaved {
                scope: repository.unwrap_or_else(|| "global".to_owned()),
                layer,
            })
        }
        ArchcarRequest::GetSettings { repository } => Some(ArchcarResponse::Settings {
            scope: repository.clone().unwrap_or_else(|| "global".to_owned()),
            toml: EFFECTIVE.to_owned(),
        }),
        ArchcarRequest::ListPromptPacks { repository } => Some(ArchcarResponse::PromptPacks {
            repository: repository.clone(),
            packs: vec!["default".to_owned(), "strict".to_owned()],
            active: Some("default".to_owned()),
        }),
        ArchcarRequest::SetActivePromptPack { repository, pack } => {
            Some(ArchcarResponse::PromptPacks {
                repository: repository.clone(),
                packs: vec!["default".to_owned(), "strict".to_owned()],
                active: Some(pack.clone()),
            })
        }
        ArchcarRequest::ListAgentProviders => Some(ArchcarResponse::AgentProviders {
            providers: vec![provider("claude", "Claude"), provider("codex", "Codex")],
        }),
        ArchcarRequest::GetAlwaysContinue => {
            Some(ArchcarResponse::AlwaysContinue { enabled: false })
        }
        ArchcarRequest::SetAlwaysContinue { enabled } => {
            Some(ArchcarResponse::AlwaysContinue { enabled: *enabled })
        }
        ArchcarRequest::PlanFreeUpDisk => {
            Some(ArchcarResponse::DiskCarePlan { plan: disk_plan() })
        }
        ArchcarRequest::GetDiskCare => Some(disk_care(DiskCareActivity::Idle, None)),
        ArchcarRequest::GetKeepAwake => Some(keep_awake(true, true)),
        ArchcarRequest::SetKeepAwake { enabled } => Some(keep_awake(*enabled, true)),
        ArchcarRequest::RecoverWorkspaceLifecycleJobs => {
            Some(ArchcarResponse::WorkspaceLifecycleRecovery {
                recovered: 0,
                reconciled_processes: 0,
            })
        }
        _ => None,
    });
    daemon
}

pub fn settings(dark: bool, files: &Files) -> Harness {
    let builder = Harness::builder().route(Route::Settings).daemon(daemon(files));
    let builder = if dark { builder } else { builder.light() };
    builder.start()
}

pub fn conductor(layer: Layer) -> Target {
    Target {
        scope: Scope::Repository("conductor".to_owned()),
        layer,
    }
}

/// Bring the element with this key into view. Rows low on a long page are
/// off screen until scrolled to.
pub fn reveal(harness: &mut Harness, key: &str) {
    let wanted = key.to_owned();
    harness.change_with(move |_, tx| tx.scroll_into_view(wanted));
}

/// Bring the element with this key into view, then click it.
pub fn click(harness: &mut Harness, key: &str) {
    reveal(harness, key);
    harness.click(key);
}

/// The same, then type.
pub fn type_into(harness: &mut Harness, key: &str, text: &str) {
    reveal(harness, key);
    harness.type_into(key, text);
}
