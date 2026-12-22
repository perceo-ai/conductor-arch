//! Time the daemon's `list_attention` and `get_achievements` work against a
//! database copy, without a daemon.
//!
//! ```sh
//! sqlite3 "file:$HOME/.local/share/archductor/archductor.db?mode=ro" \
//!   "VACUUM INTO '/tmp/bench/archductor.db'"
//! cargo run --release -p archductor-core --example attention_bench -- /tmp/bench/archductor.db
//! ```
//!
//! Never point it at the live database: opening the store runs migrations.
//! The probe answers `None` for every session, so liveness falls back to the
//! recorded PID, exactly as the daemon does for a session it does not hold.
//! Git facts come from the stored copy, as on a cold daemon.
//!
//! `ATTENTION_BENCH_NO_MEMO=1` sweeps without the daemon's transcript memo
//! (every pass reads every transcript); `ATTENTION_BENCH_BREAKDOWN=1` adds a
//! per-thread and per-query split of where a sweep's time goes.

use std::path::PathBuf;
use std::time::Instant;

use archductor_core::agent_status::{
    collect_status_with_facts, now_ms, StatusFacts, TranscriptFactsMemo,
};
use archductor_core::attention::derive_attention;
use archductor_core::git_facts::GitFactCache;
use archductor_core::workspace::WorkspaceStore;

fn main() -> anyhow::Result<()> {
    let db_path = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("usage: attention_bench <copy-of-archductor.db>"),
    );
    let started = Instant::now();
    let store = WorkspaceStore::open_app(&db_path)?;
    println!("open_app (migrations): {:?}", started.elapsed());

    let git_facts = GitFactCache::default();
    // The daemon's memo. `ATTENTION_BENCH_NO_MEMO` measures the old path.
    let memo = TranscriptFactsMemo::default();
    let memo = std::env::var_os("ATTENTION_BENCH_NO_MEMO")
        .is_none()
        .then_some(&memo);
    for pass in ["cold", "warm", "warm"] {
        let started = Instant::now();
        let swept_at = now_ms();
        let report = collect_status_with_facts(
            &store,
            &db_path,
            None,
            swept_at,
            &mut |_| None,
            StatusFacts {
                git_facts: Some(&git_facts),
                transcripts: memo,
                watched: None,
            },
        )?;
        let tasks = store.list_background_tasks(false)?;
        let queue = derive_attention(&report, &tasks, swept_at);
        let sessions: usize = report.workspaces.iter().map(|w| w.sessions.len()).sum();
        println!(
            "list_attention {pass}: {:?} ({} workspaces, {} sessions, {} items)",
            started.elapsed(),
            report.workspaces.len(),
            sessions,
            queue.items.len()
        );
    }

    if std::env::var_os("ATTENTION_BENCH_BREAKDOWN").is_some() {
        breakdown(&store, &db_path)?;
        breakdown_warm(&store, &db_path)?;
    }

    for pass in ["cold", "warm"] {
        let started = Instant::now();
        let store = WorkspaceStore::open_app(&db_path)?;
        let summary = store.achievements_summary()?;
        println!(
            "get_achievements {pass}: {:?} ({} achievements)",
            started.elapsed(),
            summary.achievements.len()
        );
    }
    Ok(())
}

/// Per-thread cost of the sweep's two halves: reading the events, and
/// building the transcript from them.
fn breakdown(store: &WorkspaceStore, db_path: &std::path::Path) -> anyhow::Result<()> {
    use archductor_core::chat_transcript::{build_chat_transcript, TranscriptOptions};
    use archductor_core::provider_events::ProviderEventStore;
    let events = ProviderEventStore::new(db_path);
    for line in store.list_status_without_git()? {
        if line.workspace.status == "archived" {
            continue;
        }
        let mut threads = std::collections::BTreeSet::new();
        for process in store.list_sessions(&line.workspace.name)? {
            if let Some(thread) = process.chat_thread_id {
                threads.insert(thread);
            }
        }
        for thread in threads.into_iter().rev().take(4) {
            let started = Instant::now();
            let records = events.list_for_chat_thread(thread)?;
            let read = started.elapsed();
            let started = Instant::now();
            let turns = build_chat_transcript(
                &records,
                &TranscriptOptions {
                    workspace_root: Some(&line.workspace.path),
                    include_thinking: false,
                    full: false,
                },
            );
            println!(
                "  {} thread {thread}: {} events read {:?}, {} turns built {:?}",
                line.workspace.name,
                records.len(),
                read,
                turns.len(),
                started.elapsed()
            );
        }
    }
    Ok(())
}

/// Where a warm sweep's time goes once transcripts are memoized.
fn breakdown_warm(store: &WorkspaceStore, db_path: &std::path::Path) -> anyhow::Result<()> {
    use archductor_core::provider_interactions::ProviderInteractionStore;
    let interactions = ProviderInteractionStore::new(db_path.to_path_buf());
    let started = Instant::now();
    let lines = store.list_status_without_git()?;
    println!("  list_status_without_git: {:?}", started.elapsed());
    let mut threads_ms = std::time::Duration::ZERO;
    let mut sessions_ms = std::time::Duration::ZERO;
    let mut facts_ms = std::time::Duration::ZERO;
    let mut pending_ms = std::time::Duration::ZERO;
    let mut queued_ms = std::time::Duration::ZERO;
    let mut alive_ms = std::time::Duration::ZERO;
    for line in &lines {
        let started = Instant::now();
        store.list_chat_threads(&line.workspace.name)?;
        threads_ms += started.elapsed();
        let started = Instant::now();
        let sessions = store.list_sessions(&line.workspace.name)?;
        sessions_ms += started.elapsed();
        let started = Instant::now();
        store.stored_git_facts(&line.workspace.name)?;
        facts_ms += started.elapsed();
        for process in sessions.iter().rev().take(4) {
            let started = Instant::now();
            archductor_core::platform::process_alive(process.pid);
            alive_ms += started.elapsed();
            let Some(thread) = process.chat_thread_id else {
                continue;
            };
            let started = Instant::now();
            interactions.list(Some(thread), true)?;
            pending_ms += started.elapsed();
            let started = Instant::now();
            store.list_queued_chat_inputs(thread)?;
            queued_ms += started.elapsed();
        }
    }
    println!(
        "  list_chat_threads {threads_ms:?}, list_sessions {sessions_ms:?}, stored_git_facts {facts_ms:?}, \
         process_alive {alive_ms:?}, pending interactions {pending_ms:?}, queued inputs {queued_ms:?}"
    );
    Ok(())
}
