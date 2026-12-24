# Agent workspace on Linux

Local evidence for [section 40](tasks.md) uses [this walkthrough](../../../examples/agent_workspace/README.md).
The [driver](../../../examples/agent_workspace/terminal.c) owns Unix descriptors and signal handling.
[PRPL](../../../examples/agent_workspace/workspace.prpl) chooses pane dimensions, the exit key and CPU and peak calculations.
The [delivery check](../../../scripts/verify_agent_workspace.sh) builds in a local directory and drives the command through another PTY.
Run `bash scripts/verify_agent_workspace.sh target/debug/prpl` on Linux x86-64.
The release host still needs to repeat it against the exact packaged candidate.

## 40.1 · Dependency

The [build script](../../../examples/agent_workspace/build.sh) checks the source, dependencies, Zig and MIT license against fixed digests.
It uses [libghostty-vt 1.1.0](https://lib.ghostty.org/vt/installing.html) from tag `vt-1.1.0`, commit `58deb5fb92503433c9da25047f9e7932b0ef1a2c`.
The build initially mistook the enclosing alpha.7 tag for its own version. Limiting Git discovery to the extraction directory fixed this.
The runtime compares the loaded version to the header version before opening a terminal.

The [tests](../../../tests/hooks/test_workspace_terminal.py) substitute a version function to exercise the mismatch branch.
I also built the [older release](https://release.files.ghostty.org/libghostty-vt/1.0.2/SHA256SUMS) with Zig 0.17.0.
Its source digest was `1dcafa8a3357f3a6bbf4f2696e61de611400c5469518716793dfffd35f008b3e`.
Its dependency digest was `c56156dbea82fdf71f13bf0d704cdf4393b6a04208d7f9691e0d7f60c7f9ca4d`.
Selecting the real older library returned 125 and reported 1.0.2. Restoring 1.1.0 returned zero.

## 40.2, 4, 5, 7, 21 and 23 · Child terminal

All eleven tests passed in the local build. The child read Cyrillic, Chinese and a combining accent.
Resize from 160×50 to 80×24 changed the child grid from 159×47 to 79×21.
A wide glyph split across writes wrapped at the last cell. The next combining mark stayed with its base.
The emulator applied cursor movement, color and erase commands. The host received no child control sequences or title.
A test process printed its error and exited 37. The corrected file printed its success and exited zero.
A child closing all descriptors still returned its eventual status 38.

SIGTERM restored all saved terminal settings. A shell then read and printed a line normally.
Ctrl+] stopped the owned child with workspace status 130 and left a separate session alive.
This covers the foreground process group. A daemon that creates its own session can leave that group.
The pane currently displays plain cell text. Selection and interactive agent workflows need separate checks.

## 40.29–31 · Process counters

The [meter](../../../examples/agent_workspace/meter.h) checks PID and start ticks around reading the memory counters.
The [identity test](../../../tests/hooks/workspace_meter.c) injected a changed start time and rejected both the sample and a retry.
A new baseline permitted another sample. A remote handle displayed unavailable for CPU and RSS.
The comparison clock in the child measured 100 percent against 99.33 percent averaged over eight parent samples.
The other child allocated 48 MiB. RSS moved from 9,696 to 58,916 and back to 9,760 KiB.
The parent compared readings against the child's statm resident pages. Peak stayed at 58,916 KiB.
The first run saw the kernel estimate fall by 64 KiB. PRPL now retains the highest process reading.
No remote provider or physical device was involved.

## 40.9, 12–14, 16, 22 and 39 · Parallel ACP peers

The [PRPL controller](../../../examples/agent_workspace/acp.prpl) negotiates [ACP 1](https://agentclientprotocol.com/protocol/v1/initialization).
The [native transport](../../../examples/agent_workspace/protocol.c) frames input, calls the emitted PRPL function and rewinds each event's arena.
Agent traffic uses separate pipes from the terminal. The client advertises no file or terminal privileges.
The [credential-free peer](../../../examples/agent_workspace/fixture.py) is a protocol test double. No model or credentials are required.

All fifteen PTY tests passed. Opening a session required an absolute workspace and empty server list.
Version two failed with status three. A peer without loadSession refused resume. A supporting fixture replayed its greeting.
Two directories received different session IDs. Ctrl+G opened help and Ctrl+F advanced between panes.
One host write delivered a prompt, a pane switch and a cancellation to their respective destinations.
Cancelling the left stream suppressed its late message while the right completed. The left accepted another prompt afterward.
The client reassembled a split Chinese character and preserved embedded quotes and a backslash.
Another session's message and a file request left the disposable workspace untouched.
Fixture mode kept the REPLAY label on both panes. Counters identify the local peer PID.

The [observer](../../../benchmarks/agent_workspace/run.py) drives four peers through a separate PTY.
The six-second trial completed 24 turns. Longer measurements and native agent sessions need separate results.
The local peer's scripted load response cannot verify live continuation with saved context.
The current terminal has no approval path for actual edits. All such client requests fail closed.

## 40.8, 10 and 15 · Editing and the native server

The PTY test preserved a selection across a 160×50 to 80×24 resize, replaced it and undid the replacement.
The peer verified exact multiline UTF-8 bytes after a split paste. The [editor](../../../examples/agent_workspace/editor.h) retains one undo.
The [local adapter](../../../examples/agent_workspace/local/main.prpl) and PRPL OpenCode server ran as native executables.
A mismatched working directory returned status three before any provider request.
The matching request carried the exact question about six times seven to an isolated loopback provider.
Its two scripted chunks appeared as one answer and an end-of-turn marker. No live model was involved.

## 40.36–37 · Four peer baseline before multiline editing

The [80-column](../../../benchmarks/agent_workspace/replay-80.json) and [160-column](../../../benchmarks/agent_workspace/replay-160.json) runs each completed 7,200 turns and 1,804 sessions in 1,800 seconds.
The controller digest starts with f80a9d28. Repeat the measurements for the final candidate.
Idle CPU measured 0.067% then 0.133% at 80 columns, and 0% then 0.200% at 160 columns.
Sampling added one and three CPU ticks respectively across 15 seconds. Each tick represents ten milliseconds.
Between 30 and 1,800 seconds, host RSS stayed at 4,144 KiB or rose from 4,304 to 4,320 KiB respectively.
Individual controller and peer readings matched their 30-second samples at completion.

The independent PTY observed typed prompt echoes at 17.82 and 17.89 ms p99 respectively.
Four peers alternated turns. This baseline does not measure four simultaneous streams or physical display paint.

## 40.6 and 32–35 · Live rendering under scripted load

The [PTY observer](../../../benchmarks/agent_workspace/latency.py) saw [160.03 ms p99](../../../benchmarks/agent_workspace/initial-80-4.json) on the first narrow four-stream run.
Painting each event displaced the prompt. The controller now records each event and displays the newest row per read.
The paint interval changed from 16 to 8 ms. Results measure the last key through its echo on the outer PTY.
Each run timed 160 unique prompts. All streams advanced during measurement and each finished with exactly 100,000 events.
Submitting the final edited prompt produced the expected peer response.

| Dimensions | One peer p99 | Four peers p99 |
|---|---:|---:|
| 80×24 | [16.18 ms](../../../benchmarks/agent_workspace/stream-80-1.json) | [16.17 ms](../../../benchmarks/agent_workspace/stream-80-4.json) |
| 160×50 | [16.15 ms](../../../benchmarks/agent_workspace/stream-160-1.json) | [16.21 ms](../../../benchmarks/agent_workspace/stream-160-4.json) |

The unpaced burst test found rows 100000, 99950 and 97953 in reverse order. Row 97952 had been evicted.
The timeline stores 2,048 fixed previews per peer. The [fixture](../../../benchmarks/agent_workspace/burst.py) supplied a 57 ms first-token report.
The observer checked first text after 70 ms, another 100 ms before completion and nine tokens divided by elapsed seconds.
It displayed 640 of 2,048 tokens. Over-capacity context and a string token count produced unavailable readings.
All 19 default-build PTY tests passed. These measurements describe local replay.

## 40.11 and 24–28 · Local context and offline history

The native client and server restarted with a temporary data directory and a loopback provider.
The server sent the original question and assistant answer before each new question. Only explicit text-stream requests opt into saved context.
The fork added six. The original subtracted two. Their session IDs differed and their provider messages excluded each other's follow-up.
The test switched from prpl-coder to second-model. Only the server added the synthetic bearer header.
The secret was absent from all saved files and the client display. The client can forward up to 32 saved entries.

Three native server tests passed. The previous disk log lost its prefix after restart.
The new bounded log recovers complete records and uses atomic replacement. A partial third record left four complete entries after another turn.
In a separate PTY test a peer without loadSession recorded a private journal. Offline history displayed the prompt and answer.
Redacted export contained four ordered records and no fixture secret. Reopening the path for writing failed without changing the bytes.
A malformed complete line failed with exit three. No actual model was used.

## 40.17–20 and 40 · Review and packaged walkthrough

The local [walkthrough](../../../examples/agent_workspace/WALKTHROUGH.md) runs a scripted peer against a disposable Python assertion.
The [review controller](../../../examples/agent_workspace/review.h) accepts one explicitly selected regular file and checks its identity and bytes.
The first denial preserved both file digests. A different session, a different file and a stale approval code were refused.
Changing the file after preview prevented application. The next approval changed the expected product from 100 to 42.
Python exited zero. Undo restored the failing assertion and preserved an unrelated edit. Python then exited one.
The in-place write uses an advisory lock. It cannot protect against simultaneous uncooperative writers or power loss.

The default build passed 21 PTY tests and three server tests. The local archive digest was
`ce311e525a3732696520bbf65ab7d8683391cd36f9bd2adb18e019b0e58da311`.
All eleven file digests and five walkthrough tests passed in a fresh extraction. No live agent qualification follows from the replay.

## 40.41 · Recorded results

The [packaged receipt](../../../benchmarks/agent_workspace/runs.json) includes 640 timings and the source and binary digests.
Across the four configurations p99 ranged from 16.10 to 16.26 ms.
Three Python checks rejected source changes, inconsistent peer inputs, an altered percentile and an inactive stream.
The browser verified bar widths, keyboard expansion and return links at widths of 320, 390 and 1440 pixels.

## 40.36 and 40.37 · Packaged terminal after editor changes

The [80-column](../../../benchmarks/agent_workspace/churn-80-1800.json) and [160-column](../../../benchmarks/agent_workspace/churn-160-1800.json)
replays each completed 7,200 turns and 1,804 sessions in 1,800 seconds with four scripted peers.
The host measured echo p99 of 12.55 and 12.72 ms respectively. Idle host CPU rose from 0.067% to 0.200% with sampling.
Each run retained 61 memory samples. These are Linux process RSS totals and can count shared pages more than once.

| Columns | Host RSS at 30 s (KiB) | Host peak (KiB) | Host final (KiB) | Four controllers final (KiB) | Four fixtures final (KiB) |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 80 | 4348 | 4348 | 4340 | 10256 | 48288 |
| 160 | 4512 | 4512 | 4504 | 10248 | 48412 |

Controller and fixture totals at 30 seconds matched their final readings. No live agent ran during these checks.
