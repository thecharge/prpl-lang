# `std/os`

Environment variables, CLI arguments, process execution, host metadata, and stdio (`exec` capability).

## When to use

Use `std/os` for CLI tools, subprocesses, and platform detection.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `exec` | Yes | Yes | Yes | - | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `env` | `os.env(key: text): text?` | Read an environment variable. |
| `args` | `os.args(): text[]` | Read CLI arguments. |
| `run` | `os.run(cmd: text, args?: text[]): { exit: int, stdout: text }` | Execute a command directly without a shell. |
| `run_opts` | `os.run_opts(cmd: text, args: text[], opts: record): { exit: int, stdout: text, stderr: text }` | Execute a command with cwd, env, stdin, and timeout_ms options. |
| `env_all` | `os.env_all(): record` | Return all environment variables as a record. |
| `set_env` | `os.set_env(key: text, val: text): void` | Set an environment variable for the current process. |
| `unset_env` | `os.unset_env(key: text): void` | Remove an environment variable from the current process. |
| `cwd` | `os.cwd(): text or IoError` | Return the current working directory. |
| `chdir` | `os.chdir(dir: text): void or IoError` | Change the current working directory. |
| `pid` | `os.pid(): int` | Return the current process ID. |
| `ppid` | `os.ppid(): int` | Return the parent process ID. |
| `uid` | `os.uid(): int` | Return the current real user ID. |
| `gid` | `os.gid(): int` | Return the current real group ID. |
| `hostname` | `os.hostname(): text` | Return the machine hostname. |
| `platform` | `os.platform(): text` | Return the host operating system name. |
| `arch` | `os.arch(): text` | Return the host CPU architecture. |
| `cpu_count` | `os.cpu_count(): int` | Return the number of logical CPU cores. |
| `exit` | `os.exit(code: int): void` | Stop the process with the given exit code. |
| `stdout_write` | `os.stdout_write(s: text): void` | Write raw text to standard output without trailing newline. |
| `stderr_write` | `os.stderr_write(s: text): void` | Write raw text to standard error without trailing newline. |
| `stdin_read_all` | `os.stdin_read_all(): text` | Read all available text from standard input until EOF. |

## Errors, faults, and complexity

- **Errors and faults:** Failed commands or denied `exec`/`env` capabilities return `IoError`.
- **Complexity:** Metadata queries run in `O(1)` time.

## Runnable example

```prpl
use `std/os`
let plat = os.platform()
let cpus = os.cpu_count()
assert(plat.len > 0 && cpus >= 1, `os reports platform and CPU count`)
print(plat, cpus)
```

Back to [Standard Library Index](index.md).
