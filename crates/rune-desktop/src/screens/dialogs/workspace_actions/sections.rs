//! The sections of the workspace-actions dialog.

use rune::{El, TextEdit, col, row};
use rune_kit::Field;

use super::{Action, Form, Invalid, Msg, Section, form_mut, update};
use crate::domain::Lifecycle;
use crate::screens::dialogs::form::{self, TextField};
use crate::screens::dialogs::picker::Fetch;
use crate::state::AppState;
use crate::strings::dialogs::{self as shared, workspace_actions as copy};
use crate::theme::{space, typography};
use crate::ui::{Select, Ui, label};

fn run(action: Action) -> impl Fn(&mut AppState) + 'static {
    move |app| update(app, Msg::Run(action.clone()))
}

fn rename_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.rename)
}

fn duplicate_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.duplicate)
}

fn branch_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.branch)
}

/// A section, with what the background service refused shown at its foot.
fn section(
    ui: &Ui,
    form: &Form,
    which: Section,
    slug: &str,
    title: &str,
    detail: Option<&str>,
    mut children: Vec<El>,
) -> El {
    if let Some(reason) = form.failure(which) {
        children.push(form::failure(
            ui,
            &format!("workspace-actions-{slug}-failure"),
            reason,
        ));
    }
    form::section(
        ui,
        &format!("workspace-actions-{slug}"),
        title,
        detail,
        children,
    )
}

/// A field with its button beside it, lined up with the field's box.
fn with_button(field: El, button: El) -> El {
    row()
        .w_full()
        .gap(space::MD)
        .items_end()
        .child(col().grow(1.0).shrink().child(field))
        .child(button)
}

fn buttons(children: Vec<El>) -> El {
    row().w_full().gap(space::MD).wrap().children(children)
}

pub fn name(form: &Form, ui: &Ui) -> El {
    let busy = form.busy.is_some();
    let rename_error = match form.invalid {
        Some(invalid @ (Invalid::RenameBlank | Invalid::RenameUnchanged)) => Some(invalid.words()),
        _ => None,
    };
    let duplicate_error = (form.invalid == Some(Invalid::DuplicateBlank))
        .then_some(Invalid::DuplicateBlank.words());
    let rename = TextField::new("workspace-actions-rename", copy::RENAME_TO, &form.rename)
        .error(rename_error)
        .autofocus()
        .build(ui, rename_lens, run(Action::Rename));
    let duplicate = TextField::new(
        "workspace-actions-duplicate",
        copy::DUPLICATE_AS,
        &form.duplicate,
    )
    .error(duplicate_error)
    .build(ui, duplicate_lens, run(Action::Duplicate));
    section(
        ui,
        form,
        Section::Name,
        "name",
        copy::NAME_SECTION,
        None,
        vec![
            with_button(
                rename,
                form::action(
                    ui,
                    "workspace-actions-rename-go",
                    copy::RENAME,
                    busy,
                    run(Action::Rename),
                ),
            ),
            with_button(
                duplicate,
                form::action(
                    ui,
                    "workspace-actions-duplicate-go",
                    copy::DUPLICATE,
                    busy,
                    run(Action::Duplicate),
                ),
            ),
        ],
    )
}

pub fn branch(form: &Form, ui: &Ui) -> El {
    let busy = form.busy.is_some();
    let error = (form.invalid == Some(Invalid::BranchBlank)).then_some(Invalid::BranchBlank.words());
    // Return creates: it is the one that cannot lose anything.
    let field = TextField::new("workspace-actions-branch", copy::BRANCH, &form.branch)
        .placeholder(copy::BRANCH_PLACEHOLDER)
        .error(error)
        .build(ui, branch_lens, run(Action::CreateBranch));
    let actions = buttons(vec![
        form::action(
            ui,
            "workspace-actions-branch-create",
            copy::CREATE,
            busy,
            run(Action::CreateBranch),
        ),
        form::action(
            ui,
            "workspace-actions-branch-checkout",
            copy::CHECKOUT,
            busy,
            run(Action::CheckoutBranch),
        ),
        form::action(
            ui,
            "workspace-actions-branch-rename",
            copy::RENAME_BRANCH,
            busy,
            run(Action::RenameBranch),
        ),
        form::danger_action(
            ui,
            "workspace-actions-branch-delete",
            copy::DELETE_BRANCH,
            busy,
            run(Action::DeleteBranch),
        ),
    ]);
    section(
        ui,
        form,
        Section::Branch,
        "branch",
        copy::BRANCH_SECTION,
        None,
        vec![field, actions],
    )
}

pub fn links(app: &AppState, form: &Form, ui: &mut Ui) -> El {
    let busy = form.busy.is_some();
    let linked = form.links.items();
    // Any workspace but this one and the ones already linked.
    let others: Vec<&str> = app
        .inventory
        .workspaces()
        .iter()
        .filter(|workspace| workspace.lifecycle != Lifecycle::Deleting)
        .map(|workspace| workspace.name.as_str())
        .filter(|name| *name != form.workspace)
        .filter(|name| !linked.iter().any(|link| link.target_workspace == *name))
        .collect();
    let mut children = Vec::new();
    match &form.links {
        Fetch::Idle | Fetch::Loading => {}
        Fetch::Failed(_) => children.push(form::note(
            ui,
            "workspace-actions-links-unread",
            copy::LINKS_NOT_LOADED,
        )),
        Fetch::Ready(links) if links.is_empty() => {
            children.push(form::note(ui, "workspace-actions-links-none", copy::NO_LINKS));
        }
        Fetch::Ready(links) => children.extend(links.iter().map(|link| {
            let target = link.target_workspace.clone();
            row()
                .w_full()
                .gap(space::MD)
                .items_center()
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .gap(space::HAIR)
                        .child(
                            label(&link.target_workspace, typography::BODY, ui.theme.text.body)
                                .truncate(),
                        )
                        .child(
                            label(&link.link_path, typography::SMALL, ui.theme.text.label)
                                .truncate(),
                        ),
                )
                .child(form::action(
                    ui,
                    &format!("workspace-actions-unlink-{target}"),
                    copy::UNLINK,
                    busy,
                    run(Action::Unlink(target.clone())),
                ))
                .label(copy::unlink(&target))
        })),
    }
    if others.is_empty() {
        children.push(form::note(ui, "workspace-actions-links-no-others", copy::NO_OTHERS));
    } else {
        let select = Select::new("workspace-actions-link-target", copy::LINK_TARGET)
            .choices(others.iter().map(|name| (*name, *name)))
            .current(form.link_target.as_deref())
            .placeholder(copy::LINK_PLACEHOLDER)
            .build(app, ui, |app, id| update(app, Msg::LinkTarget(id.to_owned())));
        let field = Field::new()
            .label(copy::LINK_TARGET)
            .control(select)
            .build(&ui.kit);
        children.push(with_button(
            field,
            form::action(
                ui,
                "workspace-actions-link-go",
                copy::LINK,
                busy || form.link_target.is_none(),
                run(Action::Link),
            ),
        ));
    }
    section(
        ui,
        form,
        Section::Links,
        "links",
        copy::LINKS_SECTION,
        Some(copy::LINKS_DETAIL),
        children,
    )
}

pub fn agent(app: &AppState, form: &Form, ui: &mut Ui) -> El {
    let busy = form.busy.is_some();
    let agents = &app.screens.dialogs.agents;
    let children = match &agents.fetch {
        Fetch::Idle | Fetch::Loading => {
            vec![form::note(ui, "workspace-actions-agents", shared::LOADING_AGENTS)]
        }
        Fetch::Failed(reason) => vec![form::note(ui, "workspace-actions-agents", reason)],
        Fetch::Ready(list) if list.is_empty() => {
            vec![form::note(ui, "workspace-actions-agents", shared::NO_AGENTS)]
        }
        Fetch::Ready(list) => {
            let names: Vec<(String, String)> = list
                .iter()
                .map(|agent| (agent.key.clone(), copy::agent(&agent.name, agent.reduced)))
                .collect();
            let select = Select::new("workspace-actions-agent", shared::AGENT)
                .choices(names.iter().map(|(key, name)| (key.as_str(), name.as_str())))
                .current(form.agent.as_deref())
                .placeholder(copy::AGENT_PLACEHOLDER)
                .build(app, ui, |app, id| update(app, Msg::Agent(id.to_owned())));
            let field = Field::new()
                .label(shared::AGENT)
                .control(select)
                .build(&ui.kit);
            vec![with_button(
                field,
                form::action(
                    ui,
                    "workspace-actions-agent-go",
                    copy::SET_DEFAULT,
                    busy || form.agent.is_none(),
                    run(Action::SetAgent),
                ),
            )]
        }
    };
    section(
        ui,
        form,
        Section::Agent,
        "agent",
        copy::AGENT_SECTION,
        Some(copy::AGENT_DETAIL),
        children,
    )
}

/// One removal: what it does, and its button.
fn removal(ui: &Ui, detail: &str, button: El) -> El {
    row()
        .w_full()
        .gap(space::LG)
        .items_center()
        .child(
            label(detail, typography::SMALL, ui.theme.text.label)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
        .child(button)
}

pub fn remove(app: &AppState, form: &Form, ui: &Ui) -> El {
    let busy = form.busy.is_some();
    let archived = app
        .inventory
        .workspace(&form.workspace)
        .is_some_and(|workspace| workspace.lifecycle == Lifecycle::Archived);
    let first = if archived {
        removal(
            ui,
            copy::RESTORE_DETAIL,
            form::action(
                ui,
                "workspace-actions-restore",
                copy::RESTORE,
                busy,
                run(Action::Restore),
            ),
        )
    } else {
        removal(
            ui,
            copy::ARCHIVE_DETAIL,
            form::action(
                ui,
                "workspace-actions-archive",
                copy::ARCHIVE,
                busy,
                run(Action::Archive),
            ),
        )
    };
    let delete = removal(
        ui,
        copy::DELETE_DETAIL,
        form::danger_action(
            ui,
            "workspace-actions-delete",
            copy::DELETE,
            busy,
            run(Action::Delete),
        ),
    );
    section(
        ui,
        form,
        Section::Remove,
        "remove",
        copy::REMOVE_SECTION,
        None,
        vec![first, delete],
    )
}
