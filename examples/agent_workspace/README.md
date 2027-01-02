# Inspect a process in a terminal

Start in the alpha.8 checkout on Linux x86-64. Use a terminal at least 80 columns wide.
Install Rust, GCC, Python 3.11 or newer, curl, tar and the PRPL build tools.
The first build downloads three pinned archives into `target/agent-workspace` and checks their digests.
It uses a private Zig installation for the terminal library.

```bash
cargo build --locked -p prpl-cli
bash scripts/verify_agent_workspace.sh target/debug/prpl
target/agent-workspace/prpl-workspace -- cat
```

Type `Здравей 世界` and press Enter. The terminal echoes the input and `cat` repeats it.
Resize the window and type another line. Press Ctrl+] to stop the child and restore normal input.
The interrupted session reports exit 130. Ctrl+C goes to the foreground program inside the pane.

## Inspect a failed test

Use `--hold` to read the final screen before pressing Enter.
In the first command the expected product is wrong. The corrected test exits with zero.

```bash
target/agent-workspace/prpl-workspace --hold -- python3 -c 'assert 6 * 7 == 41'
target/agent-workspace/prpl-workspace --hold -- python3 -c 'assert 6 * 7 == 42'
```

The program after `--` runs with your permissions in the current directory.
Run only commands you trust. This terminal does not intercept their file writes or network calls.

## Try two conversations without credentials

The local Python fixture speaks the [Agent Client Protocol](https://agentclientprotocol.com/protocol/v1/overview) over standard streams.
It echoes prompts and splits a Chinese character across two writes. It cannot generate answers or edit files.
Create a second working directory and start both copies.

```bash
mkdir -p target/second
peer="$PWD/examples/agent_workspace/fixture.py"
target/agent-workspace/prpl-workspace --replay -- python3 -B "$peer" ::: target/second python3 -B "$peer"
```

1. At `You >`, send `wait` to the first peer. Leave it waiting.
2. Press Ctrl+F to switch. Send `hello` and check for `Fixture > 世界 hello`.
3. Switch back with Ctrl+F. Send `/cancel`. The first conversation reports `cancelled`.
4. Send `/new` to create a fresh session in that directory. Use Ctrl+G for help.
5. Send `/quit` to close one peer. Press Ctrl+F to reach the other. Ctrl+] stops the whole workspace.

Try a failed handshake with `--hold --replay -- python3 -B "$peer" wrong-version`.
The peer chooses version two. The client reports an incompatible version and exits with status three.
Remove `wrong-version` to negotiate version one again.

To run your own local ACP program, replace `--replay` with `--acp` and supply its command after `--`.
The program starts immediately. Choose its working directory and permissions before launching it.
Each `:::` introduces another directory and command. You can start up to four programs.
To reopen a known session, add `--resume ID` before `--`. The first peer must advertise `loadSession`.
The client declines tool requests by default. An independent program can still act with its own permissions.

## Review a repair

The verification command builds a separate local archive containing the client, server, libraries and two scripted peers.
Extract it to a new directory. Follow the [packaged walkthrough](WALKTHROUGH.md) to reject, approve and undo a repair.

```bash
installed=$(mktemp -d)
tar -xzf target/agent-workspace/prpl-workspace-linux-x86_64.tar.gz -C "$installed"
cd "$installed/prpl-workspace"
cat WALKTHROUGH.md
```

## Edit a prompt

Press Ctrl+O to insert a newline and Enter to send the prompt.
Use the left and right arrows to move and hold Shift to extend a selection.
Ctrl+A selects everything. Type to replace the selection and press Ctrl+Z to undo the last change.
A bracketed paste counts as one change. The prompt accepts up to 16 KiB.

Enter `/tools` to see the eight newest tool updates. Try `/tools check` to filter by a case-sensitive substring.
The timeline retains 2,048 rows per session. Long rows show a UTF-8 preview of up to 1,023 bytes.
During a burst the pane draws the newest row from each read. The counter includes every accepted update.

The timer starts when the prompt goes to the peer. First text measures the first nonempty reply chunk.
Total measures the whole turn. Only an agent can report when its model produced the first token.
The optional PRPL extension reads `firstTokenMs` and `outputTokens` under `_meta["prpl.sndv.xyz/usage"]` in the prompt result.
The rate divides the reported output tokens by total turn seconds. Missing counts display as unavailable.
ACP usage updates provide used tokens and context capacity. The client never counts bytes as tokens.

## Talk to a local PRPL server

Start the [OpenCode server](../../docs/guides/opencode-server.md) with a provider you trust.
Run the following command from its workspace, replacing 4096 with its loopback port.

```bash
bin="$PWD/target/agent-workspace"
"$bin/prpl-workspace" --acp -- "$bin/prpl-local" 4096
```

Set `bin` to the absolute build directory if your server uses another workspace.
The adapter checks the server directory before opening a session. It supports unauthenticated loopback servers only.
Each prompt sends up to 32 entries of saved conversation text to the configured provider.
The server collects the response before the adapter displays it. Cancellation cannot recall a submitted HTTP request.
The meter measures the adapter process. The adapter requests text only.

Copy the ID from the session banner. To resume after restarting the server, keep the same private `OPENCODE_DATA_DIR`.
For example, set `session` to the copied ID and `profile` to a configured `provider/model` name.
The first command resumes the original and switches model. The second creates a separate conversation from that point.
Keep credentials on the server. Use only a model name in the profile.

```bash
"$bin/prpl-workspace" --acp --resume "$session" -- "$bin/prpl-local" 4096 --model "$profile"
"$bin/prpl-workspace" --acp -- "$bin/prpl-local" 4096 --fork "$session"
```

## Keep a transcript

Saving is off by default. Choose a new path in a private directory for each run.
The file contains unencrypted messages from the first pane, including any secrets typed into the prompt.
The following example uses a temporary directory. Send a message and then `/quit`.

```bash
archive=$(mktemp -d)
bin="$PWD/target/agent-workspace"
"$bin/prpl-workspace" --replay --journal "$archive/chat" -- python3 -B "$PWD/examples/agent_workspace/fixture.py" no-load
"$bin/prpl-chat" --history "$archive/chat"
"$bin/prpl-chat" --export "$archive/chat"
```

History works offline even for a peer without live resume. It skips an incomplete final record and reports the interruption.
Export writes JSON lines with the speaker and character count for each chunk. It withholds all message text.
Review the output before sharing. Chunk counts and lengths remain visible.

## Read the meter

The meter samples the command or the local ACP peer. CPU compares changes in process time with elapsed time.
The replay banner identifies a fixture run. Its readings describe local processes. They cannot establish model performance.
Add `--no-sample` as the first flag to switch sampling off.
A busy logical core measures 100 percent. The first reading needs a second sample.
RSS shows resident memory in KiB. Peak keeps the highest process reading, including the kernel estimate.
Shared pages can appear in more than one process. Adding RSS readings can count a page twice.
The last number gives the sample time in milliseconds on the host's monotonic clock.

The emulator handles cursor movement and escape sequences. The pane displays plain text.
It drops child styling and titles and keeps only the current screen.
The driver ends the owned process group on exit. A program that creates another session can escape that group.
The Linux checks use local children. Windows support and live agent qualification remain open.

## Inputs

The [libghostty-vt installation guide](https://lib.ghostty.org/vt/installing.html) describes its source and dependency archives.
The build script pins version 1.1.0, checks its MIT license and copies it beside the program.
The client checks the loaded library version before changing terminal settings.
