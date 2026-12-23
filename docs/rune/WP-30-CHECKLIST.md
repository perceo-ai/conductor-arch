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
| 1.2.14 | OS notifications | WP-14 | changed | `src/domain/alerts.rs::the_notification_policy_table`<br>`src/screens/workspace/alerts/tests.rs::the_chat_on_screen_in_a_focused_window_does_not_notify`<br>`src/screens/workspace/alerts/tests.rs::away_from_the_window_every_one_of_the_four_events_notifies`<br>`src/screens/workspace/alerts/tests.rs::a_chat_in_another_workspace_notifies_even_with_the_window_focused`<br>`src/screens/workspace/alerts/tests.rs::a_chat_nothing_is_known_about_is_never_called_by_its_number`<br>`src/screens/workspace/alerts/tests.rs::an_archductor_chat_is_named_as_the_archductor` | Silent, carries an id so a repeat replaces the banner, never titled "Thread 42". A real banner on each system: [M-A1](#m-a1-a-real-notification-appears). |
| 1.2.15 | Do-not-disturb | WP-14 | changed | `src/domain/alerts.rs::the_sound_gate_table`<br>`src/domain/alerts.rs::do_not_disturb_is_read_from_what_the_system_allows`<br>`src/screens/workspace/alerts/tests.rs::do_not_disturb_holds_the_sound_but_not_the_mark`<br>`src/os/alerts.rs::scripted_do_not_disturb_is_what_the_test_says` | Read on Windows, Linux and (with Focus access) macOS; Electron read GNOME only. |
| 1.4.01 | Chat tabs | WP-12 | changed | `src/screens/workspace/chat_tabs/tests/strip.rs::one_chat_is_one_selected_tab_in_a_tab_list`<br>`src/screens/workspace/chat_tabs/tests/strip.rs::terminals_and_closed_chats_have_no_tab_and_an_unnamed_chat_has_one_name`<br>`src/screens/workspace/chat_tabs/tests/strip.rs::more_tabs_than_fit_scroll_and_keep_the_buttons_on_screen`<br>`src/screens/workspace/chat_tabs/tests/strip.rs::a_tabs_mark_and_queue_are_drawn_and_said`<br>`src/screens/workspace/chat_tabs/tests/strip.rs::the_new_chat_button_opens_a_chat_and_shows_it`<br>`src/screens/workspace/chat_tabs/tests/strip.rs::the_keyboard_moves_along_the_tabs_and_shows_each`<br>`src/screens/workspace/chat_tabs/tests/strip.rs::closing_the_chat_on_show_moves_to_its_neighbour`<br>`src/screens/workspace/chat_tabs/tests/strip.rs::closing_the_last_chat_opens_a_new_one`<br>`src/screens/workspace/chat_tabs/tests/strip.rs::a_workspace_with_no_chat_is_given_one`<br>`src/screens/workspace/chat_tabs/tests/strip.rs::a_closed_chat_comes_back_from_the_menu_and_is_shown`<br>`src/screens/workspace/chat_tabs/tests/strip.rs::the_closed_chats_menu_says_when_there_are_none`<br>`src/screens/workspace/chat_tabs/tests/strip.rs::closing_a_chat_whose_agent_is_working_asks_first`<br>`src/screens/workspace/chat_tabs/tests/parity.rs::a_chat_the_daemon_renames_is_renamed_on_its_tab`<br>`src/screens/workspace/chat_tabs/tests/parity.rs::an_ask_in_a_chat_behind_marks_its_tab_until_it_is_answered`<br>`src/screens/workspace/chat_tabs/tests/parity.rs::the_new_chat_command_opens_a_chat_in_the_pane_in_front` | Closing the chat on show moves to its neighbour; closing a working chat asks first; an unnamed chat is "New chat"; a refused close or create says why. |
| 1.4.03 | Timeline data | WP-09 | pass | `src/screens/workspace/chat/tests.rs::a_burst_of_fifty_updates_is_one_read_at_once_and_one_trailing`<br>`src/screens/workspace/chat/tests.rs::updates_closer_together_than_the_interval_wait_for_it`<br>`src/screens/workspace/chat/tests.rs::show_earlier_messages_keeps_the_row_being_read_in_place`<br>`src/screens/workspace/chat/tests.rs::coming_back_to_the_window_reads_again`<br>`src/screens/workspace/chat/tests.rs::a_sent_message_shows_at_once_and_is_replaced_by_the_daemons_copy`<br>`src/screens/workspace/chat/tests.rs::a_chat_that_cannot_be_read_says_so_and_can_be_retried`<br>`src/screens/workspace/chat/tests/parity.rs::one_read_of_a_chat_asks_the_four_things_it_draws`<br>`src/screens/workspace/chat/tests/parity.rs::a_dropped_event_stream_reads_the_chat_again` |  |
| 1.4.04 | Virtualization | WP-09 | pass | `src/screens/workspace/chat/tests/bench.rs::ten_thousand_rows_scroll_without_laying_out_the_rows_off_screen`<br>`src/screens/workspace/chat/estimate.rs::longer_messages_are_estimated_taller` | Real-window frame times: [M-A3](#m-a3-a-long-chat-scrolls-smoothly-in-the-real-window). |
| 1.4.05 | Follow bottom and anchoring | WP-09 | pass | `src/screens/workspace/chat/tests/scroll.rs::rule_1_a_chat_opens_at_the_end`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_1_a_chat_reopens_where_its_reader_was`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_1_a_row_that_is_gone_means_the_end`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_1_runs_once_per_showing`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_2_any_real_scroll_towards_the_start_stops_following`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_2_jitter_is_not_a_scroll`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_3_coming_near_the_end_follows_again_and_closes_the_gap`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_4_scrolling_towards_the_end_without_reaching_it_is_still_reading`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_5_layout_never_changes_what_the_reader_meant`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_6_new_rows_keep_a_follower_at_the_end_and_leave_a_reader_alone`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_7_older_rows_arrive_under_a_held_row`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_7_a_reader_who_scrolls_meanwhile_is_not_pulled_back`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_8_a_jump_reads_from_that_message`<br>`src/screens/workspace/chat/tests/scroll.rs::rule_9_only_a_reader_has_a_row_to_remember`<br>`src/screens/workspace/chat/tests.rs::new_rows_keep_a_reader_at_the_end_pinned_there`<br>`src/screens/workspace/chat/tests.rs::new_rows_leave_a_reader_who_scrolled_up_alone`<br>`src/screens/workspace/chat/tests.rs::scrolling_back_to_the_end_follows_again`<br>`src/screens/workspace/chat/tests.rs::each_chat_remembers_where_it_was_read` |  |
| 1.4.06 | Message rail | WP-09 | changed | `src/screens/workspace/chat/tests.rs::a_rail_tick_brings_its_message_to_the_top`<br>`src/screens/workspace/chat/tests.rs::a_short_chat_has_no_rail`<br>`src/screens/workspace/chat/tests/parity.rs::the_rail_is_walked_from_the_keyboard`<br>`src/domain/chat/rail.rs::marks_are_the_readers_messages_in_order`<br>`src/domain/chat/rail.rs::ticks_sit_at_a_fixed_pitch_centred_in_the_rail`<br>`src/domain/chat/rail.rs::a_crowded_rail_merges_neighbours_and_loses_no_message`<br>`src/domain/chat/rail.rs::nothing_to_draw_without_marks_or_room`<br>`src/domain/chat/rail.rs::the_active_mark_is_the_last_message_at_or_above_the_top_row`<br>`src/domain/chat/rail.rs::a_mark_maps_to_the_tick_that_holds_it` | A message's text is a tooltip, not a hover bubble. |
| 1.4.07 | Generation loader | WP-09 | pass | `src/screens/workspace/chat/tests.rs::the_loader_says_what_the_agent_is_doing`<br>`src/screens/workspace/chat/loader.rs::the_wave_never_wraps_into_phase_with_itself`<br>`src/domain/chat/generation.rs::no_session_is_idle_unless_one_is_launching`<br>`src/domain/chat/generation.rs::a_ready_session_is_idle_whatever_its_runtime_state`<br>`src/domain/chat/generation.rs::working_states_generate_and_parked_states_do_not`<br>`src/domain/chat/generation.rs::waiting_on_the_person_outranks_every_busy_signal` |  |
| 1.4.08 | Row types | WP-10 | changed | `src/screens/workspace/chat/tests/cards.rs::every_row_kind_and_state_renders_dark_and_light`<br>`src/screens/workspace/chat/tests.rs::the_list_is_a_labelled_log_and_rows_say_who_spoke`<br>`src/screens/workspace/chat/tests/parity.rs::rows_of_an_unknown_kind_and_answers_still_arriving_are_not_drawn`<br>`src/screens/workspace/chat/tests/parity.rs::instructions_hidden_in_a_message_are_not_shown` | A card stays open when it scrolls away and back; a to-do list has its own card; "Running" and "Failed" are words. |
| 1.4.09 | Card details | WP-10 | changed | `src/screens/workspace/chat/tests/cards.rs::a_card_names_its_expander_says_its_status_and_keeps_the_readers_choice`<br>`src/screens/workspace/chat/tests/cards.rs::a_to_do_card_reads_as_a_list_with_each_items_state`<br>`src/screens/workspace/chat/tests/cards.rs::a_subagents_rows_show_fifty_at_a_time`<br>`src/domain/chat/card/tests.rs::the_tool_supplies_the_verb_and_drops_out_of_the_target`<br>`src/domain/chat/card/tests.rs::a_command_that_only_reads_is_shown_as_a_read`<br>`src/domain/chat/card/tests.rs::a_command_that_may_write_is_never_shown_as_a_read`<br>`src/domain/chat/card/tests.rs::a_card_with_a_subagents_rows_under_it_is_a_delegation`<br>`src/domain/chat/card/tests.rs::a_report_keeps_what_only_looks_like_plumbing`<br>`src/domain/chat/card/tests.rs::the_body_is_chosen_by_what_the_card_is`<br>`src/domain/chat/card/tests.rs::a_todo_card_is_a_checklist_with_its_progress`<br>`src/domain/chat/card/tests.rs::watch_digests_are_read_into_their_four_shapes`<br>`src/domain/chat/card/tests.rs::file_markers_are_found_by_one_grammar` | An expander is named by its card and says whether it is open; command output is colored from the theme. The diff card is a fenced `diff` block with no folding: see [Open issues](#open-issues). |
| 1.4.10 | Images | WP-10 | changed | `src/screens/workspace/chat/tests/cards.rs::pictures_load_by_size_have_real_descriptions_and_enlarge` | A picture says which picture of which card it is. |
| 1.4.11 | Markdown | WP-09 | pass | `src/screens/workspace/chat/tests/cards.rs::the_markdown_fixture_draws_every_construct` |  |
| 1.4.12 | File chips | WP-10 | changed | `src/screens/workspace/chat/tests/cards.rs::a_file_name_in_a_message_is_a_link_that_opens_the_file`<br>`src/screens/workspace/chat/links.rs::a_file_name_opens_only_when_one_file_has_it`<br>`src/domain/chat/card/tests.rs::file_markers_are_found_by_one_grammar` | A `{file.ext}` marker inside code stays as typed. |
| 1.4.13 | Fork | WP-12 | pass | `src/screens/workspace/chat_tabs/tests/strip.rs::forking_from_a_message_lands_in_the_new_chat`<br>`src/screens/workspace/chat_tabs/tests/parity.rs::forking_into_a_workspace_goes_to_it_on_the_forked_chat`<br>`src/domain/chat/timeline_tests.rs::a_turn_ends_at_its_last_whole_answer` |  |
| 1.4.14 | Find in chat | WP-13 | changed | `src/screens/workspace/chat/find/tests.rs::the_command_opens_the_bar_with_the_caret_in_it`<br>`src/screens/workspace/chat/find/tests.rs::matches_are_counted_stepped_and_announced`<br>`src/screens/workspace/chat/find/tests.rs::a_query_with_no_match_says_so`<br>`src/screens/workspace/chat/find/tests.rs::a_term_five_thousand_rows_back_is_found_and_jumped_to`<br>`src/screens/workspace/chat/find/tests.rs::closing_hands_the_keyboard_to_the_match`<br>`src/screens/workspace/chat/find/tests.rs::clearing_the_query_clears_the_matches`<br>`src/screens/workspace/chat/find/tests.rs::a_chat_that_changes_is_searched_again`<br>`src/domain/chat/search_tests.rs::one_match_per_row_whatever_the_case_and_however_often`<br>`src/domain/chat/search_tests.rs::rows_the_timeline_does_not_show_are_not_searched`<br>`src/domain/chat/search_tests.rs::a_nested_match_scrolls_to_the_row_that_holds_it`<br>`src/domain/chat/search_tests.rs::a_match_knows_how_many_rows_must_be_held_to_reach_it`<br>`src/domain/chat/search_tests.rs::the_answer_a_pending_plan_was_lifted_from_is_not_searched`<br>`src/domain/chat/search_tests.rs::a_snippet_is_centred_on_the_hit_and_cut_on_characters`<br>`src/domain/chat/search_tests.rs::a_search_starts_from_where_the_reader_is`<br>`src/domain/chat/search_tests.rs::a_held_match_is_found_again_by_its_row`<br>`src/domain/chat/search_tests.rs::stepping_wraps_at_both_ends`<br>`src/domain/chat/search_tests.rs::a_hundred_thousand_rows_are_indexed_and_searched` | Find belongs to one chat, searches the whole stored history off the UI thread, and shows the text around a match. A match in a closed card is not opened: see [Open issues](#open-issues). |
| 1.4.15 | Composer input | WP-11 | pass | `src/screens/workspace/composer/tests.rs::an_empty_composer_names_its_parts`<br>`src/screens/workspace/composer/tests.rs::toggles_ask_the_daemon_and_show_what_it_says`<br>`src/screens/workspace/composer/tests.rs::with_a_plan_waiting_the_message_is_what_to_change`<br>`src/screens/workspace/composer/tests/parity.rs::shift_return_starts_a_new_line_and_does_not_send`<br>`src/screens/workspace/composer/tests/parity.rs::plan_mode_changed_elsewhere_shows_without_asking` |  |
| 1.4.16 | Mentions | WP-11 | pass | `src/screens/workspace/composer/tests.rs::a_file_mention_filters_as_it_is_typed_and_enter_inserts_it`<br>`src/screens/workspace/composer/tests.rs::the_menu_moves_with_the_arrows_and_closes_on_escape`<br>`src/screens/workspace/composer/tests/parity.rs::the_command_menu_offers_only_the_chats_agents_own_commands`<br>`src/screens/workspace/composer/mention.rs::a_mention_starts_the_text_or_follows_white_space`<br>`src/screens/workspace/composer/mention.rs::the_caret_decides_how_much_of_the_word_is_the_query`<br>`src/screens/workspace/composer/mention.rs::files_rank_by_match_then_by_length_and_stop_at_eight`<br>`src/screens/workspace/composer/mention.rs::commands_are_the_agents_own_and_names_outrank_descriptions`<br>`src/screens/workspace/composer/mention.rs::the_cursor_wraps` |  |
| 1.4.17 | Paste attachments | WP-11 | pass | `src/screens/workspace/composer/tests.rs::a_long_paste_becomes_a_file_chip`<br>`src/screens/workspace/composer/tests.rs::pasted_files_are_attached_and_big_ones_are_named` |  |
| 1.4.18 | Controls | WP-11 | changed | `src/screens/workspace/composer/tests.rs::choices_made_before_the_agent_starts_are_sent_when_it_does`<br>`src/screens/workspace/composer/tests.rs::toggles_ask_the_daemon_and_show_what_it_says`<br>`src/screens/workspace/composer/tests/parity.rs::a_model_of_the_chats_own_agent_is_told_to_the_session`<br>`src/screens/workspace/composer/tests/parity.rs::a_model_of_another_agent_opens_a_chat_of_its_own`<br>`src/screens/workspace/composer/tests/parity.rs::effort_is_told_to_the_session`<br>`src/screens/workspace/composer/tests/parity.rs::ask_first_is_offered_only_to_an_agent_that_can_ask`<br>`src/screens/workspace/composer/tests/parity.rs::the_plan_and_focus_commands_act_on_the_chat_in_front` | A model, effort or fast-mode choice made before the agent starts is kept and sent when it does; Electron dropped it. |
| 1.4.19 | Sending | WP-11 | changed | `src/screens/workspace/composer/tests.rs::enter_queues_the_message_and_empties_the_input`<br>`src/screens/workspace/composer/tests.rs::a_blank_message_is_not_sent`<br>`src/screens/workspace/composer/tests.rs::the_send_now_shortcut_goes_into_the_running_turn`<br>`src/screens/workspace/composer/tests.rs::send_now_with_no_agent_running_queues`<br>`src/screens/workspace/composer/tests.rs::a_refused_message_comes_back_with_the_reason`<br>`src/screens/workspace/composer/tests.rs::stop_interrupts_the_turn_and_leaves_the_session`<br>`src/screens/workspace/composer/tests.rs::the_queue_reorders_from_the_keyboard`<br>`src/screens/workspace/composer/tests/parity.rs::send_now_puts_a_queued_message_into_the_running_turn`<br>`src/screens/workspace/composer/tests/parity.rs::a_failed_agent_session_is_said_in_the_banner_and_can_be_dismissed` | Stop sits beside Send while a turn runs; with a plan waiting the Send button sends the revision; queue buttons are always on show. |
| 1.4.20 | Drafts | WP-11 | pass | `src/screens/workspace/composer/tests.rs::a_draft_stays_with_its_chat_and_its_machine`<br>`src/screens/workspace/composer/draft.rs::an_unsent_message_comes_back_ahead_of_newer_text` |  |
| 1.4.21 | New-chat intro | WP-12 | pass | `src/screens/workspace/chat_tabs/tests/intro.rs::a_new_chat_opens_on_its_branch_and_what_it_can_start_with`<br>`src/screens/workspace/chat_tabs/tests/intro.rs::picks_ride_on_the_next_message_and_come_back_if_it_fails`<br>`src/screens/workspace/chat_tabs/tests/intro.rs::pressing_a_picked_chip_takes_it_off`<br>`src/screens/workspace/chat_tabs/tests/intro.rs::a_source_that_cannot_be_read_is_not_attached_and_says_so`<br>`src/screens/workspace/chat_tabs/tests/intro.rs::the_sources_are_read_when_a_new_chat_comes_on_screen_and_not_before`<br>`src/domain/chat/context.rs::a_transcript_names_who_spoke_and_skips_empty_lines`<br>`src/domain/chat/context.rs::nothing_attached_sends_the_message_untouched`<br>`src/domain/chat/context.rs::picks_are_joined_under_one_heading_in_the_order_picked`<br>`src/domain/chat/context.rs::a_summary_is_called_by_its_first_line` |  |
| 1.4.22 | Interactions | WP-13 | changed | `src/screens/workspace/chat/prompts/tests.rs::renders_each_prompt_kind_dark_and_light`<br>`src/screens/workspace/chat/prompts/tests.rs::a_prompt_takes_focus_and_is_announced_when_it_appears`<br>`src/screens/workspace/chat/prompts/tests.rs::a_permission_is_answered_by_keyboard`<br>`src/screens/workspace/chat/prompts/tests.rs::a_key_already_on_its_way_does_not_answer_a_prompt_nobody_has_read`<br>`src/screens/workspace/chat/prompts/tests.rs::the_grace_ends_by_itself`<br>`src/screens/workspace/chat/prompts/tests.rs::permission_buttons_answer_too`<br>`src/screens/workspace/chat/prompts/tests.rs::the_wizard_is_walked_by_keyboard_and_sends_one_answer`<br>`src/screens/workspace/chat/prompts/tests.rs::submitting_with_a_gap_goes_to_the_gap`<br>`src/screens/workspace/chat/prompts/tests.rs::one_answer_swaps_and_several_add`<br>`src/screens/workspace/chat/prompts/tests.rs::a_plan_is_approved_from_its_card_and_from_the_keyboard`<br>`src/screens/workspace/chat/prompts/tests.rs::approve_plan_has_nothing_to_do_without_a_plan`<br>`src/screens/workspace/chat/prompts/tests.rs::open_plan_opens_the_plan_file`<br>`src/screens/workspace/chat/prompts/tests.rs::an_answer_the_daemon_refuses_says_so_and_can_be_sent_again`<br>`src/screens/workspace/chat/prompts/tests.rs::asks_queue_behind_the_one_on_show`<br>`src/screens/workspace/chat/prompts/tests/parity.rs::a_question_with_no_choices_is_allowed_or_denied`<br>`src/screens/workspace/chat/prompts/tests/parity.rs::allowing_for_the_session_says_so_to_the_daemon`<br>`src/screens/workspace/chat/prompts/tests/parity.rs::a_chat_waiting_for_an_answer_is_not_generating` | A prompt takes focus, is announced, has keys for permissions, ignores keys for 0.4 s after it appears, and says when an answer did not go through. |
| 1.4.23 | Busy state and chime | WP-14 | pass | `src/domain/chat/busy.rs::each_reading_maps_to_one_state`<br>`src/domain/chat/busy.rs::each_sequence_has_exactly_the_finished_edges_it_should`<br>`src/screens/workspace/alerts/tests.rs::a_finished_turn_chimes_once`<br>`src/screens/workspace/alerts/tests.rs::opening_the_app_on_an_idle_chat_is_silent`<br>`src/screens/workspace/alerts/tests.rs::a_turn_too_short_to_be_read_busy_still_chimes`<br>`src/screens/workspace/alerts/tests.rs::the_sound_can_be_turned_off_and_kept_quiet_for_the_chat_on_screen`<br>`src/screens/workspace/alerts/tests.rs::a_finished_chat_is_marked_until_it_is_seen`<br>`src/screens/workspace/alerts/tests/parity.rs::a_chat_whose_subagent_still_works_has_not_finished` | Hearing the chime: [M-A2](#m-a2-the-chime-is-heard-once). |
| 1.4.24 | Watch digest card | WP-10 | pass | `src/domain/archductor_watch.rs::an_ordinary_message_is_not_a_watch_update`<br>`src/domain/archductor_watch.rs::changes_name_each_chat_and_what_happened`<br>`src/domain/archductor_watch.rs::a_new_watch_list_is_listed_as_the_daemon_named_it`<br>`src/domain/archductor_watch.rs::an_unknown_shape_is_shown_as_its_text`<br>`src/domain/chat/card/tests.rs::watch_digests_are_read_into_their_four_shapes`<br>`src/screens/archductor/tests.rs::watch_updates_are_cards_in_its_chat` |  |
| 1.6.05 | Archductor | WP-23 | changed | `src/screens/archductor/tests.rs::shows_who_it_is_and_what_it_watches`<br>`src/screens/archductor/tests.rs::renders_light`<br>`src/screens/archductor/tests.rs::a_paused_archductor_watching_nothing_says_both`<br>`src/screens/archductor/tests.rs::a_chat_it_watches_is_named_with_its_workspace`<br>`src/screens/archductor/tests.rs::pauses_and_resumes_watching`<br>`src/screens/archductor/tests.rs::deleting_asks_first`<br>`src/screens/archductor/tests.rs::renames_from_the_page`<br>`src/screens/archductor/tests.rs::the_workspace_composer_writes_to_its_chat`<br>`src/screens/archductor/tests.rs::the_composer_shortcuts_work_on_the_page`<br>`src/screens/archductor/tests.rs::another_agents_model_does_not_open_a_second_chat`<br>`src/screens/archductor/tests.rs::its_chat_keeps_the_model_it_was_told_to_use`<br>`src/screens/archductor/tests.rs::watch_updates_are_cards_in_its_chat`<br>`src/screens/archductor/tests.rs::an_archductor_that_was_deleted_elsewhere_leaves_the_page`<br>`src/screens/archductor/tests/dialogs.rs::creates_one_watching_a_workspace_and_a_chat`<br>`src/screens/archductor/tests/dialogs.rs::going_back_from_the_picker_keeps_what_was_picked_before`<br>`src/screens/archductor/tests/dialogs.rs::a_new_archductor_needs_a_name`<br>`src/screens/archductor/tests/dialogs.rs::a_refused_create_keeps_the_form_and_says_why`<br>`src/screens/archductor/tests/dialogs.rs::the_picker_is_checkboxes_grouped_by_repository`<br>`src/screens/archductor/tests/dialogs.rs::a_covered_chat_ignores_a_press`<br>`src/screens/archductor/tests/dialogs.rs::changes_what_it_watches`<br>`src/screens/archductor/tests/dialogs.rs::watching_nothing_can_be_saved`<br>`src/screens/archductor/tests/dialogs.rs::the_filter_keeps_a_matching_chat_and_its_workspace`<br>`src/screens/archductor/tests/dialogs.rs::the_sidebar_menu_opens_the_same_dialog`<br>`src/screens/archductor/selection.rs::a_watched_workspace_absorbs_its_chats`<br>`src/screens/archductor/selection.rs::picking_a_workspace_drops_its_single_chats_for_good`<br>`src/screens/archductor/selection.rs::a_covered_chat_cannot_be_toggled`<br>`src/screens/archductor/selection.rs::the_wire_form_lists_workspaces_then_chats` | A watched chat's state uses the workspace stages' words with a dot beside the word; the create dialog offers the agent only. |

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
| 1.7.01 | General | WP-24 | changed | `src/screens/settings/tests.rs::choosing_an_agent_sets_its_default_model`<br>`src/screens/settings/tests.rs::a_shortcut_is_rebound_refused_when_taken_and_reset`<br>`src/screens/settings/tests/hosts.rs::what_general_sets_is_kept_on_this_device_across_a_restart`<br>`src/screens/settings/tests/general.rs::agents_that_cannot_be_read_say_so_and_reading_again_offers_them`<br>`src/screens/settings/tests/general.rs::a_machine_with_no_agent_to_launch_says_so_and_offers_no_choice`<br>`src/screens/settings/tests/general.rs::choosing_a_model_keeps_the_agent_and_changes_only_the_model` | Agent then model; shortcuts are recorded by pressing keys, and a taken one is refused instead of stolen |
| 1.7.02 | Appearance | WP-25 | changed | `src/screens/settings/tests/appearance.rs::picking_an_accent_changes_the_app_at_once_and_save_keeps_it`<br>`src/screens/settings/tests/appearance.rs::a_color_is_set_previewed_saved_and_reset`<br>`src/screens/settings/tests/appearance.rs::an_invalid_color_is_refused_with_a_message`<br>`src/screens/settings/tests/appearance.rs::a_file_from_the_previous_app_loads_and_what_is_saved_reads_back`<br>`src/screens/settings/tests/appearance.rs::discarding_or_leaving_puts_the_saved_look_back` | Previews while Settings is open; bad values are refused on the row; inline color tables can be edited; the look is always this computer's |
| 1.7.03 | Clients | WP-26 | changed | `src/screens/settings/machines/tests.rs::switching_selects_the_machine_and_forgetting_it_comes_back_here`<br>`src/screens/settings/tests/hosts.rs::the_cards_act_from_settings_and_destructive_ones_ask_first`<br>`src/screens/host_setup/service/tests.rs::installing_sends_the_typed_address_and_shows_the_running_service`<br>`src/screens/host_setup/pairing/tests.rs::replacing_the_token_asks_first`<br>`src/screens/host_setup/mcp/tests.rs::registering_one_agent_asks_the_daemon_for_that_agent_only` | Called Machines. One add dialog; the token is never drawn as text; destructive actions ask first; tools for agents sit under Agents; the machine's update card stays under Advanced, as in Electron |
| 1.7.04 | Agents | WP-27 | changed | `src/screens/settings/tests/hosts.rs::every_host_card_is_in_its_settings_section_dark_and_light`<br>`src/screens/host_setup/readiness/tests.rs::install_links_open_in_the_browser`<br>`src/screens/host_setup/skills/tests.rs::changing_the_selection_replans_and_apply_sends_exactly_that_selection`<br>`src/screens/settings/tests.rs::the_recovery_check_reports_what_it_did` | The recovery check moved to Advanced |
| 1.7.05 | Usage | WP-27 | pass | `src/screens/settings/tests/hosts.rs::a_section_reads_its_cards_when_it_opens_and_not_before`<br>`src/screens/host_setup/usage/tests.rs::refresh_asks_the_machine_to_look_again_and_keeps_the_old_answer_on_failure`<br>`src/screens/host_setup/usage/tests.rs::meters_say_their_value_in_words` |  |
| 1.7.06 | Repository behavior | WP-24 | changed | `src/screens/settings/tests/repository.rs::a_repository_setting_is_saved_and_its_source_label_follows`<br>`src/screens/settings/tests/repository.rs::leaving_unsaved_changes_asks_first`<br>`src/screens/settings/tests/repository.rs::a_prompt_pack_switches_at_once`<br>`src/screens/settings/repository/table.rs::every_value_a_row_writes_is_one_the_cli_and_the_daemon_read`<br>`src/screens/settings/tests/repository_rows.rs::a_switch_and_a_choice_write_values_the_daemon_reads`<br>`src/screens/settings/tests/repository_rows.rs::the_layer_kept_on_this_computer_is_saved_apart_from_the_repositorys_file`<br>`src/screens/settings/tests/repository_rows.rs::discarding_puts_every_row_back_and_there_is_nothing_left_to_save` | Leaving with unsaved edits asks first; a failed load cannot be saved over; "First tab shown" offers only the tabs the daemon accepts |
| 1.7.07 | Advanced | WP-24 | changed | `src/screens/settings/tests/hosts.rs::the_update_check_says_up_to_date_behind_or_why_it_could_not_tell`<br>`src/screens/host_setup/daemon_update/tests.rs::updating_while_agents_work_warns_and_update_anyway_asks_first`<br>`src/screens/host_setup/daemon_update/tests.rs::an_update_is_done_when_the_machine_comes_back_on_the_new_version`<br>`src/screens/settings/tests/hosts.rs::the_machines_update_card_is_under_advanced_and_works_from_there` | The app only checks for its own update; installing it is 1.2.20 (WP-29). The machine's update card is here, as in Electron |

## Slice E: foundation, window and switch-over

Packages WP-01 to WP-03, WP-05, WP-28, WP-29. 24 rows.

| ID | Part 1 row | Package | Result | Proof | Notes |
|---|---|---|---|---|---|
| 1.2.01 | Main window | WP-28 | changed | `src/os/window_tests.rs::the_window_opens_at_the_size_the_old_app_did_and_holds_together_at_its_smallest`<br>`src/os/tests.rs::caption_buttons_act_on_the_window`<br>`src/os/tests.rs::the_maximize_button_says_restore_once_maximized`<br>`src/os/tests.rs::macos_keeps_its_own_window_buttons` | On Windows and Linux the drawn window buttons sit at the end of the toolbar, not at the top left. The system holding the window to its smallest size, and showing it only when ready, are in the manual smoke matrix |
| 1.2.02 | Drag regions | WP-28 | changed | `src/os/window_tests.rs::the_toolbar_drags_the_window_and_its_buttons_do_not` | One 38 pt toolbar across the window is the handle, in place of the 52 px sidebar band and the 46 px top bar. Settings has no header band of its own |
| 1.2.03 | Keeps running hidden | WP-28 | pass | `src/os/window_tests.rs::a_window_that_is_not_in_front_keeps_up_with_the_daemon` | A window that is minimized or fully hidden, where a system may slow timers, is in the manual smoke matrix |
| 1.2.04 | Lifecycle | WP-28 | pass | `src/os/window_tests.rs::quitting_saves_what_this_device_remembers_and_asks_nothing_of_the_daemon` | macOS staying alive with no window and the others quitting with the last one are Rune's defaults; in the manual smoke matrix |
| 1.2.05 | Focus signal | WP-28 | pass | `src/os/tests.rs::coming_back_to_the_window_re_reads_the_inventory`<br>`src/screens/workspace/tests.rs::coming_back_to_the_window_reads_everything_again` | Archductors come with the inventory read. Git revisions on focus have no test of their own yet |
| 1.2.06 | Daemon sidecar | WP-01 | changed | `src/daemon/sidecar.rs::the_login_path_is_searched_in_order`<br>`src/daemon/sidecar.rs::only_a_leading_serve_flag_asks_for_the_daemon`<br>`src/daemon/error.rs::a_dead_local_endpoint_depends_on_who_owns_it`<br>`../core/src/service.rs::only_an_installed_launchd_or_systemd_unit_owns_the_default_endpoint`<br>`../core/src/service.rs::a_client_under_the_same_inherited_state_home_waits_for_the_service`<br>`../core/src/service.rs::the_service_path_finds_tools_a_bare_launchd_path_would_miss`<br>`../core/src/service.rs::an_explicit_missing_archcar_path_is_rejected` | Core's client finds, starts and waits for the daemon, as it does for the CLI; the app answers core's serve flag by becoming `archcar` instead of spawning it detached. A start with no daemon running, in the packaged app, is in the manual smoke matrix |
| 1.2.07 | Transports | WP-01 | pass | `src/daemon/live/tests.rs::a_request_gets_its_reply_at_the_endpoint_core_names`<br>`src/daemon/live/machines_tests.rs::a_machine_is_saved_only_once_it_answers_and_where_the_cli_reads_it`<br>`src/daemon/error.rs::ssh_failures_are_told_apart_by_what_ssh_printed` | Unix socket and token TCP are round trips. Windows loopback TCP and the SSH proxy are core's code, tested in `crates/core`; SSH end to end is in the manual smoke matrix. The token test was flaky on Linux until #393 |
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
| 1.3.15 | Toasts | WP-02 | pass | `src/ui/overlay/tests.rs::an_error_toast_is_an_alert_and_goes_away_on_its_own`<br>`src/ui/overlay/tests.rs::an_info_toast_waits_its_turn_and_leaves_before_an_error_does`<br>`src/ui/overlay/tests.rs::a_sticky_toast_stays_until_it_is_closed`<br>`src/ui/overlay/tests.rs::a_toast_waits_while_the_pointer_is_on_it_and_its_button_closes_it` | Rune adds success and warning levels |
| 1.8.01 | Themes | WP-05 | changed | `src/settings/appearance/live_tests.rs::system_mode_follows_the_computer_while_the_app_runs`<br>`src/settings/appearance/live_tests.rs::a_change_saved_in_the_daemon_is_drawn_on_the_next_frame`<br>`src/settings/appearance/live_tests.rs::the_first_frame_uses_the_look_this_device_remembers`<br>`src/daemon/inventory/tests.rs::another_machine_does_not_bring_its_own_look` | The look always comes from this computer, never from the machine connected to (PARITY.md 3.5) |
| 1.8.02 | Accents | WP-05 | pass | `src/settings/appearance/tests.rs::a_preset_accent_adapts_to_the_mode`<br>`src/screens/settings/tests/appearance.rs::picking_an_accent_changes_the_app_at_once_and_save_keeps_it`<br>`src/theme/tests.rs::the_default_is_dark_champagne_compact` |  |
| 1.8.03 | Density | WP-05 | pass | `src/screens/settings/tests/appearance.rs::discarding_or_leaving_puts_the_saved_look_back`<br>`src/settings/appearance/live_tests.rs::a_change_saved_in_the_daemon_is_drawn_on_the_next_frame`<br>`src/theme/sheet/tests.rs::every_density_has_a_sheet` |  |
| 1.8.04 | Color tokens | WP-05 | pass | `src/theme/overrides.rs::every_key_changes_the_token_it_names_and_nothing_is_set_by_default`<br>`src/screens/settings/tests/appearance.rs::a_color_is_set_previewed_saved_and_reset`<br>`src/screens/settings/tests/appearance.rs::an_invalid_color_is_refused_with_a_message` |  |
| 1.8.05 | Fonts | WP-05 | changed | `src/settings/appearance/live_tests.rs::chosen_fonts_and_sizes_reach_the_text_the_app_draws`<br>`src/settings/appearance/live_tests.rs::the_terminal_has_its_own_font_and_size`<br>`src/theme/typography.rs::sizes_outside_the_accepted_range_are_clamped`<br>`src/theme/typography.rs::every_style_follows_its_own_size_setting_and_no_other` | The app ships Mona Sans and Commit Mono and starts in them; Electron shipped no font. Owner decision 9 in PARITY.md 3.5 is still open |
| 1.8.06 | Motion | WP-05 | pass | `src/theme/motion.rs::reduced_motion_has_no_duration_and_no_loops`<br>`src/settings/appearance/tests.rs::reduced_motion_comes_from_the_system_not_from_settings`<br>`src/settings/appearance/live_tests.rs::the_app_does_not_overrule_a_computer_set_to_reduce_motion` | Durations, loops and easings are theme tokens. Electron's ten CSS keyframes have no list here: each component animates with the tokens |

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
| Performance: a long chat, in the real binary | todo | `src/screens/workspace/chat/tests/bench.rs::ten_thousand_rows_scroll_without_laying_out_the_rows_off_screen` | Headless: the list is virtual and 10,000 rows cost no more per frame than 1,000. The real-window measurement waits for the dev build |
| Performance: a large inventory, in the real binary | fail | `src/shell/inventory_bench_tests.rs::a_scroll_step_grows_no_faster_than_the_inventory`<br>[Large inventory](#large-inventory) | The sidebar, Dashboard and History draw every workspace; cost grows in step with the inventory. Needs an issue and a real-window measurement |
| Manual smoke: macOS | todo | | |
| Manual smoke: Windows | todo | | |
| Manual smoke: Linux X11 | todo | | |
| Manual smoke: Linux Wayland | todo | | |
| CLI parity: every user-visible flow with a CLI equivalent, outside settings and hosts | todo | [CLI parity findings](#cli-parity-findings) | Read through and three copies fixed; the open rows there need issues and an owner decision before this is done |
| CLI parity: settings and hosts (slice D) | pass | `src/daemon/machines/tests.rs::the_cli_and_the_app_agree_on_the_selection_after_the_app_switches`<br>`src/screens/settings/repository/table.rs::every_value_a_row_writes_is_one_the_cli_and_the_daemon_read` | Flow by flow in the [slice notes](parity-checklist/settings-hosts.md) |
| Docs: `docs/manual-testing-checklist.md`, `progress.md` and `CLAUDE.md` describe the Rune app | todo | | |
| Old names gone: `lc-` prefixes, "GTK parity" comments, `CommandCenter`, `WorkspaceTabs` | todo | | |
| Side-by-side dev build: "Archductor Rune Dev" with its own bundle id and app-data folder, the same daemon, and no auto-update to or from the production channel; a CI workflow or script produces a signed macOS build | todo | | Starts only when every row above is done and every lane is green |
| Owner dogfooding: the coordinator installs the dev build next to the Electron app; every gap the owner reports is fixed or has an issue | todo | | |
| Switch-over: `desktop/` moved to `archive/desktop/`, out of active CI and release jobs; v1.0.0 release changes | todo | | A draft pull request only, until the owner gives an explicit go-ahead |

## CLI parity findings

From reading the CLI (`crates/cli`) beside the Rune app for every flow both
have, outside settings and hosts. "Shared" means both get the words or the
rule from `crates/core` or from the daemon's answer.

| Flow | Finding | State |
|---|---|---|
| Check tally on a workspace row | The sidebar kept a hand copy of core's `PullRequestCheckCounts::label` | Fixed: it calls core. `src/strings/sidebar.rs::check_states_carry_their_counts` |
| Task statuses, context kinds | Copied from core's `TASK_STATUSES` and `CONTEXT_KINDS` with nothing comparing them | Fixed: `src/domain/work_items.rs::the_statuses_offered_are_the_ones_core_and_the_cli_accept`, `src/domain/context.rs::the_kinds_offered_are_the_ones_core_and_the_cli_accept` |
| Repository list, attention ranking, achievements, change scopes, workflow run outcomes, background task statuses | Shared | Nothing to do |
| Stage words (Needs you, Running, Review, Ready, Archived) | Only the app derives them (`domain/stage.rs`); the CLI prints `active` or `archived` and the agent's raw state | Open: move the rule to core and have the CLI use it. Needs an issue |
| Git and pull request state words on a row | Only the app derives them (`domain/git_state.rs`); `pr view` prints the raw state | Open, same as above |
| Attention tiers | Ranking is shared; the three tiers and their cut points are the app's | Open: tiers belong in core |
| Workspace list filter | `workspace list --active` keeps `status == "active"`; the app also shows statuses it does not know | Open: one rule in core |
| Archive | The app archives through the daemon, which stops the workspace's agent sessions first; `archductor workspace archive` calls the store and does not | Open: a CLI bug, not the app's. Needs an issue |
| "History" | The app's History lists workspaces; `archductor history` lists local chat sessions | Open: same word, two things. Owner to pick a name |
| Diff default scope | The app opens on All changes; `archcar workspace-changes` defaults to Uncommitted; `archductor diff` shows unstaged only | Open: pick one default |
| Built-in layout presets | The app draws its own Code, Wide, Review and Watch; `archductor layout show` prints core's, which differ | Open: slice B, row 1.3.08 |
| Creating a workspace from the Dashboard | The buttons still point people at the CLI | Open: slice C, rows 1.6.01 and 1.3.13 |
| Raw words in CLI output (`[in_progress]`, `updates=paused`, `opening_pr`, `awaiting_input` and `awaiting-input`) | The app says these in sentence case from its strings; the CLI prints the daemon's words | Open: a CLI follow-up, no change to the app |

Only in the CLI: `workspace discard` and delete with `--keep-worktree` or
`--keep-branch`, `todo done`, creating and deleting tasks, deleting a
summary, `run-check` and `check-log`, resolving review threads. Only in the
app: pinning, reordering the queue, deleting a checkpoint, saving a layout
preset, running setup again. The Electron app had the same split, so none
of these is a parity failure.
## Large inventory

Headless, on the CI runner (CPU renderer, debug build), one wheel notch
and the frames it takes to settle. Run of 2026-12-23; the numbers are in
`inventory-bench.txt` in the `rune-desktop-snapshots` artifact of every
run.

| Workspaces | Elements mounted | Open | Sidebar step, median | Dashboard step, median |
|---|---|---|---|---|
| 20 | 545 | 0.8 s | 293 ms | 273 ms |
| 100 | 1,185 | 1.0 s | 372 ms | 362 ms |
| 200 | 1,985 | 1.7 s | 615 ms | 611 ms |
| 500 | 4,385 | 3.7 s | 1,550 ms | 1,372 ms |

A first attempt at 2,000 workspaces did not finish inside the job's
30 minutes. Every workspace adds about eight elements and about 2.6 ms to
a step: nothing in the sidebar, the Dashboard or History is virtual. The
chat timeline is, and does not grow this way. The Electron app drew every
row too, so this is not a regression against it, but the owner asked for
better. Headless times overstate a real window by a wide margin; what a
person with a few hundred workspaces feels has to be measured in the dev
build. The test holds the line at "no faster than the inventory" until
the lists are made virtual.

## Manual checks

One entry per check that cannot be automated. Each entry has a heading the
row links to, the steps, the platform and build it ran on, the date, and
what happened.

### M-A1: A real notification appears

Steps: in a signed build (WP-29's bundle), start a turn, switch to another
app, wait for the turn to end. Expect one silent banner titled with the
workspace and chat. Repeat for an ask, a session error and a background
task. macOS, Windows, Linux. Result: not run.

### M-A2: The chime is heard once

Steps: sound on, a turn ends while another chat is on show: one chime. With
the system's do-not-disturb on (Windows, Linux; macOS once Focus access is
granted): none. Result: not run.

### M-A3: A long chat scrolls smoothly in the real window

Steps: `make rune-dev` on a chat of several thousand rows; scroll end to
end and read the frame times in the log. Headless numbers come from
`src/screens/workspace/chat/tests/bench.rs`. Result: not run.

### M-A4: A screen reader reads the chat

Steps: VoiceOver, NVDA, Orca. The log is announced with its label; each row
says who spoke; a card's expander says its title and state; an agent prompt
is announced when it appears; find announces the match count. The tree-level
facts are asserted by the slice A tests. Result: not run.

## Intentional differences

Everything marked `changed` above, in one list for the owner to agree to.

| ID | Electron | Rune | Why | Owner agreed |
|---|---|---|---|---|
| 1.2.01 | Windows and Linux: drawn minimize, maximize and close at the top left | At the end of the toolbar, where those systems put them | Platform convention | |
| 1.2.02 | Drag by the sidebar's top band, the workspace top bar or the Settings header | Drag by the one toolbar across the top of the window | One title bar on every page | |
| 1.2.08 | The event stream reconnects every 500 ms, forever | Waits 500 ms, then doubles up to 15 s | A machine that is off is not asked twice a second for hours | |
| 1.2.17 | A link with an unknown scheme does nothing | It does nothing and a notice says the link was not opened | A click that does nothing reads as a bug | |
| 1.2.21 | `desktop.log`, growing without bound, one line per request, event and UI action | `logs/rune-desktop.log`, rotated at 1 MiB, 3 files kept; window, open and error entries | CLEANUP.md §1: unbounded file, free-text categories | |
| 1.2.06 | The app spawns `archcar` detached and waits for its socket | Core's client starts it, as for the CLI; the app, asked to serve, replaces itself with `archcar` | One way to find and start the daemon for every surface (CLEANUP.md §7) | |
| 1.2.14 | Notifications play the system sound and stack; a chat nothing is known about is titled "Thread 42" | Silent (the app has its own chime), carry an id so a repeat replaces the banner, never titled by number | One sound per event; a number means nothing to the reader | |
| 1.2.15 | Do-not-disturb read on GNOME only | Read on Windows, Linux and (with Focus access) macOS | The chime should respect it everywhere | |
| 1.4.01 | Closing the chat on show moves to the first tab; a working chat closes without asking; an unnamed chat is "Chat 3"; a refused close or create says nothing | Moves to the neighbour; asks first; "New chat"; says why | PARITY.md 3.5 confirmations; CLEANUP.md chat tabs | |
| 1.4.06 | A rail tick shows its message in a hover bubble | A tooltip | One tooltip component | |
| 1.4.08 | A card closes when it scrolls out of view; a to-do list is raw tool output; status is shown by color | Stays open; has its own card; "Running" and "Failed" are words | CLEANUP.md rows and cards | |
| 1.4.09 | Expanders are unnamed; command output is one color | Named by the card, say whether open; colored from the theme's terminal palette | Accessibility; CLEANUP.md | |
| 1.4.10 | A picture has a generic description | Says which picture of which card it is | Accessibility | |
| 1.4.12 | A `{file.ext}` marker inside code becomes a chip | Stays as typed | Code is shown as written | |
| 1.4.14 | Find spans both panes, searches loaded rows on the UI thread | Belongs to one chat, searches the whole stored history off the UI thread in one read, shows the text around a match | CLEANUP.md find | |
| 1.4.18 | A model, effort or fast-mode choice made before the agent starts is dropped | Kept and sent when the agent starts | The choice was silently lost | |
| 1.4.19 | Send is swapped for Stop while a turn runs; with a plan waiting the Send button queues an ordinary message; queue buttons show on hover | Stop sits beside Send; the button sends the revision, as Return does; queue buttons always on show and queued text wraps | One meaning per control; reachable by keyboard | |
| 1.4.22 | A prompt does not take focus, is not announced, has no keys for permissions, and a failed answer says nothing | Takes focus, is announced, has keys, ignores keys for 0.4 s after it appears, says when an answer did not go through | Accessibility; a key already on its way must not answer | |
| 1.6.05 | A watched chat's state has its own vocabulary shown by color alone; the create dialog picks agent and model | The workspace stages' words with a dot beside the word; the dialog offers the agent only, the model is picked in the composer | One vocabulary; one place to pick a model | |
| 1.8.05 | No font is shipped; system font stacks | Mona Sans and Commit Mono are shipped and are the defaults; a chosen font still wins | Same look on every computer. Open: PARITY.md 3.5 decision 9 recommends system fonts | |
| 1.8.01 | Theme and the rest of the look come from whichever daemon is connected | Always from this computer | PARITY.md 3.5: connecting to a server should not change how the app looks | |
| 1.2.12 | A separate light page, nothing focusable, no Escape | A themed window with a close button and Escape | It holds a secret and must be easy to close | |
| 1.3.14 | A scrim that does not hold focus | A modal that keeps focus until the machine is ready | Keys must not reach the app behind it | |
| 1.7.01 | Model only; a free-text chord per shortcut, a taken one stolen silently | Agent then model; keys are recorded, a taken chord is refused | No silent loss of a shortcut | |
| 1.7.02 | Applies on Save only; a bad value is dropped; the selected daemon's look | Previews until Save or Discard; bad values refused on the row; always this computer's look | PARITY.md §3.5 | |
| 1.7.03 | "Clients" under "Archcars"; two add forms; token shown as text; one-click remove and rotate | "Machines"; one add dialog; token copied, never drawn; destructive actions ask first | PARITY.md §3.5 and WP-26, WP-27 cleanup | |
| 1.7.04 | Recovery check under Agents; MCP registration under Clients | Recovery under Advanced; tools for agents under Agents | Each card sits with what it is about | |
| 1.7.06 | Leaving with unsaved edits discards them; "First tab shown" offers Files and Intel, which the daemon refuses | Leaving asks first; only accepted tabs are offered | No silent loss; Save cannot fail on a listed choice | |
| 1.7.07 | The app's row checks, downloads and restarts to update | The app's row only checks and says whether this build is behind | Installing the app is WP-29 | |

## Open issues

Every `fail` row and every bug the sweep found that is not fixed yet.

| ID | Issue | Summary |
|---|---|---|
| 1.4.09 | Not filed (CLEANUP.md #81) | The diff card in a chat is a fenced `diff` block: no per-file or per-hunk folding and no word-level marks, which Electron's card had |
| 1.4.14 | Not filed (CLEANUP.md #78) | A find match inside a closed card or nested row outlines the top-level row but does not open it. Electron did the same |
| 1.2.14 | Not filed (CLEANUP.md, busy state) | No switch for system notifications in the app. Same as Electron |
