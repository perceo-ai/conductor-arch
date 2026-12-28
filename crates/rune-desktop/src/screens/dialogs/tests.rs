//! The four dialogs: drawn in dark and light, with a validation error and
//! while busy; what each sends to the daemon; what a refusal does.

use archductor_core::archcar::protocol::{
    AgentProviderSummary, ArchcarChatThread, ArchcarEvent, ArchcarLinkedDirectory, ArchcarRequest,
    ArchcarResponse,
};
use rune::{Key, Mods};

use super::form::Submit;
use super::picker::Fetch;
use super::{Dialog, add_repository, background_task, new_workspace, open, workspace_actions};
use crate::os::github::{GithubRepository, WorkItem, WorkKind};
use crate::strings::dialogs as copy;
use crate::testing::{FakeDaemon, Harness, Node, fixtures};

const REFUSAL: &str = "the daemon said no";

fn agent(key: &str, name: &str, managed: bool, tier: &str) -> AgentProviderSummary {
    AgentProviderSummary {
        provider_key: key.to_owned(),
        display_name: name.to_owned(),
        default_command: key.to_owned(),
        launchable: true,
        managed,
        tier: tier.to_owned(),
        auth_guidance: String::new(),
    }
}

/// A daemon with the fixtures, three agents, two branches and one link.
pub fn daemon() -> FakeDaemon {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| match request {
        ArchcarRequest::ListAgentProviders => Some(ArchcarResponse::AgentProviders {
            providers: vec![
                agent("claude", "Claude", true, "full"),
                agent("codex", "Codex", true, "full"),
                agent("gemini", "Gemini", true, "partial"),
                agent("shell", "Terminal", false, "none"),
            ],
        }),
        ArchcarRequest::ListRepositoryBranches { repository } => {
            Some(ArchcarResponse::RepositoryBranches {
                repository: repository.clone(),
                branches: vec!["main".to_owned(), "release".to_owned()],
            })
        }
        ArchcarRequest::ListLinkedDirectories { workspace } => {
            Some(ArchcarResponse::LinkedDirectories {
                workspace: workspace.clone(),
                directories: vec![ArchcarLinkedDirectory {
                    target_workspace: "daemon-logs".to_owned(),
                    link_path: "/work/sidebar-polish/.links/daemon-logs".to_owned(),
                    created_at: "1766400000".to_owned(),
                }],
            })
        }
        _ => None,
    });
    daemon
}

/// Tall enough to show the whole workspace-actions dialog without
/// scrolling, so every button in it can be pressed.
const TALL: (f32, f32) = (1280.0, 1040.0);

fn start(dark: bool, dialog: Dialog) -> Harness {
    start_sized(dark, dialog, None)
}

fn start_sized(dark: bool, dialog: Dialog, size: Option<(f32, f32)>) -> Harness {
    let builder = Harness::builder().daemon(daemon());
    let builder = match size {
        Some((width, height)) => builder.size(width, height),
        None => builder,
    };
    let builder = if dark { builder } else { builder.light() };
    let mut harness = builder.start();
    harness.change(|app| open(app, dialog, None));
    harness
}

fn add_repository() -> Dialog {
    Dialog::AddRepository
}

fn new_workspace() -> Dialog {
    Dialog::NewWorkspace {
        repository: "conductor".to_owned(),
    }
}

fn workspace_actions() -> Dialog {
    Dialog::WorkspaceActions {
        workspace: "sidebar-polish".to_owned(),
    }
}

fn background_task() -> Dialog {
    Dialog::BackgroundTask {
        repository: "conductor".to_owned(),
    }
}

/// Answer every request `wanted` picks out with `response`.
fn answer(
    harness: &Harness,
    wanted: fn(&ArchcarRequest) -> bool,
    response: impl Fn() -> ArchcarResponse + Send + 'static,
) {
    harness
        .daemon
        .respond(move |request| wanted(request).then(&response));
}

/// Answer as a daemon older than the request does.
fn not_known(harness: &Harness, asks: fn(&ArchcarRequest) -> bool) {
    harness.daemon.respond(move |request| {
        asks(request).then(|| ArchcarResponse::Error {
            message: "unknown variant `start_workspace`, expected one of".to_owned(),
        })
    });
}

fn refuse(harness: &Harness, wanted: fn(&ArchcarRequest) -> bool) {
    answer(harness, wanted, || ArchcarResponse::Error {
        message: REFUSAL.to_owned(),
    });
}

/// The last request sent that `wanted` picks out.
fn sent(harness: &Harness, wanted: fn(&ArchcarRequest) -> bool) -> Option<ArchcarRequest> {
    harness
        .daemon
        .requests()
        .into_iter()
        .rev()
        .find(wanted)
}

fn count(harness: &Harness, wanted: fn(&ArchcarRequest) -> bool) -> usize {
    harness
        .daemon
        .requests()
        .iter()
        .filter(|request| wanted(request))
        .count()
}

fn is_inventory_read(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::ListWorkspaces)
}

fn repositories() -> Vec<GithubRepository> {
    ["ada/tokyo", "ada/lisbon", "grace/compiler"]
        .into_iter()
        .map(|full_name| {
            let (owner, name) = full_name.split_once('/').unwrap_or_default();
            GithubRepository {
                full_name: full_name.to_owned(),
                name: name.to_owned(),
                owner: owner.to_owned(),
                ssh_url: format!("git@github.com:{full_name}.git"),
                web_url: format!("https://github.com/{full_name}"),
                pushed_at: "2026-12-20T10:00:00Z".to_owned(),
                avatar_url: None,
            }
        })
        .collect()
}

fn work() -> Vec<WorkItem> {
    vec![
        WorkItem {
            kind: WorkKind::Issue,
            number: 12,
            title: "Sidebar loses its width".to_owned(),
            updated_at: "2026-12-20T10:00:00Z".to_owned(),
            author: "ada".to_owned(),
        },
        WorkItem {
            kind: WorkKind::PullRequest,
            number: 31,
            title: "Tidy the daemon logs".to_owned(),
            updated_at: "2026-12-19T10:00:00Z".to_owned(),
            author: "grace".to_owned(),
        },
    ]
}

fn show_clone(harness: &mut Harness) {
    harness.change(|app| {
        add_repository::update(app, add_repository::Msg::Show(add_repository::Source::Clone));
        if let Some(form) = add_repository::form_mut(app) {
            form.repositories = Fetch::Ready(repositories());
        }
    });
}

fn show_source(harness: &mut Harness, source: new_workspace::Source) {
    harness.change(|app| {
        new_workspace::update(app, new_workspace::Msg::Show(source));
        if let Some(form) = new_workspace::form_mut(app) {
            form.work = Fetch::Ready(work());
        }
    });
}

fn shot(harness: &mut Harness, name: &str, mode: &str) {
    assert!(harness.snapshot(&format!("dialogs-{name}-{mode}")).exists());
    harness.assert_accessible();
}

const MODES: [(bool, &str); 2] = [(true, "dark"), (false, "light")];

// ---- Pictures ----

#[test]
fn add_repository_renders_in_each_mode() {
    for (dark, mode) in MODES {
        let mut harness = start(dark, add_repository());
        shot(&mut harness, "add-repository-local", mode);
        harness.click("add-repository-submit");
        shot(&mut harness, "add-repository-local-invalid", mode);
        show_clone(&mut harness);
        harness.click("add-repository-picker-row-ada/tokyo");
        shot(&mut harness, "add-repository-clone", mode);
        harness.change(|app| {
            if let Some(form) = add_repository::form_mut(app) {
                form.submit = Submit::Busy;
            }
        });
        shot(&mut harness, "add-repository-clone-busy", mode);
    }
}

#[test]
fn new_workspace_renders_in_each_mode() {
    use new_workspace::Source;
    for (dark, mode) in MODES {
        let mut harness = start(dark, new_workspace());
        shot(&mut harness, "new-workspace-prompt", mode);
        show_source(&mut harness, Source::Branch);
        shot(&mut harness, "new-workspace-branch", mode);
        show_source(&mut harness, Source::Github);
        harness.click("new-workspace-submit");
        shot(&mut harness, "new-workspace-github-invalid", mode);
        show_source(&mut harness, Source::Linear);
        harness.click("new-workspace-submit");
        shot(&mut harness, "new-workspace-linear-invalid", mode);
        harness.change(|app| {
            if let Some(form) = new_workspace::form_mut(app) {
                form.invalid = None;
                form.submit = Submit::Busy;
            }
        });
        shot(&mut harness, "new-workspace-linear-busy", mode);
        harness.change(|app| {
            if let Some(form) = new_workspace::form_mut(app) {
                form.submit = Submit::Failed(REFUSAL.to_owned());
            }
        });
        shot(&mut harness, "new-workspace-linear-refused", mode);
    }
}

#[test]
fn workspace_actions_renders_in_each_mode() {
    for (dark, mode) in MODES {
        let mut harness = start_sized(dark, workspace_actions(), Some(TALL));
        shot(&mut harness, "workspace-actions-whole", mode);
        let mut harness = start(dark, workspace_actions());
        shot(&mut harness, "workspace-actions", mode);
        harness.click("workspace-actions-branch-create");
        shot(&mut harness, "workspace-actions-invalid", mode);
        harness.change(|app| {
            if let Some(form) = workspace_actions::form_mut(app) {
                form.invalid = None;
                form.busy = Some(workspace_actions::Action::CreateBranch);
            }
        });
        shot(&mut harness, "workspace-actions-busy", mode);
    }
}

#[test]
fn background_task_renders_in_each_mode() {
    for (dark, mode) in MODES {
        let mut harness = start(dark, background_task());
        shot(&mut harness, "background-task", mode);
        harness.click("background-task-submit");
        shot(&mut harness, "background-task-invalid", mode);
        harness.click("background-task-pull-request");
        harness.change(|app| {
            if let Some(form) = background_task::form_mut(app) {
                form.invalid = None;
                form.submit = Submit::Busy;
            }
        });
        shot(&mut harness, "background-task-busy", mode);
    }
}

// ---- The element tree ----

#[test]
fn the_source_cards_are_a_radio_group() {
    let harness = start(true, new_workspace());
    let tree = harness.dump_tree("dialogs-new-workspace");
    let group = tree.find("new-workspace-source").expect("the source group");
    assert_eq!(group.role, "radio-group");
    let radios = group
        .walk()
        .filter(|node| node.role == "radio-button")
        .count();
    assert_eq!(radios, new_workspace::Source::ALL.len());
    let prompt = tree
        .find("new-workspace-source-prompt")
        .expect("the prompt card");
    assert!(prompt.has_state("checked"));
}

/// Electron drew the four sources as a two-by-two grid of equal cards, not
/// as a list of radio rows.
#[test]
fn the_source_cards_sit_two_by_two() {
    let mut harness = start(true, new_workspace());
    let card = |harness: &Harness, slug: &str| {
        harness
            .rect(&format!("new-workspace-source-{slug}"))
            .unwrap_or_else(|| panic!("no {slug} card"))
    };
    let [prompt, branch, github, linear] =
        ["prompt", "branch", "github", "linear"].map(|slug| card(&harness, slug));
    // Two rows of two: each pair shares a line, the second row sits below.
    assert!((prompt[1] - branch[1]).abs() < 0.5, "{prompt:?} {branch:?}");
    assert!((github[1] - linear[1]).abs() < 0.5, "{github:?} {linear:?}");
    assert!(github[1] >= prompt[1] + prompt[3], "{prompt:?} {github:?}");
    assert!(branch[0] >= prompt[0] + prompt[2], "{prompt:?} {branch:?}");
    // One column each, and the cards of a row are one size.
    assert!((prompt[0] - github[0]).abs() < 0.5, "{prompt:?} {github:?}");
    assert!((branch[0] - linear[0]).abs() < 0.5, "{branch:?} {linear:?}");
    for other in [branch, github, linear] {
        assert!((prompt[2] - other[2]).abs() < 0.5, "{prompt:?} {other:?}");
    }
    assert!((prompt[3] - branch[3]).abs() < 0.5, "{prompt:?} {branch:?}");
    // The grid fills the dialog's width, as the fields below it do.
    let task = harness.rect("new-workspace-task").expect("the task field");
    assert!((prompt[0] - task[0]).abs() < 0.5, "{prompt:?} {task:?}");
    let right = |rect: [f32; 4]| rect[0] + rect[2];
    assert!((right(branch) - right(task)).abs() < 0.5, "{branch:?} {task:?}");
    // A card is still how a source is picked.
    harness.click("new-workspace-source-branch");
    assert!(harness.has("new-workspace-name"));
    let tree = harness.dump_tree("dialogs-new-workspace-branch-picked");
    let picked = tree
        .find("new-workspace-source-branch")
        .expect("the branch card");
    assert!(picked.has_state("checked"));
}

/// The agent and model the open dialog would send a first message to.
fn first_message_agent(harness: &mut Harness) -> Option<(String, Option<String>)> {
    let mut shown = None;
    harness.change(|app| {
        shown = new_workspace::form(app)
            .and_then(|form| new_workspace::first_message_agent(app, form));
    });
    shown
}

/// The exact model is picked in the dialog, and it is the one the first
/// message's session starts on.
#[test]
fn a_prompt_runs_on_the_model_picked_in_the_dialog() {
    use crate::domain::models;
    let mut harness = start(true, new_workspace());
    assert!(harness.has("new-workspace-agent-trigger"));
    assert!(!harness.has("new-workspace-model-trigger"), "one select, not two");
    // Untouched, the dialog shows and sends the agent's default.
    let shown = first_message_agent(&mut harness);
    let default = models::default_model("claude").map(|model| model.id.clone());
    assert_eq!(shown, Some(("claude".to_owned(), default.clone())));
    let other = models::models("claude")
        .iter()
        .map(|model| model.id.clone())
        .find(|id| Some(id) != default.as_ref())
        .expect("claude offers more than one model");
    harness.click("new-workspace-agent-trigger");
    harness.click(&format!(
        "new-workspace-agent-option-{}",
        crate::ui::agent_model_choice_id("claude", Some(&other))
    ));
    answer(&harness, is_start, || ArchcarResponse::WorkspaceStarted {
        name: "new-one".to_owned(),
        thread_id: Some(7),
    });
    harness.type_into("new-workspace-task", "Fix the sidebar width");
    harness.click("new-workspace-submit");
    let started = sent(&harness, is_start);
    let Some(ArchcarRequest::StartWorkspace { first_message, .. }) = started else {
        panic!("the workspace was not started: {started:?}");
    };
    assert_eq!(first_message.and_then(|message| message.model), Some(other));
}

/// One list holds every agent's models: picking a model of another agent
/// changes the agent with it.
#[test]
fn picking_another_agents_model_changes_the_agent_too() {
    use crate::domain::models;
    let mut harness = start(true, new_workspace());
    let codex = models::models("codex")
        .last()
        .map(|model| model.id.clone())
        .expect("codex offers models");
    let picked = codex.clone();
    harness.change(move |app| {
        let pick = new_workspace::Msg::Pick {
            agent: "codex".to_owned(),
            model: Some(picked),
        };
        new_workspace::update(app, pick);
    });
    assert_eq!(
        first_message_agent(&mut harness),
        Some(("codex".to_owned(), Some(codex)))
    );
}

#[test]
fn an_error_is_tied_to_its_field() {
    let mut harness = start(true, add_repository());
    harness.click("add-repository-submit");
    let tree = harness.dump_tree("dialogs-add-repository-invalid");
    let path = tree.find("add-repository-path").expect("the path field");
    let input = path
        .walk()
        .find(|node| node.role == "text-input")
        .expect("the path input");
    assert!(input.has_state("invalid"));
    assert_eq!(
        input.description.as_deref(),
        Some(copy::add_repository::PATH_NEEDED)
    );
    assert!(harness.has_text(copy::add_repository::PATH_NEEDED));
    harness.assert_accessible();
}

/// The name a screen reader says for the text input inside `field`.
fn input_name(field: &Node) -> Option<&str> {
    field
        .walk()
        .find(|node| node.role == "text-input")
        .and_then(|node| node.name.as_deref())
}

#[test]
fn the_search_inputs_have_labels() {
    let mut harness = start(true, add_repository());
    show_clone(&mut harness);
    let tree = harness.dump_tree("dialogs-add-repository-clone");
    let search = tree
        .find("add-repository-picker-search")
        .expect("the repository search");
    assert_eq!(input_name(search), Some(copy::add_repository::SEARCH));

    let mut harness = start(true, new_workspace());
    show_source(&mut harness, new_workspace::Source::Github);
    let tree = harness.dump_tree("dialogs-new-workspace-github");
    let search = tree
        .find("new-workspace-work-search")
        .expect("the issue search");
    assert_eq!(input_name(search), Some(copy::new_workspace::SEARCH));
}

// ---- Add repository ----

fn is_add(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::AddRepository { .. })
}

fn is_clone(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::CloneRepository { .. })
}

fn added() -> ArchcarResponse {
    ArchcarResponse::RepositoryAdded {
        name: "tokyo".to_owned(),
    }
}

#[test]
fn enter_adds_the_folder_and_reads_the_inventory_again() {
    let mut harness = start(true, add_repository());
    answer(&harness, is_add, added);
    let reads = count(&harness, is_inventory_read);
    harness.type_into("add-repository-path", "/home/ada/code/tokyo");
    harness.press(Key::Enter, Mods::default());
    assert_eq!(
        sent(&harness, is_add),
        Some(ArchcarRequest::AddRepository {
            path: "/home/ada/code/tokyo".to_owned(),
            name: None,
            remote_name: None,
            default_branch: None,
            workspace_parent: None,
        })
    );
    assert!(!harness.has("add-repository-submit"));
    assert!(count(&harness, is_inventory_read) > reads);
    assert!(harness.has_text(copy::add_repository::ADDED));
}

#[test]
fn an_empty_path_is_not_sent() {
    let mut harness = start(true, add_repository());
    harness.click("add-repository-submit");
    assert_eq!(sent(&harness, is_add), None);
    assert!(harness.has_text(copy::add_repository::PATH_NEEDED));
}

#[test]
fn a_refused_add_shows_inline_and_keeps_what_was_typed() {
    let mut harness = start(true, add_repository());
    refuse(&harness, is_add);
    harness.type_into("add-repository-path", "/nowhere");
    harness.click("add-repository-submit");
    assert!(harness.has("add-repository-failure"));
    assert!(harness.has_text(REFUSAL));
    assert!(harness.has_text("/nowhere"));
    let tree = harness.tree();
    let failure = tree.find("add-repository-failure").expect("the failure");
    assert_eq!(failure.role, "alert");
}

#[test]
fn escape_cancels_without_sending() {
    let mut harness = start(true, add_repository());
    harness.type_into("add-repository-path", "/home/ada/code/tokyo");
    harness.press(Key::Escape, Mods::default());
    assert!(!harness.has("add-repository-submit"));
    assert_eq!(sent(&harness, is_add), None);
}

#[test]
fn a_picked_repository_is_cloned_into_the_chosen_folder() {
    let mut harness = start(true, add_repository());
    answer(&harness, is_clone, added);
    show_clone(&mut harness);
    harness.click("add-repository-submit");
    assert_eq!(sent(&harness, is_clone), None);
    assert!(harness.has_text(copy::add_repository::REPOSITORY_NEEDED));

    harness.type_into("add-repository-picker-search", "tok");
    assert!(harness.has("add-repository-picker-row-ada/tokyo"));
    assert!(!harness.has("add-repository-picker-row-ada/lisbon"));
    harness.click("add-repository-picker-row-ada/tokyo");
    harness.type_into("add-repository-destination", "/home/ada/code");
    harness.press(Key::Enter, Mods::default());
    assert_eq!(
        sent(&harness, is_clone),
        Some(ArchcarRequest::CloneRepository {
            url: "git@github.com:ada/tokyo.git".to_owned(),
            dest: "/home/ada/code/tokyo".to_owned(),
            name: None,
        })
    );
}

// ---- New workspace ----

fn is_create(request: &ArchcarRequest) -> bool {
    matches!(
        request,
        ArchcarRequest::CreateWorkspace { .. }
            | ArchcarRequest::CreateWorkspaceFromIssue { .. }
            | ArchcarRequest::CreateWorkspaceFromPullRequest { .. }
            | ArchcarRequest::CreateWorkspaceFromLinear { .. }
    )
}

fn created() -> ArchcarResponse {
    ArchcarResponse::WorkspaceCreated {
        name: "new-one".to_owned(),
        warning: None,
    }
}

#[test]
fn a_branch_workspace_sends_what_was_typed() {
    let mut harness = start(true, new_workspace());
    answer(&harness, is_create, created);
    show_source(&mut harness, new_workspace::Source::Branch);
    harness.type_into("new-workspace-name", "tidy-up");
    harness.type_into("new-workspace-branch", "ada/tidy-up");
    harness.type_into("new-workspace-base", "release");
    harness.press(Key::Enter, Mods::default());
    assert_eq!(
        sent(&harness, is_create),
        Some(ArchcarRequest::CreateWorkspace {
            repository: "conductor".to_owned(),
            name: "tidy-up".to_owned(),
            branch: "ada/tidy-up".to_owned(),
            base_ref: Some("release".to_owned()),
        })
    );
    assert!(!harness.has("new-workspace-submit"));
    assert!(harness.has_text(copy::new_workspace::CREATED));
}

fn is_start(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::StartWorkspace { .. })
}

#[test]
fn a_prompt_opens_the_workspace_with_one_request() {
    let mut harness = start(true, new_workspace());
    answer(&harness, is_start, || ArchcarResponse::WorkspaceStarted {
        name: "new-one".to_owned(),
        thread_id: Some(7),
    });
    harness.type_into("new-workspace-task", "Fix the sidebar width");
    harness.click("new-workspace-submit");
    let Some(ArchcarRequest::StartWorkspace {
        repository,
        name,
        first_message: Some(message),
        ..
    }) = sent(&harness, is_start)
    else {
        panic!("the workspace was not started");
    };
    assert_eq!((repository.as_str(), name.as_str()), ("conductor", ""));
    assert_eq!(message.text, "Fix the sidebar width");
    assert_eq!(message.kind.as_str(), "claude");
    assert!(message.model.is_some());
    assert_eq!(sent(&harness, is_create), None, "nothing else is asked");
    assert!(!harness.has("new-workspace-submit"));
    assert!(!harness.has_text(copy::new_workspace::FIRST_MESSAGE_NOT_SENT));
}

/// The service went away in the middle of the request, or its answer did.
#[test]
fn a_lost_answer_is_asked_for_again_under_the_same_name() {
    let mut harness = start(true, new_workspace());
    not_known(&harness, is_start);
    answer(
        &harness,
        |request| matches!(request, ArchcarRequest::GetDiskCare),
        || ArchcarResponse::Error {
            message: REFUSAL.to_owned(),
        },
    );
    harness.type_into("new-workspace-task", "Fix the sidebar width");
    harness.click("new-workspace-submit");
    harness.click("new-workspace-submit");
    harness.type_into("new-workspace-task", "Fix it all: ");
    harness.click("new-workspace-submit");
    let names: Vec<_> = harness
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::StartWorkspace { request_id, .. } => request_id,
            _ => None,
        })
        .collect();
    assert_eq!(names.len(), 6, "each press asks, and asks again");
    assert!(names[..4].iter().all(|name| *name == names[0]));
    assert_ne!(names[4], names[0], "a changed form is a new request");
    assert_eq!(sent(&harness, is_create), None, "nothing is made twice");
}

#[test]
fn an_older_machine_creates_the_workspace_then_gets_the_first_message() {
    let mut harness = start(true, new_workspace());
    not_known(&harness, |request| {
        is_start(request) || matches!(request, ArchcarRequest::GetDiskCare)
    });
    answer(&harness, is_create, created);
    harness.daemon.respond(|request| match request {
        ArchcarRequest::CreateChatThread { provider, .. } => {
            Some(ArchcarResponse::ChatThreadCreated {
                thread: ArchcarChatThread {
                    id: 7,
                    provider: provider.clone(),
                    title: String::new(),
                    status: "idle".to_owned(),
                    model: None,
                    effort_mode: None,
                    fast_mode: false,
                    updated_at: "1766400000".to_owned(),
                    archived_at: None,
                },
            })
        }
        ArchcarRequest::EnsureChatThreadSession { .. } | ArchcarRequest::QueueChatInput { .. } => {
            Some(ArchcarResponse::Ack)
        }
        _ => None,
    });
    harness.type_into("new-workspace-task", "Fix the sidebar width");
    harness.click("new-workspace-submit");
    assert_eq!(
        sent(&harness, is_create),
        Some(ArchcarRequest::CreateWorkspace {
            repository: "conductor".to_owned(),
            name: String::new(),
            branch: String::new(),
            base_ref: None,
        })
    );
    let queued = sent(&harness, |request| {
        matches!(request, ArchcarRequest::QueueChatInput { .. })
    });
    let Some(ArchcarRequest::QueueChatInput {
        thread_id, input, ..
    }) = queued
    else {
        panic!("no first message was queued: {queued:?}");
    };
    assert_eq!((thread_id, input.as_str()), (7, "Fix the sidebar width"));
    let thread = sent(&harness, |request| {
        matches!(request, ArchcarRequest::CreateChatThread { .. })
    });
    assert!(
        matches!(&thread, Some(ArchcarRequest::CreateChatThread { workspace, provider, .. })
            if workspace == "new-one" && provider == "claude"),
        "{thread:?}"
    );
}

#[test]
fn an_issue_and_a_pull_request_each_send_their_own_request() {
    let mut harness = start(true, new_workspace());
    answer(&harness, is_create, created);
    show_source(&mut harness, new_workspace::Source::Github);
    harness.click("new-workspace-submit");
    assert_eq!(sent(&harness, is_create), None);
    assert!(harness.has_text(copy::new_workspace::WORK_NEEDED));

    harness.click("new-workspace-work-row-issue-12");
    harness.click("new-workspace-submit");
    assert!(
        matches!(
            sent(&harness, is_create),
            Some(ArchcarRequest::CreateWorkspaceFromIssue { repository, issue_number: 12, .. })
                if repository == "conductor"
        ),
        "{:?}",
        sent(&harness, is_create)
    );

    harness.change(|app| open(app, new_workspace(), None));
    show_source(&mut harness, new_workspace::Source::Github);
    harness.click("new-workspace-work-row-pull-request-31");
    harness.click("new-workspace-submit");
    assert!(
        matches!(
            sent(&harness, is_create),
            Some(ArchcarRequest::CreateWorkspaceFromPullRequest { pr_number: 31, .. })
        ),
        "{:?}",
        sent(&harness, is_create)
    );
}

#[test]
fn a_refused_linear_issue_shows_inline_and_keeps_the_identifier() {
    let mut harness = start(true, new_workspace());
    refuse(&harness, is_create);
    show_source(&mut harness, new_workspace::Source::Linear);
    harness.type_into("new-workspace-issue", "ENG-123");
    harness.press(Key::Enter, Mods::default());
    assert!(
        matches!(
            sent(&harness, is_create),
            Some(ArchcarRequest::CreateWorkspaceFromLinear { issue_id, .. }) if issue_id == "ENG-123"
        ),
        "{:?}",
        sent(&harness, is_create)
    );
    assert!(harness.has("new-workspace-failure"));
    assert!(harness.has_text(REFUSAL));
    assert!(harness.has_text("ENG-123"));
    harness.press(Key::Escape, Mods::default());
    assert!(!harness.has("new-workspace-submit"));
}

// ---- Workspace actions ----

fn is_change(request: &ArchcarRequest) -> bool {
    matches!(
        request,
        ArchcarRequest::RenameWorkspace { .. }
            | ArchcarRequest::DuplicateWorkspace { .. }
            | ArchcarRequest::CreateBranch { .. }
            | ArchcarRequest::CheckoutBranch { .. }
            | ArchcarRequest::RenameWorkspaceBranch { .. }
            | ArchcarRequest::DeleteBranch { .. }
            | ArchcarRequest::LinkWorkspaceDirectory { .. }
            | ArchcarRequest::UnlinkWorkspaceDirectory { .. }
            | ArchcarRequest::SetDefaultAgentProvider { .. }
            | ArchcarRequest::ArchiveWorkspace { .. }
            | ArchcarRequest::RestoreWorkspace { .. }
            | ArchcarRequest::DeleteWorkspace { .. }
    )
}

fn actions() -> Harness {
    let harness = start_sized(true, workspace_actions(), Some(TALL));
    answer(&harness, is_change, || ArchcarResponse::Ack);
    harness
}

const WORKSPACE: &str = "sidebar-polish";

#[test]
fn the_branch_buttons_each_send_their_request_and_refresh() {
    let branch = || "ada/next".to_owned();
    let workspace = || WORKSPACE.to_owned();
    let cases = [
        (
            "workspace-actions-branch-create",
            ArchcarRequest::CreateBranch {
                workspace: workspace(),
                branch: branch(),
            },
        ),
        (
            "workspace-actions-branch-checkout",
            ArchcarRequest::CheckoutBranch {
                workspace: workspace(),
                branch: branch(),
            },
        ),
        (
            "workspace-actions-branch-rename",
            ArchcarRequest::RenameWorkspaceBranch {
                workspace: workspace(),
                new_branch: branch(),
            },
        ),
    ];
    for (button, expected) in cases {
        let mut harness = actions();
        let reads = count(&harness, is_inventory_read);
        harness.type_into("workspace-actions-branch", "ada/next");
        harness.click(button);
        assert_eq!(sent(&harness, is_change), Some(expected), "{button}");
        assert!(count(&harness, is_inventory_read) > reads, "{button}");
        // Small changes leave the dialog open for the next one.
        assert!(harness.has("workspace-actions-branch"), "{button}");
    }
}

#[test]
fn deleting_a_branch_asks_first() {
    let mut harness = actions();
    let reads = count(&harness, is_inventory_read);
    harness.type_into("workspace-actions-branch", "ada/old");
    harness.click("workspace-actions-branch-delete");
    assert_eq!(sent(&harness, is_change), None);
    assert!(harness.has_text(&copy::workspace_actions::delete_branch_title("ada/old")));
    harness.click_role("button", copy::workspace_actions::DELETE_BRANCH_CONFIRM);
    assert_eq!(
        sent(&harness, is_change),
        Some(ArchcarRequest::DeleteBranch {
            workspace: WORKSPACE.to_owned(),
            branch: "ada/old".to_owned(),
        })
    );
    assert!(count(&harness, is_inventory_read) > reads);
}

#[test]
fn a_refused_branch_shows_inline_and_keeps_the_field() {
    let mut harness = start(true, workspace_actions());
    refuse(&harness, is_change);
    harness.type_into("workspace-actions-branch", "ada/next");
    harness.press(Key::Enter, Mods::default());
    assert!(matches!(
        sent(&harness, is_change),
        Some(ArchcarRequest::CreateBranch { .. })
    ));
    assert!(harness.has("workspace-actions-branch-failure"));
    assert!(harness.has_text(REFUSAL));
    assert!(harness.has_text("ada/next"));
    // The refusal belongs to the branch section alone.
    assert!(!harness.has("workspace-actions-name-failure"));
}

#[test]
fn an_empty_branch_is_not_sent() {
    let mut harness = actions();
    harness.click("workspace-actions-branch-checkout");
    assert_eq!(sent(&harness, is_change), None);
    assert!(harness.has_text(copy::workspace_actions::BRANCH_NEEDED));
}

#[test]
fn rename_sends_the_new_name_and_closes() {
    let mut harness = actions();
    harness.change(|app| {
        if let Some(form) = workspace_actions::form_mut(app) {
            form.rename = rune::TextEdit::new("sidebar-final");
        }
    });
    harness.click("workspace-actions-rename-go");
    assert_eq!(
        sent(&harness, is_change),
        Some(ArchcarRequest::RenameWorkspace {
            workspace: WORKSPACE.to_owned(),
            new_name: "sidebar-final".to_owned(),
        })
    );
    assert!(!harness.has("workspace-actions-done"));
}

#[test]
fn the_same_name_is_not_sent() {
    let mut harness = actions();
    harness.click("workspace-actions-rename-go");
    assert_eq!(sent(&harness, is_change), None);
    assert!(harness.has_text(copy::workspace_actions::SAME_NAME));
}

#[test]
fn duplicate_sends_the_copy_name() {
    let mut harness = actions();
    harness.click("workspace-actions-duplicate-go");
    assert_eq!(
        sent(&harness, is_change),
        Some(ArchcarRequest::DuplicateWorkspace {
            workspace: WORKSPACE.to_owned(),
            new_name: "sidebar-polish-copy".to_owned(),
            branch: None,
        })
    );
}

#[test]
fn a_folder_is_linked_and_unlinked() {
    let mut harness = actions();
    assert!(harness.has_text("daemon-logs"));
    harness.click("workspace-actions-unlink-daemon-logs");
    assert_eq!(
        sent(&harness, is_change),
        Some(ArchcarRequest::UnlinkWorkspaceDirectory {
            workspace: WORKSPACE.to_owned(),
            target: "daemon-logs".to_owned(),
        })
    );
    harness.change(|app| {
        workspace_actions::update(
            app,
            workspace_actions::Msg::LinkTarget("payments-audit".to_owned()),
        );
    });
    harness.click("workspace-actions-link-go");
    assert_eq!(
        sent(&harness, is_change),
        Some(ArchcarRequest::LinkWorkspaceDirectory {
            workspace: WORKSPACE.to_owned(),
            target: "payments-audit".to_owned(),
        })
    );
}

#[test]
fn the_default_agent_comes_from_the_daemons_list() {
    let mut harness = actions();
    harness.click("workspace-actions-agent-trigger");
    assert!(harness.has("workspace-actions-agent-option-gemini"));
    assert!(harness.has("workspace-actions-agent-option-shell"));
    harness.click("workspace-actions-agent-option-codex");
    harness.click("workspace-actions-agent-go");
    assert_eq!(
        sent(&harness, is_change),
        Some(ArchcarRequest::SetDefaultAgentProvider {
            workspace: WORKSPACE.to_owned(),
            provider: "codex".to_owned(),
        })
    );
}

#[test]
fn archive_asks_only_about_a_waiting_agent_and_delete_always() {
    let mut harness = actions();
    harness.click("workspace-actions-archive");
    assert_eq!(sent(&harness, is_change), None);
    // Its agent waits for an answer, which archiving would cut off.
    harness.click("prompt-confirm");
    assert_eq!(
        sent(&harness, is_change),
        Some(ArchcarRequest::ArchiveWorkspace {
            workspace: WORKSPACE.to_owned(),
            remove_worktree: false,
        })
    );
    assert!(!harness.has("workspace-actions-done"));

    let mut harness = actions();
    harness.click("workspace-actions-delete");
    assert_eq!(sent(&harness, is_change), None);
    assert!(harness.has_text(copy::workspace_actions::DELETE_WARNING));
    harness.click_role("button", copy::workspace_actions::DELETE_CONFIRM);
    assert_eq!(
        sent(&harness, is_change),
        Some(ArchcarRequest::DeleteWorkspace {
            workspace: WORKSPACE.to_owned(),
            remove_worktree: true,
            delete_branch: true,
        })
    );
}

#[test]
fn an_archived_workspace_offers_restore() {
    let mut harness = Harness::builder()
        .daemon(daemon())
        .size(TALL.0, TALL.1)
        .start();
    answer(&harness, is_change, || ArchcarResponse::Ack);
    harness.change(|app| {
        open(
            app,
            Dialog::WorkspaceActions {
                workspace: "shelved-idea".to_owned(),
            },
            None,
        );
    });
    assert!(!harness.has("workspace-actions-archive"));
    harness.click("workspace-actions-restore");
    assert_eq!(
        sent(&harness, is_change),
        Some(ArchcarRequest::RestoreWorkspace {
            workspace: "shelved-idea".to_owned(),
        })
    );
}

#[test]
fn the_dialog_follows_a_rename_made_elsewhere() {
    let mut harness = actions();
    harness.emit(ArchcarEvent::WorkspaceRenamed {
        old_name: WORKSPACE.to_owned(),
        new_name: "sidebar-final".to_owned(),
    });
    harness.type_into("workspace-actions-branch", "ada/next");
    harness.click("workspace-actions-branch-create");
    assert_eq!(
        sent(&harness, is_change),
        Some(ArchcarRequest::CreateBranch {
            workspace: "sidebar-final".to_owned(),
            branch: "ada/next".to_owned(),
        })
    );
}

// ---- Background task ----

fn is_task(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::StartBackgroundTask { .. })
}

#[test]
fn a_background_task_sends_the_task_and_the_choices() {
    let mut harness = start(true, background_task());
    answer(&harness, is_task, || ArchcarResponse::Ack);
    // Only agents that can work unattended are offered.
    assert!(!harness.has("background-task-extra-shell"));
    assert!(!harness.has("background-task-draft"));
    // One list picks the agent and the model together.
    let default = crate::domain::models::default_model("claude").map(|model| model.id.clone());
    let model = crate::domain::models::models("claude")
        .iter()
        .map(|model| model.id.clone())
        .find(|id| Some(id) != default.as_ref())
        .expect("claude offers more than one model");
    harness.click("background-task-agent-trigger");
    harness.click(&format!(
        "background-task-agent-option-{}",
        crate::ui::agent_model_choice_id("claude", Some(&model))
    ));
    harness.type_into("background-task-task", "Add a context tab");
    harness.click("background-task-extra-codex");
    harness.click("background-task-checks");
    harness.click("background-task-pull-request");
    assert!(harness.has("background-task-draft"));
    harness.click("background-task-submit");
    let Some(ArchcarRequest::StartBackgroundTask { input }) = sent(&harness, is_task) else {
        panic!("no background task was started");
    };
    assert_eq!(input.repository, "conductor");
    assert_eq!(input.prompt, "Add a context tab");
    assert_eq!(input.provider, "claude");
    assert_eq!(input.model, Some(model));
    assert!(!input.run_checks);
    assert!(input.open_pr);
    assert!(input.draft_pr);
    let extra: Vec<&str> = input
        .extra_agents
        .iter()
        .map(|agent| agent.provider.as_str())
        .collect();
    assert_eq!(extra, ["codex"]);
    assert!(!harness.has("background-task-submit"));
    assert!(harness.has_text(copy::background_task::STARTED));
}

#[test]
fn a_background_task_needs_a_task() {
    let mut harness = start(true, background_task());
    harness.click("background-task-submit");
    assert_eq!(sent(&harness, is_task), None);
    assert!(harness.has_text(copy::background_task::TASK_NEEDED));
}

#[test]
fn a_refused_background_task_shows_inline_and_keeps_the_task() {
    let mut harness = start(true, background_task());
    refuse(&harness, is_task);
    harness.type_into("background-task-task", "Add a context tab");
    harness.click("background-task-submit");
    assert!(harness.has("background-task-failure"));
    assert!(harness.has_text(REFUSAL));
    assert!(harness.has_text("Add a context tab"));
    harness.press(Key::Escape, Mods::default());
    assert!(!harness.has("background-task-submit"));
}
