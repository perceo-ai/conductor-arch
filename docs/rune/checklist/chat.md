# Parity checklist: chat (WP-30A)

One row per Part 1 row of [PARITY.md](../PARITY.md) in the chat slice: all of
§1.4, the Archductor page from §1.6, and the two §1.2 rows about
notifications. Each names the automated tests that exercise the behavior.

- **Result** is `Pass` (does what Electron does), `Changed` (differs on
  purpose; the difference is listed under "Intentional differences") or
  `Open` (a known gap, listed under "Open items").
- Test paths are relative to `crates/rune-desktop/src/`. A name after `::` is
  a test function in that file. Tests marked **new** were added by this sweep.
- Every test runs headless against the fake daemon in the `Rune desktop` CI
  lane (`make rune-check`).

## §1.4 Chat

| Part 1 row | Result | Proof |
|---|---|---|
| Chat tabs | Changed | `screens/workspace/chat_tabs/tests/strip.rs`: `one_chat_is_one_selected_tab_in_a_tab_list`, `terminals_and_closed_chats_have_no_tab_and_an_unnamed_chat_has_one_name`, `more_tabs_than_fit_scroll_and_keep_the_buttons_on_screen`, `a_tabs_mark_and_queue_are_drawn_and_said`, `the_new_chat_button_opens_a_chat_and_shows_it`, `the_keyboard_moves_along_the_tabs_and_shows_each`, `closing_the_chat_on_show_moves_to_its_neighbour`, `closing_the_last_chat_opens_a_new_one`, `a_workspace_with_no_chat_is_given_one`, `a_closed_chat_comes_back_from_the_menu_and_is_shown`, `the_closed_chats_menu_says_when_there_are_none`, `closing_a_chat_whose_agent_is_working_asks_first`. **New**, `chat_tabs/tests/parity.rs`: `a_chat_the_daemon_renames_is_renamed_on_its_tab`, `an_ask_in_a_chat_behind_marks_its_tab_until_it_is_answered`, `the_new_chat_command_opens_a_chat_in_the_pane_in_front`. Last chat per workspace: `screens/workspace/tests/restore.rs`. Rules: `domain/chat/tab.rs`, `domain/chat/thread.rs`. |
| File tab | Pass | `chat_tabs/tests/strip.rs::the_open_file_has_the_first_tab_and_close_closes_what_is_in_front` |
| Timeline data | Pass | `screens/workspace/chat/tests.rs`: `a_burst_of_fifty_updates_is_one_read_at_once_and_one_trailing`, `updates_closer_together_than_the_interval_wait_for_it`, `show_earlier_messages_keeps_the_row_being_read_in_place`, `coming_back_to_the_window_reads_again`, `a_sent_message_shows_at_once_and_is_replaced_by_the_daemons_copy`, `a_chat_that_cannot_be_read_says_so_and_can_be_retried`. `chat/sync.rs` (six tests of the one coalescer). **New**, `chat/tests/parity.rs`: `one_read_of_a_chat_asks_the_four_things_it_draws`, `a_dropped_event_stream_reads_the_chat_again`. |
| Virtualization | Pass | `chat/tests/bench.rs::ten_thousand_rows_scroll_without_laying_out_the_rows_off_screen`, `chat/estimate.rs::longer_messages_are_estimated_taller`. Real-window frame times: manual check M3. |
| Follow bottom and anchoring | Pass | `chat/tests/scroll.rs` (fourteen tests, one per written rule), `chat/tests.rs`: `new_rows_keep_a_reader_at_the_end_pinned_there`, `new_rows_leave_a_reader_who_scrolled_up_alone`, `scrolling_back_to_the_end_follows_again`, `each_chat_remembers_where_it_was_read` |
| Message rail | Changed | `chat/tests.rs`: `a_rail_tick_brings_its_message_to_the_top`, `a_short_chat_has_no_rail`. `domain/chat/rail.rs` (six tests: pitch, merging, active tick). **New**: `chat/tests/parity.rs::the_rail_is_walked_from_the_keyboard`. |
| Generation loader | Pass | `chat/tests.rs::the_loader_says_what_the_agent_is_doing` (Generating, Starting, Still starting after 15 s, gone when idle), `chat/loader.rs::the_wave_never_wraps_into_phase_with_itself`, `domain/chat/generation.rs` (four tests) |
| Row types | Changed | `chat/tests/cards.rs::every_row_kind_and_state_renders_dark_and_light`, `chat/tests.rs::the_list_is_a_labelled_log_and_rows_say_who_spoke`, `domain/chat/row_tests.rs`, `domain/chat/timeline_tests.rs`, `domain/chat/text.rs`. **New**, `chat/tests/parity.rs`: `rows_of_an_unknown_kind_and_answers_still_arriving_are_not_drawn`, `instructions_hidden_in_a_message_are_not_shown`. |
| Card details | Changed | `domain/chat/card/tests.rs` (verb and target, read-only commands, delegation, body kind, to-do list), `chat/tests/cards.rs`: `a_card_names_its_expander_says_its_status_and_keeps_the_readers_choice`, `a_to_do_card_reads_as_a_list_with_each_items_state`, `a_subagents_rows_show_fifty_at_a_time` |
| Images | Changed | `chat/tests/cards.rs::pictures_load_by_size_have_real_descriptions_and_enlarge` |
| Markdown | Pass | `chat/tests/cards.rs::the_markdown_fixture_draws_every_construct` (fixture: `chat/tests/markdown_fixture.md`) |
| File chips | Changed | `chat/tests/cards.rs::a_file_name_in_a_message_is_a_link_that_opens_the_file`, `chat/links.rs::a_file_name_opens_only_when_one_file_has_it`, `domain/chat/card/tests.rs::file_markers_are_found_by_one_grammar` |
| Fork | Pass | `chat_tabs/tests/strip.rs::forking_from_a_message_lands_in_the_new_chat`, `domain/chat/timeline_tests.rs::a_turn_ends_at_its_last_whole_answer`. **New**: `chat_tabs/tests/parity.rs::forking_into_a_workspace_goes_to_it_on_the_forked_chat`. |
| Find in chat | Changed | `chat/find/tests.rs` (seven tests, including `a_term_five_thousand_rows_back_is_found_and_jumped_to`), `domain/chat/search_tests.rs` (ten tests, including `a_hundred_thousand_rows_are_indexed_and_searched`) |
| Composer input | Pass | `screens/workspace/composer/tests.rs`: `an_empty_composer_names_its_parts`, `toggles_ask_the_daemon_and_show_what_it_says`, `with_a_plan_waiting_the_message_is_what_to_change`. `composer/document.rs`, `composer/draft.rs` (chips are atomic, two written forms). **New**, `composer/tests/parity.rs`: `shift_return_starts_a_new_line_and_does_not_send`, `plan_mode_changed_elsewhere_shows_without_asking`. |
| Mentions | Pass | `composer/tests.rs`: `a_file_mention_filters_as_it_is_typed_and_enter_inserts_it`, `the_menu_moves_with_the_arrows_and_closes_on_escape`. `composer/mention.rs` (five tests: trigger, ranking, top 8, wrap). **New**: `composer/tests/parity.rs::the_command_menu_offers_only_the_chats_agents_own_commands`. |
| Paste attachments | Pass | `composer/tests.rs`: `a_long_paste_becomes_a_file_chip`, `pasted_files_are_attached_and_big_ones_are_named` |
| Controls | Changed | `composer/tests.rs`: `toggles_ask_the_daemon_and_show_what_it_says`, `choices_made_before_the_agent_starts_are_sent_when_it_does`, `an_empty_composer_names_its_parts` (context used), `with_a_plan_waiting_the_message_is_what_to_change` ("Waiting for you"). **New**, `composer/tests/parity.rs`: `a_model_of_the_chats_own_agent_is_told_to_the_session`, `a_model_of_another_agent_opens_a_chat_of_its_own`, `effort_is_told_to_the_session`, `ask_first_is_offered_only_to_an_agent_that_can_ask`, `the_plan_and_focus_commands_act_on_the_chat_in_front`. |
| Sending | Changed | `composer/tests.rs`: `enter_queues_the_message_and_empties_the_input`, `a_blank_message_is_not_sent`, `the_send_now_shortcut_goes_into_the_running_turn`, `send_now_with_no_agent_running_queues`, `a_refused_message_comes_back_with_the_reason`, `stop_interrupts_the_turn_and_leaves_the_session`, `the_queue_reorders_from_the_keyboard`. **New**, `composer/tests/parity.rs`: `send_now_puts_a_queued_message_into_the_running_turn`, `a_failed_agent_session_is_said_in_the_banner_and_can_be_dismissed`. |
| Drafts | Pass | `composer/tests.rs::a_draft_stays_with_its_chat_and_its_machine`, `composer/draft.rs::an_unsent_message_comes_back_ahead_of_newer_text` |
| New-chat intro | Pass | `chat_tabs/tests/intro.rs` (five tests), `domain/chat/context.rs` (four tests) |
| Interactions | Changed | `chat/prompts/tests.rs` (fourteen tests: each prompt kind, keyboard answers, wizard, plan approval, refusal, queue of asks). **New**, `chat/prompts/tests/parity.rs`: `a_question_with_no_choices_is_allowed_or_denied`, `a_chat_waiting_for_an_answer_is_not_generating`. |
| Busy state and chime | Pass | `domain/chat/busy.rs`: `each_reading_maps_to_one_state`, `each_sequence_has_exactly_the_finished_edges_it_should`. `screens/workspace/alerts/tests.rs`: `a_finished_turn_chimes_once`, `opening_the_app_on_an_idle_chat_is_silent`, `a_turn_too_short_to_be_read_busy_still_chimes`, `the_sound_can_be_turned_off_and_kept_quiet_for_the_chat_on_screen`, `a_finished_chat_is_marked_until_it_is_seen`. **New**: `alerts/tests/parity.rs::a_chat_whose_subagent_still_works_has_not_finished`. Hearing the chime: manual check M2. |
| Watch digest card | Pass | `domain/archductor_watch.rs` (four tests), `domain/chat/card/tests.rs::watch_digests_are_read_into_their_four_shapes`, `screens/archductor/tests.rs::watch_updates_are_cards_in_its_chat` |

## §1.6 Pages

| Part 1 row | Result | Proof |
|---|---|---|
| Archductor | Changed | `screens/archductor/tests.rs` (thirteen tests: page, chips, pause and resume, rename, delete asks first, composer writes to its chat, watch cards), `screens/archductor/tests/dialogs.rs` (ten tests: create, picker, edit what it watches), `screens/archductor/selection.rs` (four tests) |

## §1.2 Window, process and native integration (notification rows)

| Part 1 row | Result | Proof |
|---|---|---|
| OS notifications | Changed | `domain/alerts.rs::the_notification_policy_table`, `alerts/tests.rs`: `the_chat_on_screen_in_a_focused_window_does_not_notify`, `away_from_the_window_every_one_of_the_four_events_notifies`, `a_chat_in_another_workspace_notifies_even_with_the_window_focused`, `a_chat_nothing_is_known_about_is_never_called_by_its_number`, `an_archductor_chat_is_named_as_the_archductor`. A real banner on each system: manual check M1. |
| Do-not-disturb | Changed | `domain/alerts.rs`: `the_sound_gate_table`, `do_not_disturb_is_read_from_what_the_system_allows`. `alerts/tests.rs::do_not_disturb_holds_the_sound_but_not_the_mark`. `os/alerts.rs::scripted_do_not_disturb_is_what_the_test_says`. |

## Bugs the sweep found

| Found by | Problem | Fix |
|---|---|---|
| `the_rail_is_walked_from_the_keyboard` | The rail took Up, Down, Home and End. Electron's also took Left and Right (A3 §2 "Message rail"). | `chat/rail.rs` takes all four arrows. |
| `the_rail_is_walked_from_the_keyboard` | A step along the rail counted from the message at the top of the view. The last messages of a chat cannot reach the top, so End then Up went back several messages instead of one. | `chat/scroll.rs` remembers the message jumped to until the reader scrolls (rule 8), and `chat/update.rs` steps from it. |

## Manual checks

These cannot run headless. Each needs a person at the named system; none was
run for this PR.

| # | Check | Steps | Result |
|---|---|---|---|
| M1 | A real notification appears | In a signed build (WP-29's bundle), start a turn, switch to another app, wait for the turn to end. Expect one silent banner titled with the workspace and chat. Repeat for an ask, a session error and a background task. macOS, Windows, Linux. | Not run |
| M2 | The chime is heard once | Sound on, turn ends while looking at another chat: one chime. With the system's do-not-disturb on (Windows, Linux; macOS once Focus access is granted): none. | Not run |
| M3 | A long chat scrolls smoothly in the real window | `make rune-dev` on a chat of several thousand rows; scroll end to end and read the frame times in the log. Headless numbers are in `target/rune-snapshots/` from `chat/tests/bench.rs`. | Not run |
| M4 | A screen reader reads the chat | VoiceOver, NVDA, Orca: the log is announced with its label; each row says who spoke; a card's expander says its title and state; an agent prompt is announced when it appears; find announces the match count. The tree-level facts are asserted by the tests above. | Not run |

## Intentional differences

For the owner to agree to. Each is a place where Rune does not do what
Electron did, with the reason. The detail is in
[CLEANUP.md](../CLEANUP.md).

**Chat tabs**
- Closing the chat on show moves to its neighbour, not to the first tab.
- Closing a chat whose agent is working asks first (PARITY §3.5,
  confirmations; one constant in `chat_tabs/seams.rs`).
- An unnamed chat is "New chat" on its tab, not "Chat 3".
- A chat that cannot be closed or made says why; Electron said nothing.

**Timeline, rows and cards**
- A card stays open when it scrolls out of view and back.
- A to-do list has its own card; Electron showed the raw tool output.
- A `{file.ext}` marker inside code stays as typed.
- Command output is colored from the theme's terminal palette.
- An expander is named by its card and says whether it is open; a picture
  says which picture of which card it is; "Running" and "Failed" are words.
- The rail shows a message's text as a tooltip rather than a hover bubble.

**Composer**
- Stop sits beside Send while a turn runs; Electron swapped Send for Stop.
- A model, effort or fast-mode choice made before the agent starts is kept
  and sent when it does; Electron dropped it.
- With a plan waiting, the Send button sends the revision, as Return does;
  Electron's button queued an ordinary message.
- Queue buttons are always on show and queued text wraps.
- One word per action: "Stop", "Send now".

**Agent prompts and find**
- A prompt takes focus, is announced, has keys for permissions, ignores keys
  for 0.4 s after it appears, and says when an answer did not go through.
- Find belongs to one chat (not both panes), searches the whole stored
  history off the UI thread in one read, and shows the text around a match.

**Busy state and notifications**
- Notifications are silent (the app has its own chime) and carry an id, so
  a repeat replaces the banner.
- A notification is never titled "Thread 42".
- Do-not-disturb is read on Windows, Linux and (with Focus access) macOS;
  Electron read GNOME only.

**Archductors**
- A watched chat's state uses the workspace stages' words with a dot beside
  the word; Electron had a fourth vocabulary shown by color alone.
- The create dialog offers the agent only; the model is picked in the
  composer under the page.

## Open items

Known gaps, none silently dropped. Each needs an issue in the Archductor
project before the switch-over.

| Gap | Where it is recorded |
|---|---|
| The diff card in a chat is a fenced `diff` block: no per-file or per-hunk folding and no word-level marks, which Electron's card had. | CLEANUP.md #81 |
| A find match inside a closed card or a nested row outlines the top-level row but does not open it. Electron did the same; listed because CLEANUP.md calls for better. | CLEANUP.md #78 (WP-13) |
| There is no switch for system notifications in the app. Same as Electron; flagged by WP-14. | CLEANUP.md, "Busy state, sound and notifications" |
