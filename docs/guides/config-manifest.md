# PRPL Compiler and Runtime Configuration Manifest

Every compiler and runtime default comes from the central `prpl-config` crate.
Run `prpl config --json` or `prpl config --markdown` to print this manifest live.

## Toolchain Identity

| Setting | Value |
| :--- | :--- |
| `version` | `1.0.0-alpha.8.6` |
| `author` | `Radoslav Sandov` |
| `website` | `https://sndv.xyz` |
| `license` | `MIT` |

## Decorator Budget (`DecoratorBudgetConfig`)

| Setting | Default | Meaning |
| :--- | :--- | :--- |
| `max_steps` | `10000` | Maximum compile-time evaluation steps per decorator |
| `max_nodes` | `4096` | Maximum AST nodes created per decorator |

## Static Compliance (`[compliance]` in `pkg.toml`)

These limits apply at Level 2. Each package setting overrides the default for its selected level.

| Setting | Default | Meaning |
| :--- | :--- | :--- |
| `max_fn_lines` | `60` | Maximum lines per function (`E017`) |
| `max_complexity` | `12` | Maximum branching complexity per function (`E017`) |
| `max_nesting` | `4` | Maximum block nesting depth (`E017`) |
| `max_escape_hatches` | `10` | Maximum escape hatches per package (`E019`) |
| `max_file_lines` | `1000` | Maximum lines per source file (`E017`) |
| `max_params` | `7` | Maximum parameters per function (`E017`) |
| `default_level` | `1` | Default level for scripts without `pkg.toml` |

## Formatter and Spell Checker (`prpl fmt`, `prpl spell`)

| Setting | Default | Meaning |
| :--- | :--- | :--- |
| `fmt.indent_spaces` | `4` | Canonical spaces per indent level |
| `fmt.max_depth` | `32` | Maximum recursive directory depth |
| `spell.enabled` | `true` | Enable offline spell checking (`W010`) |
| `spell.max_depth` | `32` | Maximum recursive directory depth |
| `skip_dirs` | `.git, target, node_modules, dist, .prpl-cache, prototype, vendor, site` | Directories skipped during recursive walks |

## Structured Logger (`std/log`, Pino-Compatible)

| Setting | Default | Meaning |
| :--- | :--- | :--- |
| `default_level` | `info` | Minimum active log level |
| `level_env` | `PRPL_LOG_LEVEL` | Environment variable overriding log level |
| `pino_numeric_levels` | `true` | Emit Pino numeric codes (20/30/40/50) |
| `inject_otel_context` | `true` | Attach active `@span` trace and span IDs |
| `redact_keys` | `password, passwd, secret, token, api_key, api-key, apikey, authorization, private_key, access_key, client_secret` | Secret fields masked as `[REDACTED]` |

## Memory and Build Defaults

| Setting | Default | Meaning |
| :--- | :--- | :--- |
| `memory.default_limit_mb` | `64` | Default bounded memory cap in MiB |
| `memory.max_body_bytes` | `1048576` | Default HTTP body limit before applying memory budgets |
| `memory.stream_chunk_bytes` | `262144` | Read window for files and streamed HTTP JSON |
| `build.default_backend` | `c11` | Default native codegen backend |
| `build.cas_enabled` | `true` | Enable Unison content-addressed build and run cache |
| `build.cache_dir_env` | `PRPL_CACHE_DIR` | Environment variable overriding CAS path |
| `build.max_mono_depth` | `32` | Maximum generic specialization recursion depth |
