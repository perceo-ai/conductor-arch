//! The Schedules page, and the dialog that makes or changes a schedule.

use archductor_core::schedules::{LATEST_START_SECONDS, RunState, Weekday, When};

use crate::strings::time::clock;

pub const TITLE: &str = "Schedules";
pub const NEW: &str = "New schedule";
pub const PAUSE_ALL: &str = "Pause everything";
pub const RESUME_ALL: &str = "Resume everything";
pub const ALL_PAUSED: &str = "Everything is paused";
pub const LIST: &str = "Schedules";

pub const READING_TITLE: &str = "Reading your schedules";
pub const READING_DETAIL: &str = "This takes a moment.";
pub const LOAD_FAILED: &str = "The schedules could not be read";
pub const TRY_AGAIN: &str = "Try again";
pub const EMPTY_TITLE: &str = "No schedules yet";
pub const EMPTY_DETAIL: &str =
    "Save a prompt and when to run it, such as a look for new bugs every morning.";

pub const RUN_NOW: &str = "Run now";
pub const PAUSE: &str = "Pause";
pub const RESUME: &str = "Resume";
pub const EDIT: &str = "Edit…";
pub const DELETE: &str = "Delete…";
pub const DELETE_CONFIRM: &str = "Delete";
pub const DELETE_DETAIL: &str = "It does not run again, and its history goes. Its workspaces and \
                                 chats stay, and an agent at work goes on.";
pub const PAUSED: &str = "Paused";
pub const PAUSED_LINE: &str = "Paused. It does not start by itself until you resume it.";
pub const HELD_BACK: &str = "Does not start by itself while everything is paused.";
pub const PROMPT: &str = "Prompt";
pub const LAST_RUN: &str = "Last run";
pub const CURRENT_RUN: &str = "Current run";
pub const NOT_YET: &str = "It has not run yet.";
pub const SHOW_HISTORY: &str = "Show history";
pub const HIDE_HISTORY: &str = "Hide history";
pub const HISTORY: &str = "History";
pub const NOTHING_BEFORE: &str = "There are no runs before this one.";
pub const READING_HISTORY: &str = "Reading its history…";
pub const OPEN: &str = "Open chat";

/// What could not be done, as the title of an error.
pub const PAUSE_FAILED: &str = "Pausing did not work";
pub const RESUME_FAILED: &str = "Resuming did not work";
pub const RUN_FAILED: &str = "The run could not start";
pub const DELETE_FAILED: &str = "The schedule could not be deleted";

#[must_use]
pub fn detail(other_machine: Option<&str>) -> String {
    match other_machine {
        Some(machine) => format!("Prompts that run by themselves on {machine}, by its clock."),
        None => "Prompts that run by themselves at set times.".to_owned(),
    }
}

/// What there is to know about when runs start, below the list.
#[must_use]
pub fn rules() -> String {
    format!(
        "Two runs work at a time, and the others wait for their turn. After sleep, only the last \
         missed run starts, up to {} hours late. A schedule does not keep the computer awake, and \
         its agent is told not to merge anything.",
        LATEST_START_SECONDS / 3_600
    )
}

/// The first line of the page: what happens next, and when.
#[must_use]
pub fn next_up(name: &str, moment: &str) -> String {
    format!("Next is “{name}”, {moment}.")
}

#[must_use]
pub fn all_paused(moment: &str) -> String {
    format!(
        "Paused {moment}. Nothing starts by itself until you resume it, and what is missed \
         until then is left out. A run at work goes on."
    )
}

/// `text` as the start of a sentence.
fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

const fn weekday(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    }
}

/// `Every day at 9:00 AM`.
#[must_use]
pub fn when(when: &When) -> String {
    match when {
        When::Hour { minute } => format!("Every hour, {}", past(*minute)),
        When::Day { hour, minute } => format!("Every day at {}", clock(*hour, *minute)),
        When::Weekday { hour, minute } => {
            format!("Monday to Friday at {}", clock(*hour, *minute))
        }
        When::Week { days, hour, minute } => {
            let time = clock(*hour, *minute);
            match days.as_slice() {
                [day] => format!("Every {} at {time}", weekday(*day)),
                days => {
                    let days: Vec<&str> = days.iter().map(|day| day.short()).collect();
                    format!("Every {} at {time}", days.join(", "))
                }
            }
        }
    }
}

fn past(minute: u8) -> String {
    match minute {
        0 => "on the hour".to_owned(),
        1 => "1 minute past".to_owned(),
        minute => format!("{minute} minutes past"),
    }
}

/// The line that says when it runs next.
#[must_use]
pub fn runs(moment: &str) -> String {
    format!("Runs next {moment}")
}

/// Why a schedule paused itself.
#[must_use]
pub fn paused_itself(why: &str) -> String {
    format!("Paused itself. {why}.")
}

/// What a run does, for a schedule that opens workspaces.
#[must_use]
pub fn in_new_workspace(agent: &str, repository: &str, draft_pr: bool) -> String {
    let what = format!("{agent} gets the prompt in a new workspace of {repository}");
    if draft_pr {
        format!("{what}, and what it changes becomes a draft pull request.")
    } else {
        format!("{what}.")
    }
}

/// The same for one that writes in a chat. `place` is `Inbox in payments`.
#[must_use]
pub fn in_chat(place: &str) -> String {
    format!("The prompt goes to the chat {place}.")
}

#[must_use]
pub const fn state(state: RunState) -> &'static str {
    match state {
        RunState::Waiting => "Waiting",
        RunState::Working => "Running",
        RunState::Done => "Finished",
        RunState::Failed => "Failed",
        RunState::Stopped => "Stopped",
        RunState::Skipped => "Skipped",
        RunState::Missed => "Missed",
        RunState::Lost => "Lost",
    }
}

/// When a run was, and whether a person asked for it.
#[must_use]
pub fn run_time(moment: &str, by_hand: bool) -> String {
    let moment = sentence(moment);
    if by_hand {
        format!("{moment}, started by you")
    } else {
        moment
    }
}

/// A run in one breath, for a screen reader.
#[must_use]
pub fn run_summary(state: &str, time: &str, note: &str) -> String {
    format!("{state}. {time}. {note}")
}

/// A button of one schedule, said in full.
#[must_use]
pub fn of(action: &str, name: &str) -> String {
    format!("{} “{name}”", action.trim_end_matches('…'))
}

#[must_use]
pub fn actions_for(name: &str) -> String {
    format!("More for “{name}”")
}

#[must_use]
pub fn delete_title(name: &str) -> String {
    format!("Delete “{name}”?")
}

#[must_use]
pub fn open_run(time: &str) -> String {
    format!("Open the chat of the run from {time}")
}

pub mod editor {
    use super::{past, sentence};
    use crate::strings::time::clock;

    pub const NEW: &str = "New schedule";
    pub const EDIT: &str = "Edit schedule";
    pub const DETAIL: &str = "A prompt that runs by itself at set times. Each run uses your plan, as \
                              a message of yours does.";
    pub const PROMPT: &str = "Prompt";
    pub const PROMPT_PLACEHOLDER: &str = "Look at the issues that came in since yesterday…";
    pub const PROMPT_HELP: &str = "You may not be there to answer, so say all it needs to know.";
    pub const PROMPT_NEEDED: &str = "Write a prompt";
    pub const NAME: &str = "Name";
    pub const NAME_PLACEHOLDER: &str = "Morning look";
    pub const NAME_NEEDED: &str = "Give it a name";

    pub const WHEN: &str = "When";
    pub const EVERY: &str = "How often";
    pub const EVERY_HOUR: &str = "Hourly";
    pub const EVERY_DAY: &str = "Daily";
    pub const EVERY_WEEKDAY: &str = "Weekdays";
    pub const EVERY_WEEK: &str = "Chosen days";
    pub const HOUR: &str = "Hour";
    pub const MINUTE: &str = "Minute";
    pub const DAYS: &str = "Days";
    pub const DAYS_NEEDED: &str = "Choose at least one day";

    pub const WHERE: &str = "Where";
    pub const NEW_WORKSPACE: &str = "A new workspace each time";
    pub const ONE_CHAT: &str = "One chat";
    pub const NEW_WORKSPACE_HELP: &str = "The newest workspace and the last five with changes stay. \
                                          Older ones are put away. Work that is only on this \
                                          computer is kept, except notes and files that git \
                                          ignores.";
    pub const ONE_CHAT_HELP: &str = "The chat remembers the runs before.";
    pub const REPOSITORY: &str = "Repository";
    pub const REPOSITORY_NEEDED: &str = "Choose a repository";
    pub const AGENT_NEEDED: &str = "Choose an agent";
    pub const NO_AGENT_YET: &str = "It cannot be saved without an agent.";
    pub const WORKSPACE: &str = "Workspace";
    pub const CHOOSE_WORKSPACE: &str = "Choose a workspace";
    pub const CHAT: &str = "Chat";
    pub const CHOOSE_CHAT: &str = "Choose a chat";
    pub const CHAT_NEEDED: &str = "Choose the chat that gets the prompt";
    pub const READING_CHATS: &str = "Reading the chats…";
    pub const NO_CHATS: &str = "This workspace has no open chat";
    pub const DRAFT: &str = "Open a draft pull request when something changed";

    pub const CREATE: &str = "Create schedule";
    pub const CREATING: &str = "Creating…";
    pub const CREATED: &str = "Schedule created";
    pub const SAVE: &str = "Save";
    pub const SAVING: &str = "Saving…";
    pub const SAVED: &str = "Schedule saved";
    pub const WHAT: &str = "Saving the schedule";

    /// `9 AM`.
    #[must_use]
    pub fn hour(hour: u8) -> String {
        clock(hour, 0).replace(":00", "")
    }

    /// The minutes of a set time, `:05`.
    #[must_use]
    pub fn minute(minute: u8) -> String {
        format!(":{minute:02}")
    }

    /// The minute of an hourly run.
    #[must_use]
    pub fn minute_past(minute: u8) -> String {
        sentence(&past(minute))
    }

    /// What was chosen, in words, with its first time.
    #[must_use]
    pub fn first(when: &str, moment: &str) -> String {
        format!("{when}, next {moment}.")
    }

    /// The same for another machine, whose clock may differ.
    #[must_use]
    pub fn on_its_clock(when: &str, machine: &str) -> String {
        format!("{when}, by the clock of {machine}.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_people_say_them() {
        let at = |days: &[Weekday]| When::Week {
            days: days.to_vec(),
            hour: 17,
            minute: 5,
        };
        for (value, words) in [
            (When::Hour { minute: 0 }, "Every hour, on the hour"),
            (When::Hour { minute: 1 }, "Every hour, 1 minute past"),
            (When::Hour { minute: 15 }, "Every hour, 15 minutes past"),
            (When::Day { hour: 0, minute: 0 }, "Every day at 12:00 AM"),
            (
                When::Weekday {
                    hour: 9,
                    minute: 30,
                },
                "Monday to Friday at 9:30 AM",
            ),
            (at(&[Weekday::Friday]), "Every Friday at 5:05 PM"),
            (
                at(&[Weekday::Monday, Weekday::Thursday]),
                "Every Mon, Thu at 5:05 PM",
            ),
        ] {
            assert_eq!(when(&value), words);
        }
        assert_eq!(editor::hour(13), "1 PM");
        assert_eq!(editor::minute_past(5), "5 minutes past");
    }
}
