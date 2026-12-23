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
| 1.3.06 | Workspace panes | WP-07 | pass | `src/screens/workspace/panes.rs::splitting_adds_a_pane_until_there_are_two`<br>`src/screens/workspace/tests/parity_panes.rs::a_third_workspace_opened_beside_takes_the_pane_without_focus`<br>`src/screens/workspace/panes.rs::splitting_with_the_workspace_on_show_only_sets_the_direction`<br>`src/settings/view/tests.rs::panes_hold_each_workspace_once_and_focus_stays_in_range`<br>`src/screens/workspace/tests.rs::leaving_the_workspace_page_keeps_the_panes`<br>`src/screens/workspace/panes.rs::opening_fills_the_focused_pane_or_focuses_the_one_that_has_it`<br>`src/screens/workspace/tests.rs::back_to_a_workspace_in_the_other_pane_focuses_that_pane`<br>`src/screens/workspace/tests.rs::back_and_forward_walk_the_workspaces_that_were_opened`<br>`src/screens/workspace/tests/parity_panes.rs::side_by_side_the_pane_with_focus_is_wider_and_stacked_panes_sit_one_above_the_other`<br>`src/screens/workspace/tests/drag.rs::dropping_on_an_edge_opens_the_workspace_beside` | 43 behaviours pass, 6 differ on purpose, 2 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1306-workspace-panes). Not done, owned elsewhere: Sidebar menu "Open in split right" / "Open in split down"; Sidebar menu "Close" for a workspace on screen in a pane. |
| 1.3.07 | Top bar | WP-07 | pass | `src/screens/workspace/tests.rs::one_pane_names_its_workspace_and_branch`<br>`src/screens/workspace/tests/parity_panes.rs::only_the_pane_with_focus_has_the_layout_controls`<br>`src/screens/workspace/workbench/tests.rs::a_workspace_opens_in_code_and_switches_preset_from_the_layout_menu`<br>`src/screens/workspace/tests/parity_panes.rs::the_open_menu_lists_the_file_manager_and_each_editor`<br>`src/screens/workspace/tests/parity_panes.rs::on_another_machine_the_open_menu_turns_off_what_needs_this_computer`<br>`src/os/tests.rs::local_actions_are_disabled_and_explained_on_a_remote_machine`<br>`src/screens/workspace/tests.rs::a_pull_request_can_be_opened_from_the_bar`<br>`src/screens/workspace/tests/parity_panes.rs::a_pull_request_still_opens_in_the_browser_on_another_machine`<br>`src/screens/workspace/workbench/tests.rs::collapsing_a_group_is_this_windows_business_and_is_not_saved`<br>`src/screens/workspace/tests/parity_panes.rs::the_right_panel_command_folds_and_unfolds_the_side_panel` | 13 behaviours pass, 1 differ on purpose, 1 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1307-top-bar). Not done, owned elsewhere: Open menu opens from its shortcut, in the focused pane; The workspace root is the target of the focus-workspace shortcut. |
| 1.3.08 | Workbench layout | WP-08 | pass | `src/screens/workspace/workbench/model/tests.rs::the_built_in_layouts_are_valid_and_stable`<br>`src/screens/workspace/workbench/tests/parity.rs::each_built_in_layout_has_the_shape_and_the_hidden_panels_electron_shipped`<br>`src/screens/workspace/workbench/tests/parity.rs::a_new_group_takes_the_lowest_free_id_and_a_tie_for_host_goes_to_the_later_group`<br>`src/screens/workspace/workbench/tests/parity.rs::the_twelve_panels_keep_their_ids_titles_icons_and_kinds`<br>`src/screens/workspace/workbench/model/tests.rs::hiding_a_panel_prunes_its_leaf_and_never_empties_the_tree`<br>`src/screens/workspace/workbench/model/tests.rs::hiding_the_only_open_leaf_opens_another`<br>`src/screens/workspace/workbench/model/tests.rs::showing_a_panel_joins_the_fullest_tab_group_and_leaves_its_tab_alone`<br>`src/screens/workspace/workbench/model/tests.rs::activating_selects_the_tab_shows_a_hidden_panel_and_opens_its_leaf`<br>`src/screens/workspace/workbench/model/tests.rs::the_last_open_leaf_cannot_be_collapsed`<br>`src/screens/workspace/workbench/model/tests.rs::ratios_are_clamped_and_rounded` | 62 behaviours pass, 9 differ on purpose, 1 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1308-workbench-layout). Not done, owned elsewhere: Holding Alt shows the shortcut on the Changes, Files, Checks, Summary and Terminal tabs. |
| 1.3.09 | Layout edit mode | WP-08 | pass | `src/screens/workspace/workbench/tests.rs::a_split_is_resized_with_the_keyboard_in_edit_mode_and_a_built_in_is_copied_first`<br>`src/screens/workspace/workbench/tests/parity.rs::edit_mode_starts_from_the_shortcut_and_ends_with_done`<br>`src/screens/workspace/workbench/tests/parity.rs::escape_leaves_edit_mode_wherever_the_keyboard_focus_is`<br>`src/screens/workspace/workbench/tests/parity.rs::escape_during_a_drag_cancels_the_drag_and_stays_in_edit_mode`<br>`src/screens/workspace/workbench/view/tests.rs::edit_mode_renders_with_handles_hide_buttons_and_the_edit_bar`<br>`src/screens/workspace/workbench/tests/parity.rs::the_edit_bar_adds_hidden_panels_without_showing_them_and_reverts_to_where_editing_began`<br>`src/screens/workspace/workbench/tests/parity.rs::choosing_another_preset_while_editing_moves_what_revert_goes_back_to`<br>`src/screens/workspace/workbench/tests.rs::a_panel_is_moved_by_keyboard_through_the_move_menu`<br>`src/screens/workspace/workbench/tests/parity.rs::a_group_of_two_always_has_tabs_and_the_last_panel_cannot_be_hidden`<br>`src/screens/workspace/workbench/tests/parity.rs::a_tab_drags_only_in_edit_mode_and_only_past_the_threshold` | 23 behaviours pass, 3 differ on purpose, 2 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1309-layout-edit-mode). |
| 1.4.02 | File tab | WP-16 | pass | `src/screens/workspace/file_tab/tests/parity.rs::opening_another_file_takes_the_first_ones_place`<br>`src/screens/workspace/chat_tabs/tests/parity.rs::the_file_tab_comes_before_every_chat_tab`<br>`src/screens/workspace/chat_tabs/tests/strip.rs::the_open_file_has_the_first_tab_and_close_closes_what_is_in_front`<br>`src/screens/workspace/chat_tabs/tests/parity.rs::the_file_tabs_own_button_closes_the_file_and_shows_the_chat_again`<br>`src/screens/workspace/chat_tabs/tests/parity.rs::opening_a_file_brings_the_file_tab_in_front_of_the_chat`<br>`src/screens/workspace/chat_tabs/tests/parity.rs::a_chat_behind_an_open_file_is_not_on_screen` | 7 behaviours pass, 2 differ on purpose, 0 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1402-file-tab). |
| 1.5.01 | Files | WP-16 | pass | `src/screens/workspace/file_host/tests.rs::file_activity_rereads_the_list_only_for_the_workspace_on_screen`<br>`src/screens/workspace/files/tests/parity.rs::folders_come_first_and_numbers_in_names_sort_by_value`<br>`src/screens/workspace/files/tests/parity.rs::pressing_an_open_folder_closes_it_again`<br>`src/screens/workspace/files/tests/parity.rs::a_list_longer_than_the_old_cap_is_shown_whole`<br>`src/screens/workspace/files/tests/parity.rs::choosing_a_file_asks_for_its_diff_against_every_change`<br>`src/screens/workspace/files/tests/parity.rs::choosing_a_file_brings_back_a_chat_panel_that_was_folded_away`<br>`src/ui/file_icons.rs::tests::a_whole_file_name_wins_over_its_extension`<br>`src/ui/file_icons.rs::the_longest_extension_with_a_rule_wins`<br>`src/ui/file_icons.rs::an_unknown_file_gets_the_plain_page`<br>`src/ui/file_icons.rs::tests::folders_have_a_closed_and_an_open_icon` | 22 behaviours pass, 9 differ on purpose, 0 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1501-files). |
| 1.5.02 | File viewer | WP-16 | pass | `src/screens/workspace/file_tab/tests/parity.rs::a_preview_link_to_a_file_opens_it_and_a_web_link_leaves_the_app`<br>`src/screens/workspace/chat/tests/cards.rs::a_file_name_in_a_message_is_a_link_that_opens_the_file`<br>`src/screens/workspace/changes/tests/parity.rs::a_row_opens_its_file_in_the_scope_the_list_is_on`<br>`src/screens/workspace/diff_viewer/tests.rs::opening_a_file_shows_its_diff_in_the_lists_scope`<br>`src/screens/workspace/file_tab/tests/parity.rs::opening_another_file_takes_the_first_ones_place`<br>`src/screens/workspace/diff_viewer/tests/parity.rs::a_file_diff_is_read_in_the_scope_it_was_opened_in_and_says_so`<br>`src/screens/workspace/diff_viewer/tests/parity.rs::the_same_file_in_another_scope_is_another_diff`<br>`src/screens/workspace/file_tab/state.rs::only_markdown_has_a_preview`<br>`src/domain/language.rs::tests::a_path_gives_its_grammar_name_and_preview`<br>`src/screens/workspace/file_tab/tests/parity.rs::every_file_opens_on_its_diff_whatever_view_the_last_one_was_in` | 40 behaviours pass, 9 differ on purpose, 3 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1502-file-viewer). |
| 1.5.03 | Review comments | WP-15 | pass | `src/domain/workspace_file.rs::tests::comments_are_filtered_to_the_file_and_ordered_by_line`<br>`src/screens/workspace/file_tab/tests/parity.rs::a_file_with_no_comments_says_so`<br>`src/screens/workspace/file_tab/tests/parity.rs::a_comment_with_no_line_is_about_the_whole_file`<br>`src/screens/workspace/file_tab/tests/parity.rs::enter_in_the_comment_box_adds_the_comment`<br>`src/screens/workspace/file_tab/tests/parity.rs::a_comment_with_no_words_is_not_sent`<br>`src/screens/workspace/file_tab/tests/parity.rs::a_comment_that_cannot_be_added_says_so_and_keeps_the_words`<br>`src/screens/workspace/file_tab/tests/parity.rs::comments_that_cannot_be_read_say_so` | 10 behaviours pass, 3 differ on purpose, 0 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1503-review-comments). |
| 1.5.04 | Diff | WP-15 | pass | `src/screens/workspace/diff_viewer/tests.rs::opening_a_file_shows_its_diff_in_the_lists_scope`<br>`src/domain/patch/tests.rs::a_small_diff_is_one_file_with_its_hunks_and_counts`<br>`src/domain/patch/tests/parity.rs::a_patch_with_no_git_header_is_still_one_file`<br>`src/domain/patch/tests/parity.rs::a_hunk_keeps_where_it_starts_and_the_words_after_its_range`<br>`src/domain/patch/tests.rs::added_deleted_binary_and_renamed_files_are_told_apart`<br>`src/screens/workspace/diff_viewer/tests.rs::binary_and_renamed_files_say_what_they_are`<br>`src/domain/patch/tests.rs::a_file_with_no_trailing_newline_marks_the_line_and_adds_no_row`<br>`src/domain/patch/tests.rs::a_commit_keeps_its_header_apart_from_the_files`<br>`src/domain/patch/tests.rs::empty_and_unknown_text_do_not_invent_files`<br>`src/screens/workspace/diff_viewer/tests.rs::a_truncated_diff_says_so_above_what_arrived` | 14 behaviours pass, 7 differ on purpose, 2 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1504-diff). |
| 1.5.05 | Changes | WP-15 | pass | `src/screens/workspace/diff_viewer/tests.rs::the_commit_view_shows_the_message_and_every_file`<br>`src/screens/workspace/diff_viewer/tests/parity.rs::a_commit_is_read_whole_and_never_read_again`<br>`src/screens/workspace/diff_viewer/tests/parity.rs::closing_a_commit_puts_it_away`<br>`src/domain/patch/tests.rs::a_commit_keeps_its_header_apart_from_the_files`<br>`src/screens/workspace/changes/tests.rs::the_scope_picker_lists_each_scope`<br>`src/screens/workspace/changes/model.rs::tests::lists_the_two_fixed_scopes_then_recent_commits`<br>`src/screens/workspace/changes/tests/parity.rs::the_panel_starts_on_all_changes_and_asks_for_fifteen_commits`<br>`src/screens/workspace/changes/tests/parity.rs::a_workspace_keeps_its_scope_while_another_is_on_screen`<br>`src/screens/workspace/changes/model.rs::tests::a_chosen_commit_that_left_the_recent_list_is_still_offered`<br>`src/domain/commits.rs::tests::reads_a_recorded_log` | 25 behaviours pass, 6 differ on purpose, 0 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1505-changes). |
| 1.5.06 | Checks | WP-17 | pass | `src/screens/workspace/pull_request/tests.rs::a_git_change_reads_the_summary_for_the_workspace_on_screen_only`<br>`src/domain/pull_request/tests.rs::the_readiness_report_is_read_into_typed_checks`<br>`src/domain/pull_request/tests.rs::a_report_without_checks_or_a_decision_reads_as_empty`<br>`src/domain/pull_request/tests.rs::workflow_runs_read_as_one_outcome_each` | 16 behaviours pass, 4 differ on purpose, 1 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1506-checks). |
| 1.5.07 | PR strip | WP-17 | pass | `src/screens/workspace/pull_request/tests.rs::every_state_draws_its_action_in_both_themes`<br>`src/screens/workspace/pull_request/tests/parity.rs::each_of_the_fourteen_branches_shows_its_title_and_asks_for_its_prompt`<br>`src/screens/workspace/pull_request/tests/parity.rs::the_tally_counts_what_ran_and_shows_only_for_a_standing_about_checks`<br>`src/strings/pull_request.rs::tests::titles_follow_the_sidebar_except_where_the_number_is_already_shown`<br>`src/screens/workspace/pull_request/tests/parity.rs::the_number_opens_the_pull_request_in_the_browser`<br>`src/screens/workspace/pull_request/tests/parity.rs::the_open_shortcut_opens_the_pull_request_in_the_browser`<br>`src/screens/workspace/pull_request/tests.rs::the_commands_open_the_pull_request_and_start_a_review`<br>`src/domain/pull_request/tests.rs::the_action_table`<br>`src/domain/pull_request/tests.rs::the_summary_wins_over_the_workspace_record`<br>`src/domain/pull_request/tests.rs::a_running_local_check_is_a_verdict_and_a_finished_one_is_not` | 26 behaviours pass, 7 differ on purpose, 1 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1507-pr-strip). Not done, owned elsewhere: Holding Alt shows the shortcut hints on the number and the action button. |
| 1.5.08 | Review button | WP-17 | pass | `src/screens/workspace/pull_request/tests.rs::asking_shows_in_the_button_until_the_request_lands`<br>`src/screens/workspace/pull_request/tests/parity.rs::the_review_shortcut_asks_for_the_pane_with_focus_only`<br>`src/screens/workspace/pull_request/tests.rs::the_commands_open_the_pull_request_and_start_a_review` | 3 behaviours pass, 4 differ on purpose, 0 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1508-review-button). |
| 1.5.09 | Summary | WP-19 | pass | `src/screens/workspace/panels/tests/parity.rs::the_workbench_draws_each_of_the_six_panels_and_not_a_stand_in`<br>`src/screens/workspace/panels/tests/parity.rs::the_summary_shown_is_the_workspaces_own_and_not_a_chats`<br>`src/domain/context.rs::a_summary_names_its_author`<br>`src/screens/workspace/panels/summary/tests.rs::shows_who_wrote_it_the_current_chat_and_the_open_work_in_order`<br>`src/screens/workspace/panels/summary/tests.rs::editing_and_saving_the_summary_marks_it_as_a_persons`<br>`src/screens/workspace/panels/summary/tests.rs::refresh_says_whether_anything_changed`<br>`src/screens/workspace/panels/tests/parity.rs::the_status_line_says_when_the_summary_was_written_as_people_read_it`<br>`src/screens/workspace/panels/tests/parity.rs::a_branch_with_no_summary_work_or_overlaps_says_so_and_leaves_overlaps_out`<br>`src/screens/workspace/panels/summary/tests.rs::cancel_drops_the_edit_and_an_empty_save_is_refused_here`<br>`src/screens/workspace/panels/tests/parity.rs::refresh_asks_for_the_workspace_summary_reads_it_again_and_shows_a_refusal` | 32 behaviours pass, 9 differ on purpose, 1 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1509-summary). |
| 1.5.10 | Context | WP-19 | pass | `src/screens/workspace/panels/tests/parity.rs::return_adds_an_unpinned_note_and_the_list_is_read_again`<br>`src/screens/workspace/panels/tests/parity.rs::every_kind_is_offered_and_sent_as_the_daemon_names_it`<br>`src/screens/workspace/panels/context/tests.rs::adds_a_note_pinned_or_not_as_the_chosen_kind`<br>`src/domain/context.rs::kinds_and_areas_from_a_newer_daemon_are_kept`<br>`src/screens/workspace/panels/tests/parity.rs::nothing_typed_adds_nothing_to_the_context`<br>`src/screens/workspace/panels/tests/parity.rs::a_refused_add_keeps_the_text_and_a_refused_remove_keeps_the_entry`<br>`src/screens/workspace/panels/context/tests.rs::lists_what_was_added_here_with_a_labelled_form`<br>`src/screens/workspace/panels/tests/parity.rs::backing_out_of_remove_keeps_the_entry_and_rows_say_what_they_are`<br>`src/screens/workspace/panels/context/tests.rs::remove_asks_first`<br>`src/screens/workspace/panels/tests/parity.rs::a_first_read_that_fails_says_why_and_can_be_tried_again` | 9 behaviours pass, 4 differ on purpose, 0 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1510-context). |
| 1.5.11 | Todos, Checkpoints, Processes, Timeline | WP-19 | pass | `src/screens/workspace/panels/todos/tests.rs::rows_say_what_they_are_without_ids_or_raw_statuses`<br>`src/screens/workspace/panels/tests/parity.rs::adding_a_todo_reads_the_list_again_and_rows_cannot_be_pressed`<br>`src/screens/workspace/panels/todos/tests.rs::adding_a_todo_sends_it_once_and_lists_it`<br>`src/screens/workspace/panels/todos/tests.rs::return_adds_too_and_a_blank_field_adds_nothing`<br>`src/screens/workspace/panels/todos/tests.rs::a_refused_add_keeps_what_was_typed_and_says_why`<br>`src/screens/workspace/panels/tests/parity.rs::a_first_read_that_fails_says_why_and_can_be_tried_again`<br>`src/screens/workspace/panels/tests/parity.rs::context_and_todos_are_read_when_shown_and_not_on_other_news`<br>`src/screens/workspace/panels/checkpoints/tests.rs::creating_a_checkpoint_lists_it_and_says_so`<br>`src/screens/workspace/panels/tests/parity.rs::the_create_button_creates_and_a_blank_message_creates_nothing`<br>`src/screens/workspace/panels/tests/parity.rs::a_refused_create_keeps_the_message_and_a_refused_restore_says_why` | 16 behaviours pass, 23 differ on purpose, 0 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1511-todos-checkpoints-processes-timeline). |
| 1.5.12 | Terminal dock | WP-18 | pass | `src/screens/workspace/tests/terminal_dock.rs::the_dock_is_a_tab_list_with_labelled_terminals`<br>`src/screens/workspace/terminal/state.rs::terminals_take_the_lowest_free_number_and_stay_in_order`<br>`src/screens/workspace/terminal/tests/parity.rs::a_new_dock_is_open_on_setup_and_a_folded_one_stays_folded_after_a_restart`<br>`src/settings/device.rs::tests::every_section_survives_being_written_and_read`<br>`src/screens/workspace/terminal/tests.rs::the_dock_collapses_to_its_bar_and_a_tab_opens_it_again`<br>`src/screens/workspace/terminal/tests/parity.rs::the_toggle_shortcut_folds_the_dock_and_opens_it_again`<br>`src/screens/workspace/workbench/tests/parity.rs::the_toggle_terminal_command_shows_the_terminal_and_folds_it_when_it_is_showing`<br>`src/screens/workspace/terminal/tests.rs::no_more_than_six_terminals_open`<br>`src/screens/workspace/terminal/state.rs::no_more_terminals_open_at_the_limit`<br>`src/screens/workspace/terminal/tests/parity.rs::each_console_is_headed_for_its_script_and_only_run_says_it_is_running` | 41 behaviours pass, 16 differ on purpose, 2 are manual checks; each with its test in [the detailed list](checklist/workspace-view.md#1512-terminal-dock). Not done, owned elsewhere: The chevron shows the toggle shortcut while Alt is held. |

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
| B | WP-07, WP-08, WP-15 to WP-19; A4 | pass | Each cleanup item that changed behaviour is a `changed` row in [workspace-view.md](checklist/workspace-view.md), with the test that covers it |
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
| 1.3.06 | See the detailed list | 6 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.3.07 | See the detailed list | 1 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.3.08 | See the detailed list | 9 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.3.09 | See the detailed list | 3 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.4.02 | See the detailed list | 2 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.5.01 | See the detailed list | 9 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.5.02 | See the detailed list | 9 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.5.03 | See the detailed list | 3 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.5.04 | See the detailed list | 7 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.5.05 | See the detailed list | 6 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.5.06 | See the detailed list | 4 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.5.07 | See the detailed list | 7 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.5.08 | See the detailed list | 4 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.5.09 | See the detailed list | 9 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.5.10 | See the detailed list | 4 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.5.11 | See the detailed list | 23 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.5.12 | See the detailed list | 16 differences, each with its test | Listed with the reason for each in [workspace-view.md](checklist/workspace-view.md#differences-from-electron-for-the-owner) | |
| 1.2.08 | The event stream reconnects every 500 ms, forever | Waits 500 ms, then doubles up to 15 s | A machine that is off is not asked twice a second for hours | |
| 1.2.17 | A link with an unknown scheme does nothing | It does nothing and a notice says the link was not opened | A click that does nothing reads as a bug | |
| 1.2.21 | `desktop.log`, growing without bound, one line per request, event and UI action | `logs/rune-desktop.log`, rotated at 1 MiB, 3 files kept; window, open and error entries | CLEANUP.md §1: unbounded file, free-text categories | |
| 1.8.01 | Theme and the rest of the look come from whichever daemon is connected | Always from this computer | PARITY.md 3.5: connecting to a server should not change how the app looks | |

## Open issues

Every `fail` row and every bug the sweep found that is not fixed yet.

| ID | Issue | Summary |
|---|---|---|
