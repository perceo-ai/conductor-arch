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
| 1.2.19 | `gh` and `git` calls from the app | WP-20 | pass | `src/os/github.rs::repositories_are_read_from_pages_newest_first`<br>`src/os/github.rs::work_merges_issues_and_pull_requests_by_recency`<br>`src/os/github.rs::the_avatar_comes_from_the_remote`<br>`src/os/github.rs::a_missing_or_failing_tool_is_told_apart`<br>`src/os/tests.rs::github_lists_arrive_as_a_state_change`<br>`src/screens/dialogs/tests.rs::a_picked_repository_is_cloned_into_the_chosen_folder` | The tool is scripted in tests; a real `gh` run is in the manual smoke matrix |
| 1.3.01 | Pages | WP-07 | pass | `src/state/nav.rs::going_somewhere_new_drops_forward_history`<br>`src/state/nav.rs::renames_and_deletions_are_followed_through_history`<br>`src/shell/sidebar/tests.rs::clicking_a_workspace_opens_its_screen`<br>`src/shell/sidebar/tests.rs::a_deleted_workspace_leaves_the_screen_and_the_history`<br>`src/shell/palette/tests.rs::lists_workspaces_and_archductors_but_never_archived_ones` |  |
| 1.3.02 | Sidebar | WP-06 | pass | `src/shell/sidebar/tests.rs::lists_pages_archductors_and_workspaces_by_repository`<br>`src/shell/sidebar/tests.rs::typing_in_the_filter_narrows_both_lists`<br>`src/shell/sidebar/tests.rs::folding_a_section_hides_its_rows_and_is_remembered`<br>`src/shell/sidebar/tests.rs::a_daemon_event_refreshes_the_lists`<br>`src/shell/sidebar/view/tests.rs::arrow_keys_move_through_the_rows`<br>`src/shell/sidebar/view/tests.rs::the_grip_is_named_and_the_width_stays_within_the_one_pair_of_limits`<br>`src/shell/sidebar/view/tests.rs::pictures_of_the_collapsed_sidebar` | The add-repository, new-workspace and add-machine buttons reach their dialogs in #406 |
| 1.3.03 | Workspace row | WP-06 | pass | `src/shell/sidebar/tests.rs::rows_say_what_their_glyphs_show`<br>`src/shell/sidebar/model/tests.rs::pinned_workspaces_lead_their_repository`<br>`src/shell/sidebar/model/tests.rs::rows_carry_selection_and_watch_state`<br>`src/shell/sidebar/update/tests.rs::pinning_moves_a_row_to_the_top_and_survives_a_restart`<br>`src/shell/sidebar/update/tests.rs::renaming_updates_the_row_and_keeps_its_pin`<br>`src/shell/sidebar/update/tests.rs::archiving_asks_first`<br>`src/shell/sidebar/update/tests.rs::deleting_says_what_is_lost_and_asks_first`<br>`src/shell/sidebar/view/tests.rs::pictures_of_a_row_in_each_status` | Archive and delete ask first (PARITY.md 3.5) |
| 1.3.04 | Peeks | WP-06 | pass | `src/ui/peek.rs::opens_after_the_pointer_rests_and_not_before`<br>`src/ui/peek.rs::sweeping_across_rows_opens_nothing`<br>`src/ui/peek.rs::the_pointer_can_cross_into_the_card`<br>`src/ui/peek.rs::focus_opens_at_once_and_blur_or_escape_closes`<br>`src/shell/sidebar/view/tests.rs::pictures_of_an_open_peek_card` |  |
| 1.3.05 | Client switcher | WP-06 | pass | `src/shell/sidebar/machine/tests.rs::the_switcher_lists_machines_and_switches`<br>`src/shell/sidebar/machine/tests.rs::the_switcher_leads_to_adding_and_managing_machines`<br>`src/shell/sidebar/machine/tests.rs::a_list_that_cannot_be_read_says_so`<br>`src/shell/sidebar/machine/tests.rs::an_app_started_for_one_machine_offers_no_switch` | Called "machine" in Rune (PARITY.md 3.5). Tailscale suggestions have no test here; they belong to the add-machine dialog, slice D |
| 1.3.10 | Command palette | WP-04 | pass | `src/shell/palette/tests.rs::either_shortcut_opens_it_and_the_same_shortcut_closes_it`<br>`src/shell/palette/tests.rs::typing_filters_and_enter_runs_the_command`<br>`src/shell/palette/tests.rs::arrows_move_the_highlight_and_typing_puts_it_back_on_the_best_match`<br>`src/shell/palette/tests.rs::lists_workspaces_and_archductors_but_never_archived_ones`<br>`src/shell/palette/tests.rs::offers_only_what_can_run_now`<br>`src/shell/palette/tests.rs::what_was_run_is_listed_first_next_time`<br>`src/shell/palette/tests.rs::is_a_dialog_with_a_combobox_that_announces_the_active_option`<br>`src/shell/palette/tests.rs::a_file_of_the_workspace_on_screen_is_found_and_opens_in_its_file_tab`<br>`src/shell/palette/tests.rs::files_are_not_offered_away_from_a_workspace`<br>`src/shell/palette/tests.rs::new_archductor_is_a_command_that_opens_its_dialog` | Archived workspaces are left out and recent commands lead (PARITY.md WP-04 cleanup). "Switch theme" and "Cycle accent" are not palette entries; Appearance settings change them |
| 1.3.11 | Shortcuts | WP-04 | pass | `src/commands/tests.rs::every_command_has_one_row_and_a_unique_id`<br>`src/commands/tests.rs::default_shortcuts_parse_and_do_not_conflict`<br>`src/commands/tests.rs::a_shortcut_runs_its_command`<br>`src/commands/tests.rs::a_shortcut_typed_in_a_text_field_fires_only_if_the_command_allows_it`<br>`src/commands/tests.rs::a_rebound_shortcut_takes_effect_and_survives_a_restart`<br>`src/commands/tests.rs::rebinding_refuses_taken_keys_and_keys_that_type`<br>`src/shell/tests.rs::the_shortcut_list_names_every_command_and_its_keys`<br>`src/shell/tests.rs::holding_alt_shows_hints_and_letting_go_hides_them`<br>`src/shell/tests.rs::merging_asks_first_and_only_then_asks_the_daemon`<br>`src/shell/tests.rs::archiving_and_pushing_ask_first_too`<br>`src/shell/tests.rs::create_pull_request_creates_one`<br>`src/shell/tests.rs::the_menu_bar_lists_every_command_under_a_menu` | A row-by-row table of the 57 Electron shortcuts lands with #406. Destructive shortcuts ask first; "Create PR" creates one |
| 1.3.13 | Dialogs | WP-20 | pass | `src/screens/dialogs/tests.rs::enter_adds_the_folder_and_reads_the_inventory_again`<br>`src/screens/dialogs/tests.rs::a_refused_add_shows_inline_and_keeps_what_was_typed`<br>`src/screens/dialogs/tests.rs::escape_cancels_without_sending`<br>`src/screens/dialogs/tests.rs::a_picked_repository_is_cloned_into_the_chosen_folder`<br>`src/screens/dialogs/tests.rs::a_branch_workspace_sends_what_was_typed`<br>`src/screens/dialogs/tests.rs::an_issue_and_a_pull_request_each_send_their_own_request`<br>`src/screens/dialogs/tests.rs::the_branch_buttons_each_send_their_request_and_refresh`<br>`src/screens/dialogs/tests.rs::rename_sends_the_new_name_and_closes`<br>`src/screens/dialogs/tests.rs::duplicate_sends_the_copy_name`<br>`src/screens/dialogs/tests.rs::a_folder_is_linked_and_unlinked`<br>`src/screens/dialogs/tests.rs::archive_and_delete_ask_first`<br>`src/screens/dialogs/tests.rs::a_background_task_sends_the_task_and_the_choices`<br>`src/screens/dialogs/tests.rs::the_source_cards_are_a_radio_group`<br>`src/screens/dialogs/tests.rs::an_error_is_tied_to_its_field`<br>`src/screens/settings/machines/tests.rs::adding_a_machine_verifies_it_before_saving_then_switches_to_it` | Add repository, new workspace, workspace actions, background task and add machine. New Archductor and its targets are slice A; sync skills is slice D |
| 1.6.01 | Dashboard | WP-21 | pass | `src/screens/dashboard/tests.rs::the_board_puts_each_workspace_in_the_column_for_its_stage`<br>`src/screens/dashboard/tests.rs::badges_say_what_is_live_and_what_is_left`<br>`src/screens/dashboard/tests.rs::an_empty_daemon_offers_the_way_to_start`<br>`src/screens/dashboard/tests.rs::a_repository_tab_narrows_the_board_and_offers_a_new_workspace`<br>`src/screens/dashboard/tests.rs::a_card_opens_its_workspace_by_pointer_and_by_keyboard`<br>`src/screens/dashboard/tests.rs::workspace_actions_are_reachable_without_a_right_click`<br>`src/screens/dashboard/tests.rs::columns_are_named_regions_and_cards_are_single_buttons`<br>`src/screens/dashboard/tasks/tests.rs::the_strip_follows_announcements_and_rereads_while_a_task_is_under_way`<br>`src/screens/dashboard/tasks/tests.rs::cancelling_a_task_asks_first_and_keeps_it_when_told_to` | Cancelling a task asks first; row actions have a button as well as the right-click menu |
| 1.6.02 | History | WP-21 | pass | `src/screens/history/tests.rs::rows_run_from_most_urgent_to_archived_and_newest_first_within_a_stage`<br>`src/screens/history/tests.rs::the_filter_narrows_the_list`<br>`src/screens/history/tests.rs::restoring_is_one_press_and_the_row_leaves_the_archived_list`<br>`src/screens/history/tests.rs::a_refused_restore_says_why`<br>`src/screens/history/tests.rs::a_row_opens_its_workspace_by_pointer_and_by_keyboard`<br>`src/screens/history/tests.rs::deleting_from_the_row_menu_asks_first` | Restore is a button on the row, not only in the menu |
| 1.6.03 | Attention | WP-22 | pass | `src/screens/attention/tests.rs::tiers_are_headed_groups_named_in_words`<br>`src/screens/attention/tests.rs::a_row_opens_its_workspace_and_remembers_its_chat`<br>`src/screens/attention/tests.rs::a_row_with_nowhere_to_go_says_why_and_cannot_be_pressed`<br>`src/screens/attention/tests.rs::a_burst_of_events_costs_one_read_after_the_window`<br>`src/screens/attention/tests.rs::an_open_page_polls_and_a_closed_one_does_not`<br>`src/screens/attention/tests.rs::refresh_reads_now_and_answers_the_pending_window`<br>`src/screens/attention/tests.rs::a_failed_refresh_keeps_the_list_under_a_banner` |  |
| 1.6.04 | Achievements | WP-22 | pass | `src/screens/achievements/tests.rs::the_tree_has_a_heading_per_category_and_says_each_tier_in_words`<br>`src/screens/achievements/tests.rs::what_counts_opens_and_says_so`<br>`src/screens/achievements/tests.rs::hiding_locked_cards_keeps_the_earned_ones`<br>`src/screens/achievements/tests.rs::names_not_met_yet_are_never_spelled_out`<br>`src/screens/achievements/tests.rs::reopening_inside_a_minute_reads_nothing_and_rescan_always_reads`<br>`src/screens/achievements/tests.rs::a_failed_rescan_keeps_the_summary_under_a_banner` |  |

## Slice D: settings and hosts

Packages WP-24 to WP-27. 12 rows.

| ID | Part 1 row | Package | Result | Proof | Notes |
|---|---|---|---|---|---|
| 1.2.11 | Tailscale discovery | WP-26 | todo | | |
| 1.2.12 | Phone pairing QR | WP-27 | todo | | |
| 1.2.18 | macOS file access | WP-27 | todo | | |
| 1.3.14 | Setup gate | WP-27 | todo | | |
| 1.3.16 | Cross-daemon moves | WP-26 | todo | | |
| 1.7.01 | General | WP-24 | todo | | |
| 1.7.02 | Appearance | WP-25 | todo | | |
| 1.7.03 | Clients | WP-26 | todo | | |
| 1.7.04 | Agents | WP-27 | todo | | |
| 1.7.05 | Usage | WP-27 | todo | | |
| 1.7.06 | Repository behavior | WP-24 | todo | | |
| 1.7.07 | Advanced | WP-24 | todo | | |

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
| D | WP-24 to WP-27; A5 | todo | |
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
| CLI parity: settings and hosts (slice D) | todo | | |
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

## Open issues

Every `fail` row and every bug the sweep found that is not fixed yet.

| ID | Issue | Summary |
|---|---|---|
