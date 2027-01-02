# Review a failing test in a terminal

Start inside the extracted `prpl-workspace` directory on Linux x86-64.
Use Python 3.11 or newer and a terminal at least 80 columns wide and 24 lines high.
This walkthrough runs a scripted peer locally. It needs no model, token or network connection.

```bash
sha256sum --check SHA256SUMS
bin="$PWD"
case_dir=$(mktemp -d)
cd "$case_dir"
printf 'assert 6 * 7 == 100\n' > check.py
"$bin/prpl-workspace" --hold -- python3 -B check.py
```

Read the assertion failure. Press Enter to leave the screen and check for exit code one.
Start the review with the following command.

```bash
"$bin/prpl-workspace" --replay --review check.py -- python3 -B "$bin/review_fixture.py"
```

1. Send `repair`. Compare the original 100 with the proposed 42.
2. Enter `/deny` and check for `No repair`.
3. Send `repair` again. Enter `/approve` followed by a space and the new eight-character code.
4. Check for `Confirmed repair`. Leave this session open.
5. In another shell, run `python3 -B check.py` in the same temporary directory. Expect exit zero.
6. In the first shell send `/undo`. Run the test again in the second shell. Expect the assertion failure.
7. Enter `/quit`. The client restores the terminal.

The client accepts the PRPL extension `_prpl/review_edit` only for the selected file in the first pane.
Supply an existing regular file in the working directory. Links and paths through subdirectories are refused.
Review supports short printable ASCII replacements up to five lines, 60 columns per line and 256 bytes.
Use `/review` to show a pending change again. A new review replaces the approval code.
The controller checks file identity and contents before writing and before undoing the last accepted change.
It uses an advisory lock and writes in place. Avoid concurrent editors and keep backups of important work.
An independently launched peer still has its own operating system permissions. Only run programs you trust.
