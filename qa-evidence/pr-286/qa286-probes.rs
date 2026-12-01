// qa review of PR #286 (perceo-ai/conductor-arch) — reviewer-authored probes.
//
// Applied to the head tree at 73054a6ab97f57f24337bec4d4c79b142552dd2c, run,
// then removed; the worktree was verified byte-identical to 73054a6a after.
// NOT for merge. Reproduce with:
//
//   probe 1+3 -> crates/core/src/archcar/server.rs, inside `mod tests`
//   probe 2   -> crates/core/src/repository.rs,     inside `mod tests`
//
//   QA286_OUT=/tmp/resp cargo test -p archductor-core --lib qa286_probe_response -- --nocapture
//   cargo test -p archductor-core --lib repository::tests::qa286_probe_remote_urls_bound_failure_and_hang -- --exact --test-threads=1 --nocapture
//   cargo test --release -p archductor-core --lib archcar::server::tests::qa286_probe_cold_chat_projection_direction -- --exact --ignored --nocapture


// ============================================================================
// PROBE 1 (criteria 1, 3, 4) — server.rs `mod tests`
// ============================================================================

    fn qa286_wire(item: crate::provider_projection::ProviderProjectionItem) -> ArchcarProjectionItem {
        ArchcarProjectionItem {
            id: item.id,
            sequence: item.sequence,
            render_class: item.render_class.as_str().to_owned(),
            role_label: item.render_class.role_label().to_owned(),
            title: item.title,
            body: item.body,
            status: item.status.as_str().to_owned(),
            stream_state: item.stream_state.as_str().to_owned(),
            timeline_seq: item.timeline_seq,
            parent_id: item.parent_id,
            background_agent: item.background_agent,
            images: item
                .images
                .into_iter()
                .map(|image| crate::archcar::protocol::ArchcarProjectionImage {
                    media_type: image.media_type,
                    bytes: image.bytes,
                })
                .collect(),
        }
    }

    /// qa probe: the pre-change order of operations, verbatim from
    /// f18c2cb1 server.rs (wire conversion first, then window selection).
    fn qa286_old_chat_projection_response(
        thread_id: i64,
        items: Vec<crate::provider_projection::ProviderProjectionItem>,
        limit: Option<usize>,
    ) -> ArchcarResponse {
        let items: Vec<ArchcarProjectionItem> =
            crate::provider_projection::drop_echoed_user_messages(items)
                .into_iter()
                .filter(provider_projection_item_is_relevant_chat_event)
                .map(qa286_wire)
                .collect();
        let total_top_level = crate::projection_window::count_top_level(&items);
        let active_subagent_count = crate::projection_window::active_subagent_count(&items);
        let leading_user_turn = limit
            .map(|limit| crate::projection_window::leading_user_turn(&items, limit))
            .unwrap_or(false);
        let items = match limit {
            Some(limit) => crate::projection_window::tail_top_level(items, limit),
            None => items,
        };
        ArchcarResponse::ChatProjection {
            thread_id,
            items,
            total_top_level,
            active_subagent_count,
            leading_user_turn,
        }
    }

    fn qa286_records_from_fixture(
        native: &str,
        dir: &std::path::Path,
    ) -> Vec<crate::provider_events::ProviderEventRecord> {
        let store = crate::provider_events::ProviderEventStore::new(dir.join("state.db"));
        let mut records = Vec::new();
        for (sequence, event) in
            crate::provider_adapters::claude_stream::parse_claude_stream_json_lines(native)
                .unwrap()
                .into_iter()
                .enumerate()
        {
            let mut draft =
                event.into_provider_event_draft(crate::provider_events::ProviderEventContext {
                    workspace_id: None,
                    chat_thread_id: None,
                    process_id: None,
                    occurred_at_ms: sequence as u64,
                    schema_version: 1,
                    adapter_version: "qa286-probe".to_owned(),
                });
            draft.provider_sequence = Some(sequence as i64);
            records.push(store.upsert_event(&draft).unwrap());
        }
        records
    }

    #[test]
    fn qa286_probe_response_equals_pre_change_path_on_every_real_fixture() {
        let out = std::path::PathBuf::from(std::env::var("QA286_OUT").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        let fixtures: [(&str, &str); 7] = [
            ("background_subagent",
             include_str!("../../tests/fixtures/claude_stream/background_subagent.jsonl")),
            ("basic_turn",
             include_str!("../../tests/fixtures/claude_stream/basic_turn.jsonl")),
            ("deferred_and_failed_results",
             include_str!("../../tests/fixtures/claude_stream/deferred_and_failed_results.jsonl")),
            ("image_read",
             include_str!("../../tests/fixtures/claude_stream/image_read.jsonl")),
            ("skill_invocation",
             include_str!("../../tests/fixtures/claude_stream/skill_invocation.jsonl")),
            ("subagents_and_background_tasks",
             include_str!("../../tests/fixtures/claude_stream/subagents_and_background_tasks.jsonl")),
            ("tools_hooks_limits",
             include_str!("../../tests/fixtures/claude_stream/tools_hooks_limits.jsonl")),
        ];
        let mut compared = 0usize;
        for (name, native) in fixtures {
            let temp = tempfile::tempdir().unwrap();
            let records = qa286_records_from_fixture(native, temp.path());
            assert!(!records.is_empty(), "{name} produced no records");
            // Pre-change input: the full projection, raw payloads built and redacted.
            let full_items = crate::provider_projection::provider_projection_from_records(&records).items;
            // Post-change input: the chat projection, raw payloads never built.
            let chat_items = crate::provider_projection::provider_chat_projection_from_records(&records);
            let rows = crate::projection_window::count_top_level(
                &crate::provider_projection::drop_echoed_user_messages(full_items.clone())
                    .into_iter()
                    .filter(provider_projection_item_is_relevant_chat_event)
                    .map(qa286_wire)
                    .collect::<Vec<_>>(),
            );
            for limit in [None, Some(0usize), Some(1), Some(rows.saturating_sub(1)),
                          Some(rows), Some(rows + 1), Some(150)] {
                let old = qa286_old_chat_projection_response(7, full_items.clone(), limit);
                let new = chat_projection_response(7, chat_items.clone(), limit);
                let old_json = serde_json::to_string(&old).unwrap();
                let new_json = serde_json::to_string(&new).unwrap();
                let tag = match limit { None => "nolimit".to_owned(), Some(n) => format!("limit{n}") };
                std::fs::write(out.join(format!("{name}.{tag}.old.json")), &old_json).unwrap();
                std::fs::write(out.join(format!("{name}.{tag}.new.json")), &new_json).unwrap();
                assert_eq!(old_json, new_json, "{name} {tag}: response differs");
                // Criterion 3, by execution: push the FULL items (raw payloads
                // present and redacted) through the NEW response builder. Same
                // bytes means nothing the diff skipped is observable here.
                let via_full = chat_projection_response(7, full_items.clone(), limit);
                assert_eq!(serde_json::to_string(&via_full).unwrap(), new_json,
                           "{name} {tag}: raw payload is observable in the response");
                compared += 1;
            }
            println!("qa286 fixture {name}: {} records, {rows} top-level rows", records.len());
        }
        println!("qa286: {compared} response pairs compared byte-for-byte");
    }

// ============================================================================
// PROBE 3 (criterion 6) — server.rs `mod tests`
// ============================================================================

    #[test]
    #[ignore = "qa286 perf probe; run explicitly with --ignored --nocapture --release"]
    fn qa286_probe_cold_chat_projection_direction() {
        use crate::provider_events::{ProviderEventKind, ProviderEventPhase, ProviderEventRecord};
        use serde_json::json;

        let rows: usize = std::env::var("QA286_ROWS").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
        let payload = json!({
            "api-key": "secret-value",
            "tool": "Bash",
            "arguments": {"command": "x".repeat(400), "description": "y".repeat(200)},
            "result": {"stdout": "z".repeat(800), "stderr": "", "exit_code": 0},
            "content": [{"type": "text", "text": "w".repeat(600)}],
        });
        let records: Vec<ProviderEventRecord> = (0..rows)
            .map(|index| ProviderEventRecord {
                id: index as i64 + 1,
                identity_key: format!("codex:thread-1:item-{index}"),
                provider: "codex".to_owned(),
                provider_event_id: None,
                provider_item_id: Some(format!("item-{index}")),
                provider_thread_id: Some("thread-1".to_owned()),
                provider_turn_id: None,
                parent_provider_item_id: None,
                parent_provider_thread_id: None,
                workspace_id: None,
                chat_thread_id: Some(7),
                process_id: Some(9),
                phase: ProviderEventPhase::Completed,
                kind: ProviderEventKind::Tool,
                provider_subtype: Some("tool_call".to_owned()),
                provider_sequence: Some(index as i64 + 1),
                received_sequence: index as i64 + 1,
                timeline_seq: Some(index as i64 + 1),
                occurred_at_ms: index as u64 + 1,
                normalized_payload: json!({"title": "Tool", "body": "ran a command"}),
                raw_json: payload.clone(),
                schema_version: 1,
                adapter_version: "qa286-probe".to_owned(),
                created_at: "now".to_owned(),
                updated_at: "now".to_owned(),
            })
            .collect();

        let median = |mut s: Vec<std::time::Duration>| { s.sort(); s[s.len() / 2] };
        let (mut old_s, mut new_s) = (Vec::new(), Vec::new());
        let (mut old_json, mut new_json) = (String::new(), String::new());
        for _ in 0..3 {
            let started = std::time::Instant::now();
            let items = crate::provider_projection::provider_projection_from_records(&records).items;
            let response = qa286_old_chat_projection_response(7, items, Some(150));
            old_s.push(started.elapsed());
            old_json = serde_json::to_string(&response).unwrap();

            let started = std::time::Instant::now();
            let items = crate::provider_projection::provider_chat_projection_from_records(&records);
            let response = chat_projection_response(7, items, Some(150));
            new_s.push(started.elapsed());
            new_json = serde_json::to_string(&response).unwrap();
        }
        assert_eq!(old_json, new_json, "responses diverged at {rows} rows");
        let (old, new) = (median(old_s), median(new_s));
        println!("qa286 perf: {rows} records, limit=150 -> old {old:?}, new {new:?}, \
                  speedup {:.2}x, response {} bytes (identical)",
                 old.as_secs_f64() / new.as_secs_f64(), new_json.len());
    }

// ============================================================================
// PROBE 2 (criterion 5) — repository.rs `mod tests`
// ============================================================================

    /// qa probe for criterion 5: the failure path, the concurrency bound, and
    /// the hang path, with the pre-change serial loop as the control.
    ///
    /// Runs alone (`--test-threads=1 --exact`) because it rewrites PATH for the
    /// whole process to install a slow `git`.
    #[test]
    fn qa286_probe_remote_urls_bound_failure_and_hang() {
        let temp = tempfile::tempdir().unwrap();
        let real_path = std::env::var("PATH").unwrap();

        // --- failure path, real git, no shim -------------------------------
        let good = temp.path().join("good");
        assert!(Command::new("git").args(["init", "-q"]).arg(&good).status().unwrap().success());
        assert!(Command::new("git").arg("-C").arg(&good)
            .args(["remote", "add", "origin", "https://example.invalid/good.git"])
            .status().unwrap().success());
        let not_a_repo = temp.path().join("plain");
        std::fs::create_dir_all(&not_a_repo).unwrap();
        let absent = temp.path().join("does-not-exist");
        // 11 entries so the failures straddle the 8-wide batch boundary.
        let mut inputs: Vec<(&std::path::Path, &str)> = vec![(good.as_path(), "origin"); 11];
        inputs[2] = (not_a_repo.as_path(), "origin");  // git exits non-zero
        inputs[7] = (absent.as_path(), "origin");      // -C on a missing dir
        inputs[8] = (good.as_path(), "nope");          // remote does not exist
        let urls = repository_remote_urls(&inputs);
        assert_eq!(urls.len(), 11);
        for (index, url) in urls.iter().enumerate() {
            let expected = if [2usize, 7, 8].contains(&index) { None }
                           else { Some("https://example.invalid/good.git") };
            assert_eq!(url.as_deref(), expected, "slot {index}");
        }
        println!("qa286 failure path: 11 slots, failures at 2/7/8 -> None, order intact");

        // --- concurrency bound and hang path, with a slow `git` shim -------
        let bin = temp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let marker = temp.path().join("starts.log");
        let shim = bin.join("git");
        std::fs::write(&shim, format!(
            "#!/bin/sh\necho start >> {marker}\nsleep 3\necho https://example.invalid/slow.git\n",
            marker = marker.display())).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let started = || std::fs::read_to_string(&marker).map(|t| t.lines().count()).unwrap_or(0);
        // PREPEND, do not clobber: the shim's own `sleep` must still resolve.
        std::env::set_var("PATH", format!("{}:{}", bin.display(), real_path));

        let owned: Vec<(std::path::PathBuf, String)> =
            (0..9).map(|_| (good.clone(), "origin".to_owned())).collect();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let parallel_started = std::time::Instant::now();
        std::thread::spawn({
            let owned = owned.clone();
            move || {
                let refs: Vec<(&std::path::Path, &str)> =
                    owned.iter().map(|(p, n)| (p.as_path(), n.as_str())).collect();
                done_tx.send(repository_remote_urls(&refs)).unwrap();
            }
        });
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let in_flight = started();
        // Not returned yet: there is no timeout, a slow `git` blocks the caller.
        assert!(done_rx.recv_timeout(std::time::Duration::from_millis(10)).is_err(),
                "call returned while git was still sleeping");
        let urls = done_rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
        let parallel = parallel_started.elapsed();
        assert_eq!(urls.len(), 9);
        assert!(urls.iter().all(|u| u.as_deref() == Some("https://example.invalid/slow.git")));
        assert_eq!(started(), 9, "every slot must still be resolved");
        println!("qa286 bound: {in_flight} of 9 `git` invocations in flight at t=1.2s \
                  (batch width 8); 9 slots resolved; parallel wall {parallel:?}");

        // --- pre-change control: the serial loop base ran -----------------
        std::fs::write(&marker, "").unwrap();
        let serial_started = std::time::Instant::now();
        let serial: Vec<Option<String>> = owned.iter()
            .map(|(p, n)| crate::workspace::repository_remote_url(p, n)).collect();
        let serial_elapsed = serial_started.elapsed();
        assert_eq!(serial, urls, "parallel result differs from the serial result");
        println!("qa286 control: serial wall {serial_elapsed:?} vs parallel {parallel:?} \
                  for 9 repositories at 3s per `git`");

        std::env::set_var("PATH", real_path);
        // No orphaned children: Command::output() reaps every child it spawns.
        let leftovers = Command::new("sh").arg("-c")
            .arg("ps -eo stat= | grep -c '^Z' || true").output().unwrap();
        println!("qa286 zombies after the run: {}",
                 String::from_utf8_lossy(&leftovers.stdout).trim());
        assert_eq!(in_flight, 8, "concurrency bound is not 8");
    }
