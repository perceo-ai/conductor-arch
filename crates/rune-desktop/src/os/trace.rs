//! Warnings and errors from `tracing` macros, written to the app's log.
//!
//! The app and core report what went wrong with `tracing::warn!` and
//! `tracing::error!`: a daemon call that failed, a sidecar that would not
//! start. Nothing was listening, so none of it reached a bug report.
//! [`install`] listens, and writes each one as a line of [`Log`].
//!
//! Only warnings and errors: the log is what a person attaches to a bug
//! report, not a trace. Spans are not kept; an event is logged with its own
//! fields and nothing from around it.

use std::fmt::{Debug, Write};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

use super::{Category, Log};

/// Send every warning and error to `log`, from any thread, for the rest of
/// the process. A second call changes nothing: the first listener stays.
pub fn install(log: Log) {
    // An error means a listener is already there, which is the aim.
    let _ = tracing::subscriber::set_global_default(ToLog { log });
}

struct ToLog {
    log: Log,
}

impl Subscriber for ToLog {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        // Levels order the other way round: an error is the smallest.
        *metadata.level() <= Level::WARN
    }

    fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
        Some(tracing::level_filters::LevelFilter::WARN)
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        // Spans are not kept, so one id does for all of them.
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let metadata = event.metadata();
        let mut line = Line::default();
        event.record(&mut line);
        self.log.write(
            category(metadata),
            &line.finish(*metadata.level(), metadata.target()),
        );
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

/// Anything said by the code that talks to the background service is about
/// the service; the rest is a failure the app carried on from.
fn category(metadata: &Metadata<'_>) -> Category {
    let target = metadata.target();
    if target.contains("daemon") || target.contains("archcar") {
        Category::Service
    } else {
        Category::Error
    }
}

/// One event's message and fields, in the order they were given.
#[derive(Default)]
struct Line {
    message: String,
    fields: String,
}

impl Line {
    /// `warning: daemon call failed (archductor_rune::daemon::live) kind=TimedOut`.
    fn finish(self, level: Level, target: &str) -> String {
        let level = if level == Level::ERROR {
            "error"
        } else {
            "warning"
        };
        format!("{level}: {} ({target}){}", self.message, self.fields)
    }
}

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        // Writing to a `String` cannot fail.
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            let _ = write!(self.fields, " {}={value:?}", field.name());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Log, ToLog};

    /// Run `body` with a listener of its own, for this thread only, and
    /// return what reached the log.
    fn logged(body: impl FnOnce()) -> Vec<String> {
        let log = Log::memory();
        tracing::subscriber::with_default(ToLog { log: log.clone() }, body);
        log.entries()
    }

    #[test]
    fn a_warning_reaches_the_log_with_its_fields() {
        let lines = logged(|| {
            tracing::warn!(target: "archductor_rune::daemon::live", endpoint = %"this computer", kind = ?Some(3), "daemon call failed");
        });
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].ends_with(
                "[service] warning: daemon call failed (archductor_rune::daemon::live) endpoint=this computer kind=Some(3)\n"
            ),
            "{lines:?}"
        );
    }

    #[test]
    fn an_error_from_elsewhere_is_filed_as_an_error() {
        let lines = logged(|| tracing::error!(target: "archductor_rune::os::open", "no editor"));
        assert!(
            lines[0].ends_with("[error] error: no editor (archductor_rune::os::open)\n"),
            "{lines:?}"
        );
    }

    #[test]
    fn anything_quieter_than_a_warning_is_left_out() {
        let lines = logged(|| {
            tracing::info!("connected");
            tracing::debug!("asked");
            tracing::trace!("byte");
        });
        assert!(lines.is_empty(), "{lines:?}");
    }

    #[test]
    fn a_span_around_an_event_does_not_stop_it() {
        let lines = logged(|| {
            let span = tracing::warn_span!("request", id = 7);
            let _inside = span.enter();
            tracing::warn!("slow");
        });
        assert_eq!(lines.len(), 1, "{lines:?}");
    }

    #[test]
    fn a_message_of_several_lines_stays_one_entry() {
        let lines = logged(|| tracing::warn!(error = %"first\nsecond", "failed"));
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("error=first\\nsecond"), "{lines:?}");
    }
}
