# PRPL 5-Learner Usability Study Protocol (`B-PER-1`)

> Status: `[manual/external]` — human study protocol and scoring sheet ready for external participant sessions.

## Study Goal

Measure how fast five new developers learn PRPL without prior experience.
Compare completion rates at 15 minutes and 2 hours.

## Participant Criteria

- Five developers with basic programming experience in Python, JavaScript, or C.
- Zero prior exposure to PRPL syntax or tools.
- Each participant starts at the same local home page with a fresh browser profile.
- Provide the matching installed compiler, source checkout and a writable terminal for the native steps.
- Confirm participation and permission to record task outcomes before collecting any observations.

## Session Schedule

1. **Minutes 0 to 15 (First Program)**: Read Chapter 1 and write a working function with a loop.
2. Between minutes 15 and 60, run the Web, types and slices prompts. Validate CSV data and handle missing values.
3. Between minutes 60 and 120, inspect the compiled trace. Add a bounded loop and run `prpl prove` on one invariant.

## Reader tasks

Give each prompt separately. Keep the scoring notes hidden. Readers may use the published pages and editor help.
Start each search from the home page. Let participants choose their own route.
Ask what they expect before they run a program. Record the first wrong turn even if they recover.

| Prompt | What the observer verifies |
| --- | --- |
| Start a program that prints a greeting. Then write a function with a loop. | Record the first link and output. Run the new function on two inputs. |
| Find the Web example. What happens when someone requests 101 results and then asks for two? | Find the search form. Observe 400 and 200 in that order. Record where the server ran. |
| Find the report with a waiting counter. Remove that counter from the initial counts. How do you repair the error? | Check that the missing key fails. Restore it and run the test. Explain why a patch can omit that key. |
| Repair the third sensor reading. What happens if the first slice includes that reading? | Run the test, include the old value, then repair it. The original keeps 300 and the corrected list holds 30. |
| Build and run the tracing example. Which step compiled the executable? Which call owns both sums? | Find `build.compile_native` in the build file. Match both `compute_step` parents to `pipeline_root` in the program file. |

## Session records and repairs

Use one row per prompt. Record the candidate digest, browser, viewport and zoom once per session.
Use participant codes only. Exclude names, private paths, terminal history and unrelated browser activity.

| Code | Prompt | Elapsed seconds | Links and actions in order | Expected and observed result | Outcome | Repair reference |
| --- | --- | ---: | --- | --- | --- | --- |

Score each prompt as independent, assisted, failed or skipped. A hint counts as assistance.
Record any prerequisite failure separately. Keep failed attempts alongside their replays.
For a wrong link, record the starting page, link text, destination and missing information.
Replay the original route on the repaired candidate in a clean profile. Include the revision and result.
Leave orientation pending until every failed route has a successful replay.
Store automated runs in the change evidence. Only authorized human sessions belong in the learner ledger.

## Pass Criteria

- At least four of five learners finish the 15-minute task without help.
- At least four of five learners finish the 2-hour capstone task cleanly.
- Record confusing diagnostics in the local change log. Get permission before sharing session details externally.

## Results Ledger

| Learner | 15m Task | 2h Capstone | Top Friction Note |
| :--- | :--- | :--- | :--- |
| P1 | Pending external session | Pending external session | None yet |
| P2 | Pending external session | Pending external session | None yet |
| P3 | Pending external session | Pending external session | None yet |
| P4 | Pending external session | Pending external session | None yet |
| P5 | Pending external session | Pending external session | None yet |
