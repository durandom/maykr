# Build: fewer tests with real tools (`fewer`)

Bead `maykr-2d1`. Less is asked of real tools, and what still is runs faster. The goal: the rehearsals
in five minutes or less, and the tests of the full check in half the time, both on the daemon's host.

**The first is reached, the second is not.** The rehearsal takes 100 to 105 s, where it took 1219 s and
1278 s. The tests of the full check take 580 s in sum, where they took 893 s: 35 % less, and not half.
One scene, *hooks*, was red in these runs for a fault of the stage; it is mended, and section 4 says
what has not been played since.

## 1. The times

### The rehearsal

Before is from the bead, measured on the daemon's host on 2027-01-02. It has the total and one scene;
the other scenes were not timed one by one. After is from the UAC, the same host and the same day, at
`6b45b458`: three runs, each alone, side by side and in memory.

| | Before | After: first, second, third run |
| --- | --- | --- |
| played with plain git | 1219 s | not played a second time: one scene alone has plain git |
| played with the worktree tool, all of it with the demo | 1278 s | 105, 100, 101 s |
| the scenes alone | not timed | 89, 81, 82 s |
| `an_arena_that_stops_answering_in_the_middle_holds_up_nobody` | 290 s | 0 s: a test on the fakes, with a clock that is set |
| `a_question_nobody_answers_rings_the_phone` | not timed | 0 s: on the fakes |
| `the_slayer_steers_one_mission_from_the_browser` | not timed | 0 s: on the fakes |
| `the_slayer_opens_the_uac_from_the_browser_and_mail_reaches_it` | not timed | 0 s: on the fakes |
| `a_command_that_destroys_is_refused_in_an_opened_session_without_checks` | not timed | 0 s: on the fakes |
| `the_slayer_chooses_whom_to_open_and_goes_from_one_session_to_another` | not timed | 0 s: on the fakes |
| `a_tab_a_person_closes_leaves_its_seat_empty_until_nothing_can_run_on` | not timed | 0 s: on the fakes |
| `scenario_1_from_an_idea_to_a_closed_mission_with_the_daemon_killed_on_the_way` | not timed | 88, 79, 81 s |
| `hooks_are_refused_by_name_and_given_up_on` | part of scenario 1 | 43 s and more, until its last look failed (section 4) |
| `scenario_10_two_arenas_on_one_host` | not timed | 61, 58, 59 s |
| `scenario_10_with_the_worktrees_of_plain_git` | the run with plain git | not read, 55, 57 s |
| `a_hud_stands_on_the_daemons_host_and_a_new_version_of_it_comes_up_after_q` | not timed | 19 s |
| `the_slayer_brings_a_repository_in_and_its_onboarding_session_does_the_rest` | not timed | 27 s |

The scenes play side by side, so the rehearsal takes as long as its slowest scene, or the test of the
demo. `scripts/rehearsal.sh` prints how long the scenes took and how long all of it took.

### The tests of the full check, on the Arena

The same host before and after: Linux, 16 cores, files in memory, and `MAYKR_TEST_BD`,
`MAYKR_TEST_DCG` and `MAYKR_TEST_WT` at `skip`. It was not quiet: the load was about 2.5 both times,
from other work. Sources were edited during the first run, documents during the second. One run each.

| Seconds, as the test programs say | Before | After |
| --- | --- | --- |
| all of them | 125.4 | 92.0 |
| `maykrd`, `far.rs` | 17.05 (52 tests) | 3.06 (53) |
| `far.rs` with 19 tests | 6.55 | 3.37 |
| `forge-git`, `landing.rs` | 3.96 | 0.58 |
| `worktrees_contract.rs` | 4.06 | 0.58 |
| `gate-local`, `check.rs` | 3.46 | 1.07 |
| `forge_contract.rs` | 2.61 | 0.40 |
| `mux-rex`, `contract.rs` | 3.62 (91) | 3.49 (90) |
| `mux-rex`, `switch.rs` | 4.05 (19) | 4.02 (13) |
| tests that passed | 4611 | 4574 |
| marks for the full check | 383 | 339 |
| of them for git | 161 | 126 |

So a quarter is gone here, and not half. What is left here is mostly waiting for real seconds, in tests
of exactly that: `standing.rs` 6.0, two `far.rs` 5.1 and 5.0, `stand_in.rs` 5.0, `guard.rs` 5.0,
`switch.rs` 4.0. A shorter time in them would be another deadline than the one maykr has.

### The tests of the full check, on the daemon's host

With the real work store, guard and worktree tools. Before is from the bead, after from the UAC at
`6b45b458`, one run, alone.

| | Before | After | What was done |
| --- | --- | --- | --- |
| all tests, in sum | 893 s | 580 s | |
| tests | 4612 | 4575 | |
| by the clock, with the build | not noted | 669 s | |
| adopt, 3 tests | 156 s | 107 s | the big scale has 1200 old beads and not 2500. The other two are as they were |
| store | 159 s | 94 s | the upgrade tests copy the prepared store in place of making one each (7 to 10 s apiece) |
| contract | 67 s | 51 s | nothing but what is in the table below |
| `maykrd`, `far.rs` | 105 s | 35 s at the most | 26 of its tests need no git any more; the repository of the others is copied |

Three programs are called `far`. They took 35, 26 and 25 s, and the figures do not say which is which.

## 2. What was done

- **Seven scenes are tests on the fakes.** What they say of rules, order, deadlines and texts is held in
  engine, daemon, API, CLI and HUD. Six scenes stay. The bead says "about three"; the others are:
  - *hooks*: cut out of scenario 1 so that it plays beside it. Only the worktree tool runs hooks.
  - *scenario 10 with plain git*: the one place where the way without the tool differs.
  - *the HUD on the daemon's host*: nothing else shows the real HUD on a real terminal.
- **The rehearsal plays once**, side by side and in memory, with the test of the demo beside it. The gate
  has two parts and not three.
- **The false alarm is mended.** A first backup on its way to its target is a note of `maykrd check`.
  It is wrong when it is late, or when the daemon calls it held up.
- **A lab of git is made once in a test process and copied.** Each test made six calls
  of git for its own before. Labs live side by side now, except on macOS, which looks at every new process.
- **Where git only has to be there, a stand-in of 21 lines answers** (`git-lab/src/stand-in.sh`,
  `Lab::without_git`). It knows six questions and fails for every other one.

No mock library was added.

## 3. What was moved, joined or dropped, and what proves it now

### Scenes

| Scene | What proves it now |
| --- | --- |
| `an_arena_that_stops_answering_in_the_middle_holds_up_nobody` | daemon `daemon.rs`, the same name; daemon `far.rs` `an_arena_lost_in_a_start_keeps_no_second_token_once_it_is_back`; maykrd `wired.rs` `an_arena_on_another_host_that_does_not_answer_is_said_and_left_alone`; maykrd `far.rs` `the_mux_of_a_project_asks_nothing_of_an_arena_that_is_away`; worktree-wt `far.rs` `the_projects_hooks_run_there_once` |
| `a_command_that_destroys_is_refused_in_an_opened_session_without_checks` | maykrd `far.rs` `nothing_starts_where_the_guard_does_not_answer`, `the_guard_is_asked_on_the_arena`; shims `guard.rs`; the real guard: guard-dcg `real.rs`; API `opened.rs` `a_refused_or_failed_opening…` |
| `a_tab_a_person_closes_leaves_its_seat_empty_until_nothing_can_run_on` | engine `opened.rs` `mail_for_an_opened_session_closed_in_an_app_waits_until_that_can_run_no_longer`; maykrd `wired.rs` `the_daemon_has_a_clock_beside_the_one_of_the_wall_and_it_goes_on`; the real mux: mux-rex `contract.rs` `a_terminal_closed_for_undoing…` |
| `a_question_nobody_answers_rings_the_phone` | daemon `bell.rs`; maykrd `bell.rs` `a_decision_in_the_work_store_rings…`; CLI `scenarios.rs`, which answers with the words of the ring |
| `the_slayer_steers_one_mission_from_the_browser` | HUD `steers.rs` `an_idea_becomes_a_closed_mission_from_the_browser_alone` |
| `the_slayer_opens_the_uac_from_the_browser_and_mail_reaches_it` | daemon `daemon.rs` `an_opened_session_that_reported_is_still_there_for_a_daemon_that_starts_again`; API `opened.rs`; HUD `opens.rs` |
| `the_slayer_chooses_whom_to_open_and_goes_from_one_session_to_another` | maykrd `check.rs` `a_home_from_before_the_tabs_is_refused_and_passes_once_it_is_brought_over`; HUD `opens.rs` `a_role_that_works_alone_is_proposed_so`; API `opened.rs`; API `look.rs` `a_session_in_an_arena_of_one_project_alone_is_in_the_list_of_all` |
| the hooks in scenario 1 | `hooks_are_refused_by_name_and_given_up_on`, a scene of its own |
| all scenes once more with plain git | `scenario_10_with_the_worktrees_of_plain_git`, for making and removing worktrees here and on another Arena |

What no test shows any more is the whole of such a scene in one piece with real programs: each link is
held, and the chain in scenario 1, scenario 10 and the repository brought in.

Four faults were put in to see the new tests red: contacts not handed over, no steady clock, a mux that
is not watched, the old condition of the first backup. Each was found.

### Dropped or joined

| Test | What proves it now |
| --- | --- |
| gate-local `exit.rs` `a_red_gate_goes_back_to_the_owner_three_times_and_then_to_the_coordinating_role` | engine `end_to_end.rs`, scenario 8; that a real red wakes the owner: `exit.rs` `the_local_gate_is_red_for_a_head_that_would_meet_a_conflict` |
| mux-rex `there.rs`, the 35 cases of the contract of the mux, over the way to another Arena | the same 35 cases in `contract.rs`. The tool gets the same words on both ways: `tool.rs` `on_its_own_host_the_tool_gets_the_same_arguments`. That the verbs go that way: `there.rs` `the_mux_there_is_asked_there_and_no_tool_of_this_host_runs`, which also lists, types, reads and stops now |
| mux-rex `contract.rs` `a_mux_sees_and_stops_only_the_sessions_of_its_namespace` | `two_namespaces_with_one_project_share_its_session_and_see_only_their_own`; what a person has: `stopping_the_last_agent_leaves_the_session_and_what_a_person_has_in_it` |
| mux-rex `provision.rs` `the_check_sees_two_agents_of_a_project_share_its_session…` | `the_check_passes_against_a_server_of_its_own…`, which runs the same check once and has its words |
| mux-rex `switch.rs` `without_an_app_a_switch_says_that_none_is_connected` | `an_app_that_is_asked_goes_and_the_switch_names_it`, which asks before an app is there, too |
| … `a_named_app_that_is_not_connected_is_named_in_the_answer` | `apps.rs` `with_nobody_to_ask_the_answer_says_who_is_missing`; `switch.rs` `only_the_apps_the_setting_names_are_asked` |
| … `a_switch_to_a_session_that_is_not_there_names_it` | the contract's `a_switch_to_a_session_that_is_not_there_says_so`; `lib.rs` `a_session_without_a_terminal_or_a_window_is_not_shown…` and `a_switch_fails_where_no_command_can_be_run…` |
| … `a_client_that_is_asked_is_told_the_window_and_went…` | `an_app_that_is_asked_goes_and_the_switch_names_it` |
| … `a_client_that_refuses_did_not_go_and_its_words_come_back` | `an_app_that_declines_is_a_no_that_says_why` |
| … `a_client_that_does_not_react_is_given_up_after_its_share_of_the_time` | `every_client_is_asked_in_its_turn_whatever_the_one_before_did`, which has its words about the time |

### Off real git: the same test, now in the everyday check

They assert what they did before. Where git has to answer, the stand-in does.

- maykrd `far.rs`, 26: `the_mux_of_an_arena_is_asked_over_there…`, `a_seat_taken_by_hand…`,
  `what_can_be_opened…`, `a_role_on_a_harness_that_may_not_run…`, `the_daemon_places_the_guard…`,
  `on_the_daemons_own_host…`, `the_table_of_an_arena_names_its_mux…`,
  `a_file_about_the_guard_that_is_refused…`, `a_summon_whose_harness_is_not_there…`,
  `a_harness_without_a_program…`, `an_arena_nobody_described…`, `what_is_missing_on_an_arena…`,
  `the_check_says_when_no_mux_server…`, `the_tool_of_the_mux_says_its_version…`,
  `a_tool_nobody_could_ask_about…`, `an_arena_that_names_no_mux…`, `the_check_asks_from_there…`,
  `while_a_daemon_runs_a_maykr…`, `a_maykr_that_cannot_be_run_there…`, `a_login_that_is_not_seen…`,
  `a_table_for_an_arena_nobody_declared…`, `an_onboarding_session_works_in_the_clone…`,
  `the_old_tool_stands_behind…`, `no_onboarding_session_starts…`,
  `an_onboarding_session_without_yolo…`, `an_arena_without_a_mux_onboards_nothing…`
- shims `shims.rs`, 5: `in_a_session_the_work_store_tool_is_denied…`, `the_denial_names…`,
  `outside_a_session_the_work_store_tool…`, `a_shim_never_runs_itself…`,
  `a_maykr_that_does_not_answer…`
- gate-local `check.rs`, 2: `a_gate_without_a_command…`, `a_run_without_a_verdict…`
- forge-git `clone.rs`, 1: `what_cannot_be_configured…`

### Changed in size

`a_store_of_thousands_comes_over_in_pieces…` is `a_store_of_more_than_a_thousand_comes_over_in_pieces…`:
1200 old beads make four pieces (2500 made seven). The daemon dies before the third, so whole pieces
came before the stop and more than one comes after it. `MAYKR_ADOPT_BEADS=2500` plays the old size.

## 4. Run on the daemon's host

The work store tool, the guard's tool and the worktree tool are not on the Arena this was built on. So
the UAC ran it on the daemon's host on 2027-01-02, at `6b45b458`:

1. **The rehearsal, three times: red each time, in one scene and always the same.** All other scenes
   passed. In `hooks_are_refused_by_name_and_given_up_on` what the scene is about passed, and its last
   look for secrets failed: it wanted three tokens at the least. Since the scene plays alone it has two,
   of its one session and of the login. The fault was in the stage and not in maykr. Mended after these
   runs: each scene says how many tokens there are at the least, two here and three in the others. The
   look itself is as strict as before.
2. **The full check with the real tools, once: ended with 0.** The changed tests of `upgrade.rs` and
   `adopt.rs` are in it.

Not played since the mend: the rehearsal. The UAC plays it once more before this lands. Until then no
run of all scenes has ended with 0, and the whole time of *hooks* is not known.

## 5. Not reached, and why

- **Half the time of the full check.** It is 35 % less on the daemon's host (580 s of 893 s) and a quarter
  less on the Arena. Adopt and store are still 201 s of the 580: their time is the real work store.
- **14 tests of starts in maykrd `far.rs` still ask real git.** They need a fake for the worktrees, and
  the choice between git and the tool is a closed one in `seats.rs`. That is a change of the product for
  the sake of its tests, and the copied repository makes them cheap already.
- **Tests of git that two could say in one** (one in `far.rs`, `shims.rs` and the CLI's `binary.rs`, two
  each in gate-local `check.rs` and in `look.rs`) were left: tenths of a second each. So were about
  twenty of the mux, whose files together take ten seconds here.
- **Tests of the store, the guard and the worktree tool that may say nothing new** were read and named, and
  not touched beyond the above: a test that cannot be run before and after is not taken away on a
  reading. The candidates are the refusals in `values.rs` and `adopt.rs` of bead-bd, which need no
  store, and the 20 cases of the worktree contract that run twice.
- **Adopt at 700 beads** stays: its kills are set by the clock to hit the middle of a piece, and another
  number would have them miss it. That can only be tried where the tool is.
