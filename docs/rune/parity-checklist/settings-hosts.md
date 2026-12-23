# Parity checklist: settings and hosts (WP-30D)

One row per Part 1 row of [`../PARITY.md`](../PARITY.md) that belongs to the
settings and hosts slice: the settings shell (WP-24), appearance (WP-25),
machines and transfer (WP-26) and host setup (WP-27), plus the CLI flows that
do the same things.

Test paths are relative to `crates/rune-desktop/src/`. Every test named here
runs in the `Rune desktop` CI lane (`make rune-check`), headless, against the
fake daemon unless the row says otherwise.

Results:

- **Pass**: the Rune app does what the Electron app does.
- **Changed**: it does the job differently on purpose. The difference is
  listed under [Intentional differences](#intentional-differences).
- **Manual**: cannot be automated. The check and its recorded result are
  under [Manual checks](#manual-checks).

## 1.7 Settings

| Row | Result | Proof |
|---|---|---|
| Shell: section list, search, back | Changed | `screens/settings/tests.rs`: `every_section_renders_dark_and_light_and_is_accessible`, `the_section_list_is_navigation_with_one_current_item`, `search_finds_a_row_and_jumps_to_it`, `search_says_when_nothing_matches`, `every_control_is_named_after_its_row` |
| General | Changed | `screens/settings/tests.rs`: `choosing_an_agent_sets_its_default_model`, `a_shortcut_is_rebound_refused_when_taken_and_reset`. `screens/settings/tests/hosts.rs`: `what_general_sets_is_kept_on_this_device_across_a_restart` |
| Appearance | Changed | `screens/settings/tests/appearance.rs`, all eleven tests: accent, colors set and reset, invalid values refused, discard, a file written by Electron loads and the reverse, inline color tables, a concurrent change kept, load failure and retry, save from the keyboard |
| Clients: saved machines | Changed | `screens/settings/machines/tests.rs`: `the_section_lists_this_computer_and_the_saved_machines`, `switching_selects_the_machine_and_forgetting_it_comes_back_here`, `adding_a_machine_verifies_it_before_saving_then_switches_to_it`, `the_add_dialog_renders_light_and_hides_the_token_for_ssh`, `a_window_tied_to_one_machine_says_so_without_naming_the_variable` |
| Clients: background service, listen address, tool check | Changed | `screens/host_setup/service/tests.rs`, all nine tests. Reached from Settings: `screens/settings/tests/hosts.rs`: `every_host_card_is_in_its_settings_section_dark_and_light`, `the_cards_act_from_settings_and_destructive_ones_ask_first` |
| Clients: access token show and rotate | Changed | `screens/host_setup/pairing/tests.rs`: `replacing_the_token_asks_first`, `creating_the_first_token_does_not_ask`, `copying_the_token_marks_it_secret_on_the_clipboard`, `the_token_never_reaches_a_tree_a_dump_a_debug_print_or_the_log` |
| Clients: MCP registration | Changed | `screens/host_setup/mcp/tests.rs`, all six tests |
| Clients: pair a phone | Changed | `screens/host_setup/pairing/tests.rs`: `the_pill_and_the_obstacle_say_what_is_in_the_way`, `the_pairing_window_shows_the_code_and_closes_with_escape_or_its_button`, `the_window_says_so_when_no_address_can_be_worked_out`, `on_another_machine_the_card_says_it_is_about_this_computer`, `a_machine_switch_leaves_no_stale_code_in_the_window`. Scanning with a phone: Manual M1 |
| Agents: readiness and recheck | Changed | `screens/host_setup/readiness/tests.rs`: `the_card_renders_each_state_dark_and_light`, `a_failed_refresh_says_to_restart_the_app`, `install_links_open_in_the_browser` |
| Agents: skills and the sync dialog | Pass | `screens/host_setup/skills/tests.rs`, all seven tests |
| Agents: recovery check | Changed | `screens/settings/tests.rs`: `the_recovery_check_reports_what_it_did` |
| Usage | Pass | `screens/host_setup/usage/tests.rs`, all eight tests. Reached from Settings: `screens/settings/tests/hosts.rs`: `a_section_reads_its_cards_when_it_opens_and_not_before` |
| Repository behavior | Changed | `screens/settings/tests/repository.rs`, all six tests. `screens/settings/repository/draft.rs` (four). `settings/source.rs` (seven: only the edited key changes; comments and unknown keys are kept). `screens/settings/repository/table.rs`: `every_value_a_row_writes_is_one_the_cli_and_the_daemon_read` |
| Advanced: app update check | Changed | `screens/settings/tests/hosts.rs`: `the_update_check_says_up_to_date_behind_or_why_it_could_not_tell`. Installing the update is WP-29's row |
| Advanced: daemon update card | Pass | `screens/host_setup/daemon_update/tests.rs`, all seven tests. Under Advanced in Settings: `screens/settings/tests/hosts.rs`: `the_machines_update_card_is_under_advanced_and_works_from_there` |
| Sections stay current | Pass | `screens/settings/tests/hosts.rs`: `the_open_sections_cards_are_read_again_after_a_gap_and_on_coming_back`. `screens/host_setup/tests.rs`: `a_machine_switch_forgets_what_the_old_machine_said` |

## 1.8 Appearance and motion

| Row | Result | Proof |
|---|---|---|
| Themes | Pass | `settings/appearance/live_tests.rs`: `system_mode_follows_the_computer_while_the_app_runs`, `a_change_saved_in_the_daemon_is_drawn_on_the_next_frame`. `theme/tests.rs`: `system_preference_follows_the_os`, `text_meets_aa_on_every_surface_in_every_theme_and_accent` |
| Accents | Pass | `settings/appearance/tests.rs`: `a_preset_accent_adapts_to_the_mode`, `a_hex_accent_is_a_custom_colour_and_a_retired_name_is_the_default`, `a_set_accent_colour_wins_over_the_preset_in_both_modes`. `screens/settings/tests/appearance.rs`: `picking_an_accent_changes_the_app_at_once_and_save_keeps_it` |
| Density | Pass | `theme/sheet`: `every_density_has_a_sheet`. `theme/tests.rs`: `larger_text_grows_rows_and_smaller_text_keeps_them`. `screens/settings/tests/appearance.rs`: `discarding_or_leaving_puts_the_saved_look_back`, `saving_keeps_a_change_made_elsewhere_in_the_meantime` |
| Color tokens | Pass | `theme/overrides.rs`: `every_key_changes_the_token_it_names_and_nothing_is_set_by_default`, `a_set_colour_is_the_same_in_dark_and_light`, `names_round_trip_and_are_the_settings_keys`. `screens/settings/tests/appearance.rs`: `a_color_is_set_previewed_saved_and_reset` |
| Fonts | Changed | `settings/appearance/live_tests.rs`: `chosen_fonts_and_sizes_reach_the_text_the_app_draws`. `theme/typography.rs`: `sizes_outside_the_accepted_range_are_clamped`, `every_style_follows_its_own_size_setting_and_no_other` |
| Motion | Pass | `theme/motion.rs`: `reduced_motion_has_no_duration_and_no_loops`, `durations_are_ordered`. `settings/appearance/tests.rs`: `reduced_motion_comes_from_the_system_not_from_settings` |

## 1.2 and 1.3: the rows about machines and host setup

| Row | Result | Proof |
|---|---|---|
| 1.2 Daemon selection | Pass | `daemon/machines/tests.rs`: `an_environment_pin_outranks_the_saved_selection`, `the_app_follows_a_selection_the_cli_made`, `a_machine_that_does_not_answer_is_not_selected` |
| 1.2 Saved clients | Pass | `daemon/machines/tests.rs`: `saving_validates_and_never_duplicates_an_address`, `rename_and_forget_work_by_id_and_forgetting_the_selected_one_goes_home`, `summaries_carry_no_token`, `a_damaged_file_is_reported_and_left_alone`. `daemon/live/machines_tests.rs` (real TCP listener, core's own file) |
| 1.2 Tailscale discovery | Pass | `screens/settings/machines/tests.rs`: `adding_a_machine_verifies_it_before_saving_then_switches_to_it` (the machines found are listed, one is picked, a saved one offers nothing to press). The discovery itself is core's `archcar::tailscale`, with its own tests in `crates/core`; a real tailnet: Manual M2 |
| 1.2 Phone pairing QR | Changed | `screens/host_setup/pairing/tests.rs`: `the_token_never_reaches_a_tree_a_dump_a_debug_print_or_the_log`, `the_pairing_window_shows_the_code_and_closes_with_escape_or_its_button`, `a_code_on_show_is_drawn_again_when_the_token_is_replaced`. `screens/host_setup/pairing/code.rs`, `reach.rs`, `access.rs` (seven) |
| 1.2 macOS file access | Pass | `screens/host_setup/readiness/tests.rs`: `the_file_access_gate_can_be_put_off_for_this_run`, `coming_back_from_settings_restarts_the_service_and_checks_again`, `a_restart_that_fails_says_so_and_can_be_retried`, `opening_settings_that_fails_says_so`. The real privacy pane: Manual M3 |
| 1.3 Client switcher | Pass | `shell/sidebar/machine/tests.rs`, all five tests |
| 1.3 Setup gate | Pass | `screens/host_setup/readiness/tests.rs`: `the_gate_renders_its_three_forms_dark_and_light`, `the_gate_is_a_modal_that_keeps_focus_and_cannot_be_dismissed`, `checking_again_clears_the_gate_once_the_machine_is_ready`, `a_probe_that_fails_does_not_gate_the_app`, `the_remote_gate_offers_this_computer_and_no_local_actions`, `a_pinned_machine_explains_why_it_cannot_switch` |
| 1.3 Cross-daemon moves | Pass | `screens/settings/machines/tests.rs`: `copying_a_workspace_here_leaves_the_original_running`, `moving_stops_for_running_agents_until_told_to_stop_them`, `moving_asks_where_to_clone_when_the_target_lacks_the_repository`, `a_machine_that_stops_answering_can_be_tried_again`, `closing_a_stopped_move_forgets_it`, `a_move_reaches_its_own_machines_whatever_is_selected`, `a_move_in_progress_shows_each_step_and_where_it_stands`. `shell/sidebar/machine/tests.rs`: `a_workspace_can_be_sent_to_another_machine` |

## CLI parity

The app and the CLI reach the daemon through the same client and the same
request types in `crates/core` (`tests/quality/daemon_uses_core.rs` fails on a
local copy), so a flow is in line when both send the same request or call the
same core function.

| Flow | CLI | Shared with the app | Proof |
|---|---|---|---|
| Saved machines and the one in use | `archductor remote list`, `use`, `connect`, `remove`, `disconnect` | Core's `clients.json` and `remote.json` | `daemon/machines/tests.rs`: `the_cli_and_the_app_agree_on_the_selection_after_the_app_switches`, `the_app_follows_a_selection_the_cli_made`. `daemon/live/machines_tests.rs`: `a_machine_is_saved_only_once_it_answers_and_where_the_cli_reads_it` |
| Find machines on Tailscale | `archductor remote discover` | `archcar::tailscale::discover` | Core's tests; the app calls the same function (`daemon/live.rs`) |
| Copy and move a workspace | `archductor remote import`, `remote transfer` | `archcar::transfer` in core: one function, typed failures | `crates/cli/tests/remote_transfer.rs` (sixteen, real daemons). `screens/settings/machines/tests.rs` runs the same function against core's scripted daemons |
| Repository settings | `archductor archcar settings`, `settings-source`, `save-settings`, `set-prompt-pack` | Same requests; the daemon validates with core's parser | `screens/settings/repository/table.rs`: `every_value_a_row_writes_is_one_the_cli_and_the_daemon_read`. `crates/cli/tests/cli_sessions.rs`: `cli_exports_and_imports_repository_settings` |
| Appearance | `archductor archcar save-settings` on `[customization.view]` | Same keys, core's `ViewSettings` | `screens/settings/tests/appearance.rs`: `a_file_from_the_previous_app_loads_and_what_is_saved_reads_back` (parses what the page saved with core). `settings/appearance/tests.rs`: `the_look_survives_being_saved_and_read_back`. `crates/cli/src/main.rs`: `archcar_save_settings_accepts_complete_appearance_toml` |
| Background service and access token | `archductor service install`, `uninstall`, `status`, `token`, `doctor` | `install_service`, `uninstall_service`, `get_service_status`, `rotate_remote_token`, `service_doctor` | `screens/host_setup/service/tests.rs`: `installing_sends_the_typed_address_and_shows_the_running_service`, `removing_asks_first_and_cancelling_sends_nothing`, `the_tool_check_lists_each_tool_and_what_to_do_about_it` |
| Update a machine | `archductor remote update`, `archductor archcar update`, `archcar auto-update on\|off` | `get_update_status`, `apply_update`, `set_auto_update` | `screens/host_setup/daemon_update/tests.rs`. `crates/cli/src/main.rs`: `remote_update_targets_one_client_or_all_but_not_both`, `auto_update_takes_on_or_off_only` |
| Register Archductor's tools with an agent | `archductor mcp register` | `get_mcp_registration`, `set_mcp_registration` | `screens/host_setup/mcp/tests.rs`: `registering_one_agent_asks_the_daemon_for_that_agent_only` |
| Skills and syncing them | `archductor archcar skills`, `sync-plan`, `sync` | `list_skills`, `get_sync_plan`, `apply_sync` | `screens/host_setup/skills/tests.rs`: `changing_the_selection_replans_and_apply_sends_exactly_that_selection` |
| Readiness | `archductor setup`, `archductor doctor` | `get_setup_readiness` | `screens/host_setup/readiness/tests.rs`: `reports_are_typed_where_they_arrive`, `checking_again_clears_the_gate_once_the_machine_is_ready` |
| Usage | `archductor archcar usage [--refresh]` | `get_provider_usage` | `screens/host_setup/usage/tests.rs`: `refresh_asks_the_machine_to_look_again_and_keeps_the_old_answer_on_failure` |
| Recovery check | `archductor archcar recover-workspace-lifecycle-jobs` | `recover_workspace_lifecycle_jobs` | `screens/settings/tests.rs`: `the_recovery_check_reports_what_it_did` |

No CLI equivalent, by design: default agent and model, sounds and shortcuts
are this app's own preferences; the pairing code is drawn only in a window.

## Intentional differences

Each is better than what Electron does or follows an owner decision in
PARITY.md §3.5. The owner has not signed this list off yet.

| Area | Electron | Rune |
|---|---|---|
| Names | "Clients", nav group "Archcars", "daemon" | "Machines", "this computer", "background service" |
| Search | Filters the section list by keywords, some for features that do not exist | Finds every row and every card, and scrolls to the row |
| Shortcuts | A free-text chord per row, saved on every keystroke; a taken chord is stolen silently | Press the keys to record; a taken or typing chord is refused and names its owner; reset per row |
| Default model | Model only | Agent, then model |
| Appearance | Applies on Save only; a bad value is dropped silently; an inline `colors` table locks the form | Previews while Settings is open, Save keeps it, Discard or leaving puts the saved look back; bad values are refused on the row; inline tables are editable |
| Whose look | The selected daemon's | Always this computer's |
| Fonts | Mona Sans and Commit Mono named first, not bundled | System fonts first |
| Add a machine | Two forms; the Settings one cannot add `ssh://` | One dialog, everywhere |
| Access token | Reveal and hide as text | Never drawn as text; copy to the clipboard, marked secret |
| Pairing window | Separate light page, nothing focusable, no Escape | Themed window with a close button and Escape |
| Destructive actions | Remove service, rotate token, remove registration, "Update anyway" act on one click | Each asks first |
| Where cards live | MCP registration under Clients; daemon update under Advanced; recovery under Agents | Tools for agents under Agents; updates for a machine under Advanced, as in Electron; recovery under Advanced |
| Repository settings | Leaving with unsaved edits discards them silently; a failed load can be saved over | Leaving asks first; a failed load offers a retry and nothing to edit |
| Setup gate | A scrim that does not hold keyboard focus | A modal dialog that keeps focus until the machine is ready |
| "Multiple clients" note | A static paragraph under Clients | Dropped; the service and pairing cards say what a listener is for |
| App update | Check, download and "Restart to update" in Advanced | The check only; installing is WP-29's |

## Found and fixed by this sweep

- **Agents and Usage were empty, and the service, update, pairing, tools,
  skills and readiness cards could not be reached.** They were built
  (WP-27) at a stand-in route that nothing links to, and the settings
  screen still showed "This section is not here yet". Settings now draws
  them under Machines, Agents, Usage and (the update card) Advanced, reads
  them when the section opens, and finds them in search.

- **"First tab shown" offered two values the daemon refuses.** Electron
  offers Changes, Files, Intel and Terminal, and the Rune table copied
  them. The daemon accepts chats, changes, review, checks, todos,
  processes, terminal and checkpoints, so choosing Files or Intel made
  Save fail. The row now offers the eight accepted
  values. Caught by `every_value_a_row_writes_is_one_the_cli_and_the_daemon_read`.
- **Switching machine from Settings → Machines dropped the person on
  General.** A switch starts every screen over; the settings screen came
  back on its first section, so the list they had just pressed in was
  gone. It now comes back on the section it was on. Two WP-26 tests were
  failing on this
  (`switching_selects_the_machine_and_forgetting_it_comes_back_here`,
  `adding_a_machine_verifies_it_before_saving_then_switches_to_it`).

## Manual checks

These cannot run headless. **None has been run for this pull request**: each
needs hardware or an OS state the test machine does not have. They are
recorded here as not run so that nobody reads them as passed.

| Id | Check | Steps | Result |
|---|---|---|---|
| M1 | A phone pairs from the code | Settings → Machines → Pair a phone → Show code; scan with Archductor for iOS on the same network; the phone lists this machine's workspaces | Not run (needs an iPhone with the app) |
| M2 | Machines on a real tailnet are found | On a tailnet with a second machine running the service: Settings → Machines → Add machine; the machine is listed and connects | Not run (needs two machines on one tailnet) |
| M3 | macOS file access | With the service installed by launchd and no Full Disk Access: the gate shows the file-access form; "Open settings" opens the privacy pane; on return the service restarts and the gate clears | Not run (changes this Mac's privacy settings) |
| M4 | Real service install | `make rune-dev` against a scratch home: Settings → Machines → Install, then Remove; `archductor service status` agrees after each | Not run |
| M5 | Screen reader | VoiceOver on macOS reads each settings row's title with its control, announces save results and the setup gate as a dialog | Not run; shared with the WP-30 accessibility pass |

## Cleanup lists

The "Cleanup while porting" lists of WP-24 to WP-27 and the settings and
hosts items of appendix A5 §12 were checked item by item against the Rune
code: 51 items, 41 fixed. The ten that are not, none of them copied
silently:

| Item | Where it stands | Why it is left |
|---|---|---|
| WP-26: refusals and transfer state found by message prefix | The app matches on core's typed `TransferError` only. Inside core, `archcar/transfer/target.rs` and `resume.rs` still read two daemon messages by prefix, as named constants | Needs typed refusals from the daemon: a daemon change, out of scope for a parity package |
| WP-27: control flow on "mid-turn" | One function, `host_setup/daemon_update/adapter.rs`, still looks for the phrase in the refusal | Same: the daemon sends no typed reason. `CLEANUP.md` records the follow-up |
| A5 §12: control flow on error text | `daemon/error.rs` sorts SSH failures by what `ssh` printed | `ssh` gives nothing else to go on |
| WP-27: install links keyed by display name | Agents are keyed by provider key. The GitHub row is still recognised by its name, in one place (`readiness/links.rs`) | The daemon gives that row no key. `CLEANUP.md` records the follow-up |
| WP-27: `resets_at` decoded at the boundary | Typed and clamped where it arrives, but still seconds as an integer rather than a shared time type | No shared time type exists yet; every other timestamp is a string |
| WP-27: one refresh verb | Seven verbs became four, each with its own meaning: "Refresh" reads again, "Try again" follows a failure, "Check again" runs the readiness checks, "Check now" runs the recovery check | Owner's call whether four is one too many |
| WP-26: "Forget" for a machine, "Remove" elsewhere | Kept: "Forget" is Electron's word, and forgetting a machine removes nothing from that machine | Owner default: match Electron |
| WP-26: tokens in plain text in `clients.json` | Unchanged. UI code never reads a token back | The CLI and the Electron app read the same file; changes with them. `CLEANUP.md` §1 |
| A5 §12: focus when a settings section opens | Opening a section moves no focus | Not decided: moving it would take a keyboard user out of the list they are walking |
| A5 §12: the pairing window is announced | The window takes focus and its close button is focused. No test proves a screen reader announces it | Manual check M5 |

Closed here: the stand-in for the settings sections (`settings/hosted.rs`)
is gone. `Route::HostSetup` remains as a page of the same cards for
`--scene host-setup` and the cards' own tests; nothing in the app links to
it.
