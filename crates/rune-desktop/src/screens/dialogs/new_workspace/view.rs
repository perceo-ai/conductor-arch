//! How the new-workspace dialog is drawn.

use rune::{El, TextEdit, col, row};
use rune_kit::headless::{RadioGroup, RadioItem};

use super::source::{self, Readiness, Source, WorkRef};
use super::{Form, Invalid, KEY, Msg, first_message_agent, form_mut, update};
use crate::os::github::{WorkItem, WorkKind};
use crate::screens::dialogs::form::{self, TextField};
use crate::screens::dialogs::picker::{self, Choice, Fetch, Picker, Words};
use crate::domain::models;
use crate::state::AppState;
use crate::strings::dialogs::{self as shared, new_workspace as copy};
use crate::theme::{radius, size, space, typography};
use crate::ui::dialog::{Dialog, DialogWidth};
use crate::ui::{self, Select, SelectLook, Ui, label};

fn send(msg: fn() -> Msg) -> impl Fn(&mut AppState) + 'static {
    move |app| update(app, msg())
}

fn task_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.task)
}

fn name_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.name)
}

fn branch_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.branch)
}

fn base_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.base)
}

fn filter_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.filter)
}

fn issue_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.issue)
}

pub fn view(app: &AppState, form: &Form, opener: Option<&str>, ui: &mut Ui) {
    if !app.overlays.is_open(KEY) {
        return;
    }
    let fields = match form.source {
        Source::Prompt => prompt(app, form, ui),
        Source::Branch => branch(app, form, ui),
        Source::Github => github(app, form, ui),
        Source::Linear => linear(form, ui),
    };
    let agent_name = first_message_agent(app, form).and_then(|(key, model)| {
        let agent = app.screens.dialogs.agents.named(&key)?;
        Some(match model {
            Some(model) => copy::agent_and_model(&agent.name, &models::label(&key, &model)),
            None => agent.name.clone(),
        })
    });
    let body = col()
        .w_full()
        .gap(space::LG)
        .child(sources(app, form, ui))
        .children(fields)
        .child(summary(form, agent_name.as_deref(), ui));
    let body = match form.submit.error() {
        Some(reason) => body.child(form::failure(ui, "new-workspace-failure", reason)),
        None => body,
    };
    let submit_name = match form.source {
        Source::Prompt => copy::START,
        Source::Branch | Source::Github | Source::Linear => copy::CREATE,
    };
    let dialog = Dialog::new(KEY, copy::TITLE)
        .description(&copy::detail(&form.repository))
        .width(DialogWidth::Wide)
        .scrollable()
        .child(body)
        .action(form::cancel(ui, KEY))
        .action(form::primary(
            ui,
            KEY,
            submit_name,
            copy::CREATING,
            &form.submit,
            send(|| Msg::Submit),
        ));
    match opener {
        Some(opener) => dialog.opener(opener),
        None => dialog,
    }
    .build(app, ui);
}

/// The four places a workspace can start from, as Electron drew them: a
/// two-by-two grid of cards, each with a pill saying whether it can be used
/// right now. Still one radio group, so the arrow keys move between them.
fn sources(app: &AppState, form: &Form, ui: &Ui) -> El {
    let theme = &ui.theme;
    let cards = Source::ALL.into_iter().map(|source| {
        let readiness = source::readiness(app, form, source);
        let chosen = form.source == source;
        let head = row()
            .w_full()
            .items_center()
            .gap(space::MD)
            .child(
                label(source.name(), typography::BODY_STRONG, theme.text.heading)
                    .grow(1.0)
                    .shrink()
                    .truncate(),
            )
            .child(pill(ui, source, readiness));
        let (fill, edge) = if chosen {
            (theme.accent.wash_soft, theme.accent.fill)
        } else {
            (theme.surface.raised, theme.border.hairline)
        };
        let card = col()
            .w(size::SOURCE_CARD)
            .min_w(size::SOURCE_CARD)
            .grow(1.0)
            .min_h(size::SOURCE_CARD_MIN_HEIGHT)
            .padding(space::LG)
            .radius(radius::MD)
            .fill(fill.into())
            .border(size::BORDER, edge.into())
            .focus_ring(size::FOCUS_RING, size::BORDER, theme.accent.fill.into())
            // The radio is named and described in words of its own, so what
            // is drawn is not read a second time.
            .child(
                col()
                    .w_full()
                    .gap(space::XS)
                    .a11y_hidden()
                    .child(head)
                    .child(label(source.detail(), typography::SMALL, theme.text.label).wrap()),
            )
            .key(format!("new-workspace-source-{}", source.slug()));
        let card = if chosen {
            card
        } else {
            card.hover_fill(theme.overlay.hover.into())
        };
        RadioItem::new(source.slug(), source.name())
            .checked(chosen)
            .description(copy::source_description(readiness.words(), source.detail()))
            .visual(card)
            .on_select(move |app: &mut AppState| update(app, Msg::Show(source)))
    });
    let group = RadioGroup::new("new-workspace-source")
        .label(copy::SOURCE)
        .container(col().w_full())
        .items_container(row().w_full().gap(space::MD).flex_wrap())
        .items(cards)
        .build();
    col()
        .w_full()
        .gap(space::SM)
        .child(label(copy::SOURCE, typography::SMALL_STRONG, theme.text.label))
        .child(group)
}

fn pill(ui: &Ui, source: Source, readiness: Readiness) -> El {
    ui::status_pill(ui, readiness.tone(), readiness.words())
        .key(format!("new-workspace-ready-{}", source.slug()))
}

fn prompt(app: &AppState, form: &Form, ui: &mut Ui) -> Vec<El> {
    let task = form::text_area(
        ui,
        "new-workspace-task",
        copy::TASK,
        &form.task,
        copy::TASK_PLACEHOLDER,
        copy::TASK_HELP,
        None,
        task_lens,
    );
    let agents = &app.screens.dialogs.agents;
    let picked = first_message_agent(app, form);
    let current = picked.as_ref().map(|(key, _)| key.as_str());
    let agent = match &agents.fetch {
        Fetch::Loading | Fetch::Idle => form::note(ui, "new-workspace-agents", shared::LOADING_AGENTS),
        Fetch::Failed(reason) => form::note(ui, "new-workspace-agents", reason),
        Fetch::Ready(_) if agents.managed().next().is_none() => {
            form::note(ui, "new-workspace-agents", shared::NO_AGENTS)
        }
        Fetch::Ready(_) => {
            let select = Select::new("new-workspace-agent", shared::AGENT)
                .choices(agents.managed().map(|agent| (agent.key.as_str(), agent.name.as_str())))
                .current(current)
                .build(app, ui, |app, id| update(app, Msg::Agent(id.to_owned())));
            rune_kit::Field::new()
                .label(shared::AGENT)
                .control(select)
                .build(&ui.kit)
        }
    };
    let mut fields = vec![task, agent];
    if let Some(model) = model(app, picked.as_ref(), ui) {
        fields.push(model);
    }
    fields
}

/// The exact model the first message runs on: every model the picked agent
/// offers. Left out for an agent with no model choice.
fn model(app: &AppState, picked: Option<&(String, Option<String>)>, ui: &mut Ui) -> Option<El> {
    let (agent, current) = picked?;
    let offered = models::models(agent);
    if offered.is_empty() {
        return None;
    }
    // A remembered model newer than this build is still what will be sent,
    // so it is listed too rather than shown as nothing.
    let unlisted = current
        .as_deref()
        .filter(|model| !offered.iter().any(|known| known.id == *model))
        .map(|model| (model.to_owned(), models::label(agent, model)));
    let choices = offered
        .iter()
        .map(|model| (model.id.as_str(), model.label.as_str()))
        .chain(unlisted.iter().map(|(id, name)| (id.as_str(), name.as_str())));
    let select = Select::new("new-workspace-model", shared::MODEL)
        .choices(choices)
        .current(current.as_deref())
        .build(app, ui, |app, id| update(app, Msg::Model(id.to_owned())));
    Some(
        rune_kit::Field::new()
            .label(shared::MODEL)
            .control(select)
            .build(&ui.kit),
    )
}

fn branch(app: &AppState, form: &Form, ui: &mut Ui) -> Vec<El> {
    let name = TextField::new("new-workspace-name", copy::NAME, &form.name)
        .placeholder(copy::NAME_PLACEHOLDER)
        .autofocus()
        .build(ui, name_lens, send(|| Msg::Submit));
    let branch = TextField::new("new-workspace-branch", copy::BRANCH_NAME, &form.branch)
        .placeholder(copy::BRANCH_PLACEHOLDER)
        .build(ui, branch_lens, send(|| Msg::Submit));
    let base = TextField::new("new-workspace-base", copy::BASE, &form.base)
        .placeholder(copy::BASE_PLACEHOLDER)
        .help(copy::BASE_HELP);
    // The base can be any ref, so it is typed; the repository's branches
    // are offered beside it as a shortcut.
    let branches = form.branches.items();
    let base = if branches.is_empty() {
        base
    } else {
        let typed = form.base.text.trim();
        let pick = Select::new("new-workspace-base-pick", copy::PICK_BASE)
            .choices(branches.iter().map(|branch| (branch.as_str(), branch.as_str())))
            .current(branches.iter().map(String::as_str).find(|branch| *branch == typed))
            .placeholder(copy::PICK_BASE)
            .look(SelectLook::Compact)
            .build(app, ui, |app, id| update(app, Msg::Base(id.to_owned())));
        base.trailing(pick)
    }
    .build(ui, base_lens, send(|| Msg::Submit));
    vec![name, branch, base]
}

fn work_choice(item: &WorkItem) -> Choice {
    Choice {
        id: WorkRef::of(item).id(),
        title: match item.kind {
            WorkKind::Issue => copy::issue(item.number, &item.title),
            WorkKind::PullRequest => copy::pull_request(item.number, &item.title),
        },
        detail: item.author.clone(),
        changed_at: item.updated_at.clone(),
        initials: None,
    }
}

/// What a search is matched against: the title and the number, so "#12"
/// and "12" both find it.
fn searchable(item: &WorkItem) -> String {
    let mut text = item.title.clone();
    text.push('\n');
    text.push('#');
    text.push_str(&item.number.to_string());
    text
}

fn github(app: &AppState, form: &Form, ui: &Ui) -> Vec<El> {
    if let Some(block) = source::github_block(app, form) {
        return vec![form::note(ui, "new-workspace-github-blocked", &block.words())];
    }
    let typed = form.filter.text.trim();
    let all = form.work.items();
    let choices = all
        .iter()
        .filter(|item| picker::matches(typed, &searchable(item)))
        .map(work_choice)
        .collect();
    let selected = form.selected.map(WorkRef::id);
    let failure = match &form.work {
        Fetch::Failed(reason) => Some(reason.as_str()),
        _ => None,
    };
    vec![
        Picker {
            key: "new-workspace-work",
            words: Words {
                heading: copy::WORK,
                search_label: copy::SEARCH,
                search_placeholder: copy::SEARCH_PLACEHOLDER,
                loading: copy::LOADING,
                none: copy::NONE,
                no_match: copy::NO_MATCH,
            },
            filter: &form.filter,
            total: all.len(),
            choices,
            selected: selected.as_deref(),
            loading: form.work.is_loading(),
            failure,
            error: (form.invalid == Some(Invalid::Work)).then_some(copy::WORK_NEEDED),
        }
        .build(
            ui,
            filter_lens,
            |app, id| update(app, Msg::Select(id.and_then(WorkRef::from_id))),
            send(|| Msg::ReloadWork),
        ),
    ]
}

fn linear(form: &Form, ui: &Ui) -> Vec<El> {
    let error = (form.invalid == Some(Invalid::Issue)).then_some(copy::ISSUE_NEEDED);
    vec![
        TextField::new("new-workspace-issue", copy::ISSUE_ID, &form.issue)
            .placeholder(copy::ISSUE_PLACEHOLDER)
            .help(copy::LINEAR_HELP)
            .error(error)
            .autofocus()
            .build(ui, issue_lens, send(|| Msg::Submit)),
    ]
}

/// What pressing the button will make.
fn summary(form: &Form, agent_name: Option<&str>, ui: &Ui) -> El {
    let theme = &ui.theme;
    let rows = source::summary(form, agent_name)
        .into_iter()
        .map(|(name, value)| {
            row()
                .w_full()
                .gap(space::LG)
                .child(label(name, typography::SMALL, theme.text.label).w(size::SUMMARY_LABEL))
                .child(
                    label(&value, typography::SMALL_STRONG, theme.text.body)
                        .grow(1.0)
                        .shrink()
                        .truncate(),
                )
        });
    col()
        .w_full()
        .gap(space::SM)
        .padding(space::LG)
        .radius(radius::MD)
        .border(size::BORDER, theme.border.hairline.into())
        .role("group")
        .label(copy::SUMMARY)
        .child(label(copy::SUMMARY, typography::OVERLINE, theme.text.faint))
        .children(rows)
        .key("new-workspace-summary")
}
