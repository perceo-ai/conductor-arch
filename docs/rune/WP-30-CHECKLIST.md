# WP-30 parity checklist

One row for every row in [Part 1 of `PARITY.md`](PARITY.md#part-1-feature-inventory),
sections 1.2 to 1.8. Section 1.1 lists what the Electron app never had, so
it has no rows here.

The order at the end is fixed by the owner. When no row below says `todo`
or `fail` and every CI lane is green, the side-by-side dev build is made
and the owner uses it next to the Electron app. The switch-over (moving
`desktop/` to `archive/desktop/`, and the v1.0.0 release changes) is
prepared as a draft and waits for the owner's explicit go-ahead.

`tests/quality/parity_checklist.rs` keeps this file in step with Part 1: it
fails when a Part 1 row has no row here, when an ID or name drifts, or when
a row claims a result without proof.

## How to fill in a row

Edit only the rows in your own slice's section, and only the Result, Proof
and Notes cells. Don't reorder rows or change an ID, a name or a package.
If a row belongs in another slice, say so in Notes and tell the lead
(slice E) instead of moving it.

| Result | Meaning | Proof must hold |
|---|---|---|
| `todo` | Not checked yet | Nothing |
| `pass` | Rune does what the row says, and an automated test exercises it | The test, as `path::test_name` relative to `crates/rune-desktop/`, or a snapshot path |
| `changed` | Rune differs on purpose, and a test covers the new behavior | The test, as for `pass`. Notes says what changed and why, and the difference is also listed under [Intentional differences](#intentional-differences) |
| `manual` | Cannot be automated (screen reader, real-window performance, OS integration) | A link to the entry under [Manual checks](#manual-checks) with the steps and the recorded result |
| `fail` | Rune does not do it yet | The issue link. Every `fail` has an issue; none is dropped silently |

A test counts when it exercises the behavior: scripted input through
`testing::Harness`, a daemon round trip against the fake daemon, or a
snapshot of a state that only the behavior can produce. A test that only
renders the screen does not count. Where one row covers several behaviors,
list one test per behavior, separated by `<br>`.

A row with both automated and manual parts is `pass` with the manual part
linked in Notes.

## Slice A: chat and Archductors

Packages WP-09 to WP-14, WP-23. 26 rows.

| ID | Part 1 row | Package | Result | Proof | Notes |
|---|---|---|---|---|---|
| 1.2.14 | OS notifications | WP-14 | todo | | |
| 1.2.15 | Do-not-disturb | WP-14 | todo | | |
| 1.4.01 | Chat tabs | WP-12 | todo | | |
| 1.4.03 | Timeline data | WP-09 | todo | | |
| 1.4.04 | Virtualization | WP-09 | todo | | |
| 1.4.05 | Follow bottom and anchoring | WP-09 | todo | | |
| 1.4.06 | Message rail | WP-09 | todo | | |
| 1.4.07 | Generation loader | WP-09 | todo | | |
| 1.4.08 | Row types | WP-10 | todo | | |
| 1.4.09 | Card details | WP-10 | todo | | |
| 1.4.10 | Images | WP-10 | todo | | |
| 1.4.11 | Markdown | WP-09 | todo | | |
| 1.4.12 | File chips | WP-10 | todo | | |
| 1.4.13 | Fork | WP-12 | todo | | |
| 1.4.14 | Find in chat | WP-13 | todo | | |
| 1.4.15 | Composer input | WP-11 | todo | | |
| 1.4.16 | Mentions | WP-11 | todo | | |
| 1.4.17 | Paste attachments | WP-11 | todo | | |
| 1.4.18 | Controls | WP-11 | todo | | |
| 1.4.19 | Sending | WP-11 | todo | | |
| 1.4.20 | Drafts | WP-11 | todo | | |
| 1.4.21 | New-chat intro | WP-12 | todo | | |
| 1.4.22 | Interactions | WP-13 | todo | | |
| 1.4.23 | Busy state and chime | WP-14 | todo | | |
| 1.4.24 | Watch digest card | WP-10 | todo | | |
| 1.6.05 | Archductor | WP-23 | todo | | |

## Slice B: workspace view

Packages WP-07, WP-08, WP-15 to WP-19. 17 rows.

| ID | Part 1 row | Package | Result | Proof | Notes |
|---|---|---|---|---|---|
| 1.3.06 | Workspace panes | WP-07 | todo | | |
| 1.3.07 | Top bar | WP-07 | todo | | |
| 1.3.08 | Workbench layout | WP-08 | todo | | |
| 1.3.09 | Layout edit mode | WP-08 | todo | | |
| 1.4.02 | File tab | WP-16 | todo | | |
| 1.5.01 | Files | WP-16 | todo | | |
| 1.5.02 | File viewer | WP-16 | todo | | |
| 1.5.03 | Review comments | WP-15 | todo | | |
| 1.5.04 | Diff | WP-15 | todo | | |
| 1.5.05 | Changes | WP-15 | todo | | |
| 1.5.06 | Checks | WP-17 | todo | | |
| 1.5.07 | PR strip | WP-17 | todo | | |
| 1.5.08 | Review button | WP-17 | todo | | |
| 1.5.09 | Summary | WP-19 | todo | | |
| 1.5.10 | Context | WP-19 | todo | | |
| 1.5.11 | Todos, Checkpoints, Processes, Timeline | WP-19 | todo | | |
| 1.5.12 | Terminal dock | WP-18 | todo | | |

## Slice C: navigation and global flows

Packages WP-04, WP-06, WP-20 to WP-22. 13 rows.

| ID | Part 1 row | Package | Result | Proof | Notes |
|---|---|---|---|---|---|
| 1.2.19 | `gh` and `git` calls from the app | WP-20 | todo | | |
| 1.3.01 | Pages | WP-07 | todo | | |
| 1.3.02 | Sidebar | WP-06 | todo | | |
| 1.3.03 | Workspace row | WP-06 | todo | | |
| 1.3.04 | Peeks | WP-06 | todo | | |
| 1.3.05 | Client switcher | WP-06 | todo | | |
| 1.3.10 | Command palette | WP-04 | todo | | |
| 1.3.11 | Shortcuts | WP-04 | todo | | |
| 1.3.13 | Dialogs | WP-20 | todo | | |
| 1.6.01 | Dashboard | WP-21 | todo | | |
| 1.6.02 | History | WP-21 | todo | | |
| 1.6.03 | Attention | WP-22 | todo | | |
| 1.6.04 | Achievements | WP-22 | todo | | |

## Slice D: settings and hosts

Packages WP-24 to WP-27. 12 rows.

| ID | Part 1 row | Package | Result | Proof | Notes |
|---|---|---|---|---|---|
| 1.2.11 | Tailscale discovery | WP-26 | pass | `src/screens/settings/machines/tests.rs::adding_a_machine_verifies_it_before_saving_then_switches_to_it` | Discovery itself is core's `archcar::tailscale`, tested in `crates/core`. A real tailnet is manual check M2 in the [slice notes](parity-checklist/settings-hosts.md) |
| 1.2.12 | Phone pairing QR | WP-27 | changed | `src/screens/host_setup/pairing/tests.rs::the_pairing_window_shows_the_code_and_closes_with_escape_or_its_button`<br>`src/screens/host_setup/pairing/tests.rs::the_token_never_reaches_a_tree_a_dump_a_debug_print_or_the_log`<br>`src/screens/host_setup/pairing/tests.rs::a_code_on_show_is_drawn_again_when_the_token_is_replaced`<br>`src/screens/host_setup/pairing/tests.rs::on_another_machine_the_card_says_it_is_about_this_computer` | The window follows the app theme, has a close button and closes on Escape. Scanning with a phone is manual check M1 in the [slice notes](parity-checklist/settings-hosts.md) |
| 1.2.18 | macOS file access | WP-27 | pass | `src/screens/host_setup/readiness/tests.rs::coming_back_from_settings_restarts_the_service_and_checks_again`<br>`src/screens/host_setup/readiness/tests.rs::a_restart_that_fails_says_so_and_can_be_retried`<br>`src/screens/host_setup/readiness/tests.rs::opening_settings_that_fails_says_so` | The real privacy pane is manual check M3 in the [slice notes](parity-checklist/settings-hosts.md) |
| 1.3.14 | Setup gate | WP-27 | changed | `src/screens/host_setup/readiness/tests.rs::the_gate_is_a_modal_that_keeps_focus_and_cannot_be_dismissed`<br>`src/screens/host_setup/readiness/tests.rs::checking_again_clears_the_gate_once_the_machine_is_ready`<br>`src/screens/host_setup/readiness/tests.rs::the_file_access_gate_can_be_put_off_for_this_run`<br>`src/screens/host_setup/readiness/tests.rs::the_remote_gate_offers_this_computer_and_no_local_actions`<br>`src/screens/host_setup/readiness/tests.rs::a_probe_that_fails_does_not_gate_the_app` | A modal that keeps keyboard focus; Electron drew a scrim that did not |
| 1.3.16 | Cross-daemon moves | WP-26 | pass | `src/screens/settings/machines/tests.rs::copying_a_workspace_here_leaves_the_original_running`<br>`src/screens/settings/machines/tests.rs::moving_stops_for_running_agents_until_told_to_stop_them`<br>`src/screens/settings/machines/tests.rs::moving_asks_where_to_clone_when_the_target_lacks_the_repository`<br>`src/screens/settings/machines/tests.rs::a_move_reaches_its_own_machines_whatever_is_selected` | Same core function as `archductor remote transfer` |
| 1.7.01 | General | WP-24 | changed | `src/screens/settings/tests.rs::choosing_an_agent_sets_its_default_model`<br>`src/screens/settings/tests.rs::a_shortcut_is_rebound_refused_when_taken_and_reset`<br>`src/screens/settings/tests/hosts.rs::what_general_sets_is_kept_on_this_device_across_a_restart` | Agent then model; shortcuts are recorded by pressing keys, and a taken one is refused instead of stolen |
| 1.7.02 | Appearance | WP-25 | changed | `src/screens/settings/tests/appearance.rs::picking_an_accent_changes_the_app_at_once_and_save_keeps_it`<br>`src/screens/settings/tests/appearance.rs::a_color_is_set_previewed_saved_and_reset`<br>`src/screens/settings/tests/appearance.rs::an_invalid_color_is_refused_with_a_message`<br>`src/screens/settings/tests/appearance.rs::a_file_from_the_previous_app_loads_and_what_is_saved_reads_back`<br>`src/screens/settings/tests/appearance.rs::discarding_or_leaving_puts_the_saved_look_back` | Previews while Settings is open; bad values are refused on the row; inline color tables can be edited; the look is always this computer's |
| 1.7.03 | Clients | WP-26 | changed | `src/screens/settings/machines/tests.rs::switching_selects_the_machine_and_forgetting_it_comes_back_here`<br>`src/screens/settings/tests/hosts.rs::the_cards_act_from_settings_and_destructive_ones_ask_first`<br>`src/screens/host_setup/service/tests.rs::installing_sends_the_typed_address_and_shows_the_running_service`<br>`src/screens/host_setup/pairing/tests.rs::replacing_the_token_asks_first`<br>`src/screens/host_setup/mcp/tests.rs::registering_one_agent_asks_the_daemon_for_that_agent_only` | Called Machines. One add dialog; the token is never drawn as text; destructive actions ask first; tools for agents sit under Agents |
| 1.7.04 | Agents | WP-27 | changed | `src/screens/settings/tests/hosts.rs::every_host_card_is_in_its_settings_section_dark_and_light`<br>`src/screens/host_setup/readiness/tests.rs::install_links_open_in_the_browser`<br>`src/screens/host_setup/skills/tests.rs::changing_the_selection_replans_and_apply_sends_exactly_that_selection`<br>`src/screens/settings/tests.rs::the_recovery_check_reports_what_it_did` | The recovery check moved to Advanced |
| 1.7.05 | Usage | WP-27 | pass | `src/screens/settings/tests/hosts.rs::a_section_reads_its_cards_when_it_opens_and_not_before`<br>`src/screens/host_setup/usage/tests.rs::refresh_asks_the_machine_to_look_again_and_keeps_the_old_answer_on_failure`<br>`src/screens/host_setup/usage/tests.rs::meters_say_their_value_in_words` |  |
| 1.7.06 | Repository behavior | WP-24 | changed | `src/screens/settings/tests/repository.rs::a_repository_setting_is_saved_and_its_source_label_follows`<br>`src/screens/settings/tests/repository.rs::leaving_unsaved_changes_asks_first`<br>`src/screens/settings/tests/repository.rs::a_prompt_pack_switches_at_once`<br>`src/screens/settings/repository/table.rs::every_value_a_row_writes_is_one_the_cli_and_the_daemon_read` | Leaving with unsaved edits asks first; a failed load cannot be saved over; "First tab shown" offers only the tabs the daemon accepts |
| 1.7.07 | Advanced | WP-24 | changed | `src/screens/settings/tests/hosts.rs::the_update_check_says_up_to_date_behind_or_why_it_could_not_tell`<br>`src/screens/host_setup/daemon_update/tests.rs::updating_while_agents_work_warns_and_update_anyway_asks_first`<br>`src/screens/host_setup/daemon_update/tests.rs::an_update_is_done_when_the_machine_comes_back_on_the_new_version` | The machine's update card is under Machines; installing an app update is 1.2.20 (WP-29) |

## Slice E: foundation, window and switch-over

Packages WP-01 to WP-03, WP-05, WP-28, WP-29. 24 rows.

| ID | Part 1 row | Package | Result | Proof | Notes |
|---|---|---|---|---|---|
| 1.2.01 | Main window | WP-28 | todo | | |
| 1.2.02 | Drag regions | WP-28 | todo | | |
| 1.2.03 | Keeps running hidden | WP-28 | todo | | |
| 1.2.04 | Lifecycle | WP-28 | todo | | |
| 1.2.05 | Focus signal | WP-28 | pass | `src/os/tests.rs::coming_back_to_the_window_re_reads_the_inventory`<br>`src/screens/workspace/tests.rs::coming_back_to_the_window_reads_everything_again` | Archductors come with the inventory read. Git revisions on focus have no test of their own yet |
| 1.2.06 | Daemon sidecar | WP-01 | todo | | |
| 1.2.07 | Transports | WP-01 | pass | `src/daemon/live/tests.rs::a_request_gets_its_reply_at_the_endpoint_core_names`<br>`src/daemon/live/machines_tests.rs::a_machine_is_saved_only_once_it_answers_and_where_the_cli_reads_it`<br>`src/daemon/error.rs::ssh_failures_are_told_apart_by_what_ssh_printed` | Unix socket and token TCP are round trips. Windows loopback TCP and the SSH proxy are core's code, tested in `crates/core`; SSH end to end is in the manual smoke matrix |
| 1.2.08 | Framing | WP-01 | changed | `src/daemon/live/tests.rs::a_closed_stream_ends_and_a_new_one_can_be_opened`<br>`src/daemon/bounded.rs::a_request_that_outlasts_the_bound_times_out`<br>`src/daemon/limits.rs::the_request_bound_is_thirty_seconds`<br>`src/daemon/tests.rs::a_gap_in_the_event_stream_is_followed_by_a_full_re_read`<br>`src/daemon/limits.rs::retries_back_off_and_stay_bounded` | Reconnect backs off from 500 ms to 15 s instead of retrying every 500 ms forever |
| 1.2.09 | Daemon selection | WP-01 | pass | `src/daemon/machines/tests.rs::an_environment_pin_outranks_the_saved_selection`<br>`src/daemon/machines/tests.rs::the_app_follows_a_selection_the_cli_made`<br>`src/daemon/events/tests.rs::a_selection_changed_elsewhere_moves_the_stream_to_the_new_machine` |  |
| 1.2.10 | Saved clients | WP-01 | pass | `src/daemon/machines/tests.rs::the_cli_and_the_app_agree_on_the_selection_after_the_app_switches`<br>`src/daemon/machines/tests.rs::summaries_carry_no_token`<br>`src/daemon/machines/tests.rs::saving_validates_and_never_duplicates_an_address` | The files are core's, shared with the CLI. The Settings rows are 1.7.03 (slice D) |
| 1.2.13 | Folder picker | WP-28 | pass | `src/os/tests.rs::the_folder_picker_returns_the_chosen_folder` |  |
| 1.2.16 | Open external | WP-28 | pass | `src/os/tests.rs::web_links_go_to_the_browser`<br>`src/os/tests.rs::paths_open_in_the_file_manager_the_default_app_and_editors`<br>`src/os/tests.rs::local_actions_do_nothing_but_explain_on_a_remote_machine`<br>`src/os/tests.rs::failures_say_what_to_do` | This is the OS layer. The top bar's Open menu is 1.3.07 (slice B) |
| 1.2.17 | Link policy | WP-28 | changed | `src/os/links.rs::the_policy_table`<br>`src/os/tests.rs::other_links_are_refused_with_a_notice`<br>`src/screens/workspace/chat/tests/cards.rs::a_file_name_in_a_message_is_a_link_that_opens_the_file` | A refused link says so in a notice instead of being swallowed silently |
| 1.2.20 | App updater | WP-29 | todo | | |
| 1.2.21 | Logging | WP-01 | changed | `src/os/log.rs::entries_are_appended_and_the_directory_is_created`<br>`src/os/log.rs::a_full_file_rotates_and_old_files_are_capped`<br>`src/os/tests.rs::caption_buttons_act_on_the_window` | `logs/rune-desktop.log` with a fixed set of categories, rotated at 1 MiB with 3 files kept (CLEANUP.md §1). Window, open and error entries only: requests and events are not logged one by one |
| 1.2.22 | Packaging | WP-29 | todo | | |
| 1.3.12 | Context menus | WP-02 | pass | `src/ui/overlay/tests.rs::a_context_menu_opens_on_right_click_and_from_the_keyboard`<br>`src/screens/workspace/workbench/tests.rs::a_panel_is_hidden_from_its_tab_and_restored_from_the_layout_menu` | The shared menu and its keyboard path. Each menu's items belong to the row of the screen that owns it |
| 1.3.15 | Toasts | WP-02 | todo | | |
| 1.8.01 | Themes | WP-05 | changed | `src/settings/appearance/live_tests.rs::system_mode_follows_the_computer_while_the_app_runs`<br>`src/settings/appearance/live_tests.rs::a_change_saved_in_the_daemon_is_drawn_on_the_next_frame`<br>`src/settings/appearance/live_tests.rs::the_first_frame_uses_the_look_this_device_remembers`<br>`src/daemon/inventory/tests.rs::another_machine_does_not_bring_its_own_look` | The look always comes from this computer, never from the machine connected to (PARITY.md 3.5) |
| 1.8.02 | Accents | WP-05 | pass | `src/settings/appearance/tests.rs::a_preset_accent_adapts_to_the_mode`<br>`src/screens/settings/tests/appearance.rs::picking_an_accent_changes_the_app_at_once_and_save_keeps_it`<br>`src/theme/tests.rs::the_default_is_dark_champagne_compact` |  |
| 1.8.03 | Density | WP-05 | pass | `src/screens/settings/tests/appearance.rs::discarding_or_leaving_puts_the_saved_look_back`<br>`src/settings/appearance/live_tests.rs::a_change_saved_in_the_daemon_is_drawn_on_the_next_frame`<br>`src/theme/sheet/tests.rs::every_density_has_a_sheet` |  |
| 1.8.04 | Color tokens | WP-05 | pass | `src/theme/overrides.rs::every_key_changes_the_token_it_names_and_nothing_is_set_by_default`<br>`src/screens/settings/tests/appearance.rs::a_color_is_set_previewed_saved_and_reset`<br>`src/screens/settings/tests/appearance.rs::an_invalid_color_is_refused_with_a_message` |  |
| 1.8.05 | Fonts | WP-05 | todo | | |
| 1.8.06 | Motion | WP-05 | todo | | |

## Cleanup while porting

Each work package in `PARITY.md` and each appendix A1 to A5 ends with a
"Cleanup while porting" list. Each slice confirms the lists for its own
packages were fixed, not copied, and records the result here. The lead
covers the appendix lists and [`CLEANUP.md`](CLEANUP.md).

| Slice | Lists | Result | Notes |
|---|---|---|---|
| A | WP-09 to WP-14, WP-23; A3 | todo | |
| B | WP-07, WP-08, WP-15 to WP-19; A4 | todo | |
| C | WP-04, WP-06, WP-20 to WP-22; A2 | todo | |
| D | WP-24 to WP-27; A5 | pass | 51 items checked against the code: 41 fixed, 10 left with a reason each (daemon changes, owner decisions). The table is in the [slice notes](parity-checklist/settings-hosts.md) |
| E | WP-01 to WP-03, WP-05, WP-28 to WP-30; A1; `CLEANUP.md` | todo | |

## Sweeps

These cut across every screen. The lead (slice E) owns them.

| Sweep | Result | Proof | Notes |
|---|---|---|---|
| Keyboard only: every action reachable, focus always visible | todo | | |
| Accessibility tree: a role and a label on every interactive element, on every screen | todo | | |
| Screen readers: VoiceOver, NVDA and Orca on the main flows | todo | | |
| Performance: a long chat, in the real binary | todo | | |
| Performance: a large inventory, in the real binary | todo | | |
| Manual smoke: macOS | todo | | |
| Manual smoke: Windows | todo | | |
| Manual smoke: Linux X11 | todo | | |
| Manual smoke: Linux Wayland | todo | | |
| CLI parity: every user-visible flow with a CLI equivalent, outside settings and hosts | todo | | |
| CLI parity: settings and hosts (slice D) | pass | `src/daemon/machines/tests.rs::the_cli_and_the_app_agree_on_the_selection_after_the_app_switches`<br>`src/screens/settings/repository/table.rs::every_value_a_row_writes_is_one_the_cli_and_the_daemon_read` | Flow by flow in the [slice notes](parity-checklist/settings-hosts.md) |
| Docs: `docs/manual-testing-checklist.md`, `progress.md` and `CLAUDE.md` describe the Rune app | todo | | |
| Old names gone: `lc-` prefixes, "GTK parity" comments, `CommandCenter`, `WorkspaceTabs` | todo | | |
| Side-by-side dev build: "Archductor Rune Dev" with its own bundle id and app-data folder, the same daemon, and no auto-update to or from the production channel; a CI workflow or script produces a signed macOS build | todo | | Starts only when every row above is done and every lane is green |
| Owner dogfooding: the coordinator installs the dev build next to the Electron app; every gap the owner reports is fixed or has an issue | todo | | |
| Switch-over: `desktop/` moved to `archive/desktop/`, out of active CI and release jobs; v1.0.0 release changes | todo | | A draft pull request only, until the owner gives an explicit go-ahead |

## Manual checks

One entry per check that cannot be automated. Each entry has a heading the
row links to, the steps, the platform and build it ran on, the date, and
what happened.

None recorded yet.

## Intentional differences

Everything marked `changed` above, in one list for the owner to agree to.

| ID | Electron | Rune | Why | Owner agreed |
|---|---|---|---|---|
| 1.2.08 | The event stream reconnects every 500 ms, forever | Waits 500 ms, then doubles up to 15 s | A machine that is off is not asked twice a second for hours | |
| 1.2.17 | A link with an unknown scheme does nothing | It does nothing and a notice says the link was not opened | A click that does nothing reads as a bug | |
| 1.2.21 | `desktop.log`, growing without bound, one line per request, event and UI action | `logs/rune-desktop.log`, rotated at 1 MiB, 3 files kept; window, open and error entries | CLEANUP.md §1: unbounded file, free-text categories | |
| 1.8.01 | Theme and the rest of the look come from whichever daemon is connected | Always from this computer | PARITY.md 3.5: connecting to a server should not change how the app looks | |
| 1.2.12 | A separate light page, nothing focusable, no Escape | A themed window with a close button and Escape | It holds a secret and must be easy to close | |
| 1.3.14 | A scrim that does not hold focus | A modal that keeps focus until the machine is ready | Keys must not reach the app behind it | |
| 1.7.01 | Model only; a free-text chord per shortcut, a taken one stolen silently | Agent then model; keys are recorded, a taken chord is refused | No silent loss of a shortcut | |
| 1.7.02 | Applies on Save only; a bad value is dropped; the selected daemon's look | Previews until Save or Discard; bad values refused on the row; always this computer's look | PARITY.md §3.5 | |
| 1.7.03 | "Clients" under "Archcars"; two add forms; token shown as text; one-click remove and rotate | "Machines"; one add dialog; token copied, never drawn; destructive actions ask first | PARITY.md §3.5 and WP-26, WP-27 cleanup | |
| 1.7.04 | Recovery check under Agents; MCP registration under Clients | Recovery under Advanced; tools for agents under Agents | Each card sits with what it is about | |
| 1.7.06 | Leaving with unsaved edits discards them; "First tab shown" offers Files and Intel, which the daemon refuses | Leaving asks first; only accepted tabs are offered | No silent loss; Save cannot fail on a listed choice | |
| 1.7.07 | Daemon update card under Advanced; app download and restart | The machine's updates under Machines; the app check only | Installing the app is WP-29 | |

## Open issues

Every `fail` row and every bug the sweep found that is not fixed yet.

| ID | Issue | Summary |
|---|---|---|
