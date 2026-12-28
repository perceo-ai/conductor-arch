//! `archductor schedule …`: prompts that run at set times, from the command
//! line. Agents may look at schedules and pause them; the rest is refused.

use anyhow::{Context, Result};
use archductor_core::archcar::client::ArchcarClient;
use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::paths::AppPaths;
use archductor_core::schedules::{
    RunState, Schedule, ScheduleRun, ScheduleSpec, Schedules, Target, Weekday, When,
};
use archductor_core::turn_timing::local_time;
use clap::{Args, Subcommand};

use crate::observe::terminal_safe;

#[derive(Debug, Subcommand)]
pub enum ScheduleCommand {
    /// Every schedule: what runs next, when, and how the last run went.
    List {
        #[arg(long)]
        json: bool,
    },
    /// One schedule with its prompt.
    Show {
        /// Id or name.
        schedule: String,
        #[arg(long)]
        json: bool,
    },
    /// What the runs of a schedule did, newest first.
    History {
        /// Id or name.
        schedule: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Run a prompt at set times, in a new workspace each time or in one chat.
    Create {
        name: String,
        /// `hour`, `day`, `weekday` (Monday to Friday), or days such as `mon,thu`.
        #[arg(long)]
        every: String,
        /// The time here, such as 09:00; with `--every hour` the minute, such as :15.
        #[arg(long)]
        at: String,
        #[arg(long)]
        prompt: String,
        #[command(flatten)]
        place: Place,
    },
    /// Change a schedule. What you leave out stays as it is.
    Edit {
        /// Id or name.
        schedule: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        every: Option<String>,
        #[arg(long)]
        at: Option<String>,
        #[arg(long)]
        prompt: Option<String>,
        #[command(flatten)]
        place: Place,
    },
    /// Begin a run now, also of a paused schedule. Its times stay as they are.
    Run {
        /// Id or name.
        schedule: String,
    },
    /// Pause a schedule, or everything. A run at work goes on.
    Pause {
        /// Id or name.
        #[arg(required_unless_present = "all")]
        schedule: Option<String>,
        #[arg(long, conflicts_with = "schedule")]
        all: bool,
    },
    /// Resume a schedule, or everything. Runs that were due meanwhile are not
    /// made up for.
    Resume {
        /// Id or name.
        #[arg(required_unless_present = "all")]
        schedule: Option<String>,
        #[arg(long, conflicts_with = "schedule")]
        all: bool,
    },
    /// Remove a schedule and its history. What its runs made stays.
    Delete {
        /// Id or name.
        schedule: String,
    },
}

#[derive(Debug, Default, Args)]
pub struct Place {
    /// Make a new workspace of this repository for every run.
    #[arg(long, value_name = "REPOSITORY", conflicts_with = "chat")]
    repo: Option<String>,
    /// Send the prompt to this chat every time, by its id.
    #[arg(long, value_name = "THREAD_ID")]
    chat: Option<i64>,
    /// The agent of a new workspace: claude (default) or codex.
    #[arg(long, conflicts_with = "chat")]
    agent: Option<String>,
    #[arg(long, conflicts_with = "chat")]
    model: Option<String>,
    /// Open a draft pull request when a run changed something (`true` or
    /// `false`).
    #[arg(
        long,
        value_name = "BOOL",
        num_args = 0..=1,
        default_missing_value = "true",
        conflicts_with = "chat"
    )]
    draft_pr: Option<bool>,
}

impl Place {
    /// The target these name, on top of the one there is.
    fn target(self, now: Option<Target>) -> Result<Target> {
        if let Some(thread_id) = self.chat {
            return Ok(Target::Chat { thread_id });
        }
        let (repository, provider, model, draft_pr) = match now {
            Some(Target::Chat { thread_id }) if self.repo.is_none() => {
                anyhow::ensure!(
                    self.agent.is_none() && self.model.is_none() && self.draft_pr.is_none(),
                    "this schedule runs in chat {thread_id}; add --repo to run it in new workspaces"
                );
                return Ok(Target::Chat { thread_id });
            }
            Some(Target::NewWorkspace {
                repository,
                provider,
                model,
                draft_pr,
            }) => (Some(repository), provider, model, draft_pr),
            _ => (None, "claude".to_owned(), None, false),
        };
        Ok(Target::NewWorkspace {
            repository: self
                .repo
                .or(repository)
                .context("say where it runs, with --repo or --chat")?,
            // Another agent does not know the model.
            model: self
                .model
                .or(model.filter(|_| self.agent.as_ref().is_none_or(|agent| *agent == provider))),
            provider: self.agent.unwrap_or(provider),
            draft_pr: self.draft_pr.unwrap_or(draft_pr),
        })
    }
}

fn parse_when(every: &str, at: &str) -> Result<When> {
    let number = |text: &str, below: u8| {
        text.parse::<u8>()
            .ok()
            .filter(|number| *number < below)
            .with_context(|| format!("`{at}` is not a time such as 09:00"))
    };
    let every = every.trim().to_ascii_lowercase();
    if matches!(every.as_str(), "hour" | "hourly") {
        return Ok(When::Hour {
            minute: number(at.trim().trim_start_matches(':'), 60)
                .with_context(|| "with --every hour, --at is the minute, such as :15")?,
        });
    }
    let (hour, minute) = at
        .trim()
        .split_once(':')
        .with_context(|| format!("`{at}` is not a time such as 09:00"))?;
    let (hour, minute) = (number(hour, 24)?, number(minute, 60)?);
    Ok(match every.as_str() {
        "day" | "daily" => When::Day { hour, minute },
        "weekday" | "weekdays" => When::Weekday { hour, minute },
        days => When::Week {
            days: days
                .split(',')
                .map(|day| {
                    Weekday::parse(day).with_context(|| {
                        format!("`{day}` is not `hour`, `day`, `weekday` or a day such as `mon`")
                    })
                })
                .collect::<Result<_>>()?,
            hour,
            minute,
        },
    })
}

/// The words `parse_when` reads, for an edit that changes only one of them.
fn in_words(when: &When) -> (String, String) {
    let time = |hour: &u8, minute: &u8| format!("{hour:02}:{minute:02}");
    match when {
        When::Hour { minute } => ("hour".to_owned(), format!(":{minute:02}")),
        When::Day { hour, minute } => ("day".to_owned(), time(hour, minute)),
        When::Weekday { hour, minute } => ("weekday".to_owned(), time(hour, minute)),
        When::Week { days, hour, minute } => {
            let days: Vec<_> = days.iter().map(|day| day.short()).collect();
            (days.join(","), time(hour, minute))
        }
    }
}

fn clock(at: i64) -> String {
    local_time(at * 1000).unwrap_or_else(|| at.to_string())
}

const fn state_in_words(state: RunState) -> &'static str {
    match state {
        RunState::Waiting => "waiting",
        RunState::Working => "at work",
        RunState::Done => "done",
        RunState::Failed => "failed",
        RunState::Stopped => "stopped",
        RunState::Skipped => "skipped",
        RunState::Missed => "missed",
        RunState::Lost => "lost",
    }
}

fn render_run(run: &ScheduleRun) -> String {
    let by_hand = if run.by_hand { " (run by you)" } else { "" };
    let mut line = format!(
        "{}{by_hand}  {}: {}",
        clock(run.due_at),
        state_in_words(run.state),
        run.note
    );
    if let Some(workspace) = &run.workspace {
        line.push_str(&format!("  workspace={workspace}"));
    }
    if let Some(thread_id) = run.thread_id {
        line.push_str(&format!("  chat={thread_id}"));
    }
    line
}

fn render(schedule: &Schedule, all_paused: bool) -> String {
    let next = match (&schedule.paused_because, schedule.next_at) {
        (Some(why), _) if schedule.paused => format!("paused by itself: {why}"),
        _ if schedule.paused => "paused".to_owned(),
        _ if all_paused => "paused with everything".to_owned(),
        (_, Some(at)) => format!("next {}", clock(at)),
        (_, None) => "no next time".to_owned(),
    };
    let mut lines = format!(
        "#{} {}  {}  {}  {next}",
        schedule.id,
        schedule.spec.name,
        schedule.spec.when.describe(),
        schedule.place
    );
    if let Some(run) = &schedule.last_run {
        lines.push_str(&format!("\n    last {}", render_run(run)));
    }
    lines
}

fn render_all(all: &Schedules) -> String {
    let mut lines = Vec::new();
    if let Some(since) = all.all_paused_since {
        lines.push(format!(
            "Everything is paused since {}. Resume with `archductor schedule resume --all`.",
            clock(since)
        ));
    }
    if all.schedules.is_empty() {
        lines.push("No schedules yet. Create one with `archductor schedule create`.".to_owned());
    }
    let paused = all.all_paused_since.is_some();
    lines.extend(all.schedules.iter().map(|one| render(one, paused)));
    lines.join("\n")
}

fn show(text: &str) {
    println!("{}", terminal_safe(text));
}

fn send(client: &ArchcarClient, request: ArchcarRequest) -> Result<ArchcarResponse> {
    match client.send(request)? {
        ArchcarResponse::Error { message } => anyhow::bail!(message),
        response => Ok(response),
    }
}

fn all(response: ArchcarResponse) -> Result<Schedules> {
    match response {
        ArchcarResponse::Schedules { schedules } => Ok(schedules),
        other => anyhow::bail!("unexpected reply: {other:?}"),
    }
}

fn show_one(response: ArchcarResponse) -> Result<()> {
    match response {
        ArchcarResponse::Schedule { schedule } => {
            // Nothing planned although it is not paused itself: all of it is.
            let all_paused = schedule.next_at.is_none();
            show(&render(&schedule, all_paused));
            Ok(())
        }
        other => anyhow::bail!("unexpected reply: {other:?}"),
    }
}

fn resolve(client: &ArchcarClient, reference: &str) -> Result<Schedule> {
    let schedules = all(send(client, ArchcarRequest::ListSchedules)?)?.schedules;
    if let Ok(id) = reference.trim_start_matches('#').parse::<i64>() {
        if let Some(schedule) = schedules.iter().find(|schedule| schedule.id == id) {
            return Ok(schedule.clone());
        }
    }
    let mut named = schedules
        .into_iter()
        .filter(|schedule| schedule.spec.name.eq_ignore_ascii_case(reference));
    let found = named
        .next()
        .with_context(|| format!("there is no schedule `{reference}`"))?;
    anyhow::ensure!(
        named.next().is_none(),
        "more than one schedule is called `{reference}`; use its id"
    );
    Ok(found)
}

fn set_paused(client: &ArchcarClient, schedule: Option<&str>, paused: bool) -> Result<()> {
    let schedule_id = schedule
        .map(|schedule| resolve(client, schedule).map(|schedule| schedule.id))
        .transpose()?;
    let mut now = all(send(
        client,
        ArchcarRequest::SetSchedulePaused {
            schedule_id,
            paused,
        },
    )?)?;
    now.schedules
        .retain(|schedule| schedule_id.is_none_or(|id| schedule.id == id));
    show(&render_all(&now));
    Ok(())
}

pub fn run(paths: &AppPaths, command: ScheduleCommand) -> Result<()> {
    let client = &ArchcarClient::from_paths(paths);
    match command {
        ScheduleCommand::List { json } => {
            let all = all(send(client, ArchcarRequest::ListSchedules)?)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&all)?);
            } else {
                show(&render_all(&all));
            }
        }
        ScheduleCommand::Show { schedule, json } => {
            let schedule = resolve(client, &schedule)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&schedule)?);
            } else {
                show(&render(&schedule, schedule.next_at.is_none()));
                show(&format!("\n{}", schedule.spec.prompt));
            }
        }
        ScheduleCommand::History {
            schedule,
            limit,
            json,
        } => {
            let schedule_id = resolve(client, &schedule)?.id;
            let reply = send(
                client,
                ArchcarRequest::GetScheduleRuns { schedule_id, limit },
            )?;
            let ArchcarResponse::ScheduleRuns { runs, .. } = reply else {
                anyhow::bail!("unexpected reply: {reply:?}");
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&runs)?);
            } else if runs.is_empty() {
                println!("It has not run yet.");
            }
            for run in runs.iter().filter(|_| !json) {
                show(&render_run(run));
                for line in run.result.iter().flat_map(|result| result.lines()) {
                    show(&format!("    {line}"));
                }
            }
        }
        ScheduleCommand::Create {
            name,
            every,
            at,
            prompt,
            place,
        } => {
            let spec = ScheduleSpec {
                name,
                prompt,
                when: parse_when(&every, &at)?,
                target: place.target(None)?,
            };
            show_one(send(client, ArchcarRequest::CreateSchedule { spec })?)?;
        }
        ScheduleCommand::Edit {
            schedule,
            name,
            every,
            at,
            prompt,
            place,
        } => {
            let Schedule { id, spec: old, .. } = resolve(client, &schedule)?;
            let (old_every, old_at) = in_words(&old.when);
            let spec = ScheduleSpec {
                name: name.unwrap_or(old.name),
                prompt: prompt.unwrap_or(old.prompt),
                when: parse_when(&every.unwrap_or(old_every), &at.unwrap_or(old_at))?,
                target: place.target(Some(old.target))?,
            };
            show_one(send(
                client,
                ArchcarRequest::EditSchedule {
                    schedule_id: id,
                    spec,
                },
            )?)?;
        }
        ScheduleCommand::Run { schedule } => {
            let schedule_id = resolve(client, &schedule)?.id;
            show_one(send(
                client,
                ArchcarRequest::RunScheduleNow { schedule_id },
            )?)?;
        }
        ScheduleCommand::Pause { schedule, .. } => {
            set_paused(client, schedule.as_deref(), true)?;
        }
        ScheduleCommand::Resume { schedule, .. } => {
            set_paused(client, schedule.as_deref(), false)?;
        }
        ScheduleCommand::Delete { schedule } => {
            let schedule = resolve(client, &schedule)?;
            send(
                client,
                ArchcarRequest::DeleteSchedule {
                    schedule_id: schedule.id,
                },
            )?;
            show(&format!("Deleted {}", schedule.spec.name));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_and_written_the_same_way() {
        for (every, at, says) in [
            ("hour", ":15", "Every hour, 15 minutes past"),
            ("hourly", "0", "Every hour, on the hour"),
            ("day", "9:05", "Every day at 09:05"),
            ("weekdays", "09:00", "Monday to Friday at 09:00"),
            ("Mon,thursday", "23:59", "Mon, Thu at 23:59"),
        ] {
            let when = parse_when(every, at).unwrap();
            assert_eq!(when.describe(), says);
            let (every, at) = in_words(&when);
            assert_eq!(parse_when(&every, &at).unwrap(), when);
        }
        for (every, at) in [
            ("hour", "09:00"),
            ("hour", "60"),
            ("day", "9"),
            ("day", "24:00"),
            ("month", "09:00"),
            ("mon,", "09:00"),
        ] {
            assert!(parse_when(every, at).is_err(), "{every} {at}");
        }
    }

    #[test]
    fn an_edit_keeps_what_it_does_not_name() {
        let codex = || Target::NewWorkspace {
            repository: "demo".to_owned(),
            provider: "codex".to_owned(),
            model: Some("m".to_owned()),
            draft_pr: true,
        };
        assert_eq!(Place::default().target(Some(codex())).unwrap(), codex());
        let claude = Place {
            agent: Some("claude".to_owned()),
            ..Place::default()
        };
        assert_eq!(
            claude.target(Some(codex())).unwrap(),
            Target::NewWorkspace {
                repository: "demo".to_owned(),
                provider: "claude".to_owned(),
                model: None,
                draft_pr: true,
            }
        );
        let chat = Target::Chat { thread_id: 7 };
        assert_eq!(Place::default().target(Some(chat.clone())).unwrap(), chat);
        let model = Place {
            model: Some("m".to_owned()),
            ..Place::default()
        };
        assert!(model.target(Some(chat)).is_err());
        assert!(Place::default().target(None).is_err());
    }
}
