# Titan CLI

A coding assistant for the terminal, written in PRPL 8.8. No packages, about 900 lines.

```sh
prpl build --release main.prpl -o titan
./titan some-folder
```

It talks to any model server that speaks the OpenAI chat format.

| Setting | Default |
| --- | --- |
| `TITAN_URL` | `http://127.0.0.1:11434/v1/chat/completions` (Ollama on your machine) |
| `TITAN_MODEL` | `qwen3-coder` |
| `TITAN_PROVIDER` | `auto` (`openai`, `openai_responses`, `anthropic`, `gemini`, `ollama`) |
| `OPENAI_API_KEY` | empty; bound strictly to `openai` / `openai_responses` on `https://api.openai.com` |
| `ANTHROPIC_API_KEY` | empty; bound strictly to `anthropic` on `https://api.anthropic.com` |
| `GEMINI_API_KEY` | empty; bound strictly to `gemini` on `https://generativelanguage.googleapis.com` |
| `TITAN_KEY` | empty; bound strictly to `ollama` / custom `https://` endpoints when explicitly selected |

Credentials stay scoped per provider and approved HTTPS origin. Titan never falls back to another provider's API key. Any credentialed request over cleartext `http://` fails before opening a socket. Local unauthenticated `http://127.0.0.1` or `http://localhost` works without credentials.

## What it can do

Read a page, read, list, search, write and change files, and run a program. Files stay inside the open folder.
Before it runs anything it asks: `y` yes, `n` no, `a` always. `run` starts a program directly, without a shell.
Running programs is not limited to the folder, so look before you press `a`.

Keys: enter sends, esc stops, tab walks through Files, Code and Output, arrows bring back earlier messages, ctrl c quits.

## Files

`main` the window loop and keys. `state` what the window knows. `view` and `look` draw it. `screen` sends only the rows that changed.
`work` the part that thinks, a second process, so the window never freezes. `wire` talks to the model. `tools` does the work.

## Try it without a model

```sh
cd recording/tape && prpl build --release main.prpl -o tape && cd ../..
./recording/tape/tape recording/small.json 8200 &
mkdir -p playground
TITAN_URL=http://127.0.0.1:8200/v1/chat/completions TITAN_MODEL=recorded ./titan playground
```

Type anything and press enter. `tape` plays back a written conversation, one turn per answer.

## Good to know

- In the film, the model's replies are such a recording, written by hand (`recording/x-feed-session.json`).
  Everything Titan did with them was real: the files, the builds, the tests, the 3,000 pages, the times.
- I have tested it only with recordings, not with a live model yet.
- Answers over plain `http` appear while they arrive. Over `https` they arrive in one piece, because `http.fetch_stream` in 8.8 delivers everything at the end.
- Linux only: it reads `/dev/tty` and `/proc`.
