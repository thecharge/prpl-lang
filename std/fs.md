# `std/fs`

Filesystem metadata, directory traversal, atomic writes, locks, and SHA-256 hashing.

## When to use

Use `std/fs` for file discovery, directory creation, and safe path checks.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `fs:read` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `read` | `fs.read(path: text): Data or IoError` | Read a file as opaque Data. |
| `write` | `fs.write(path: text, content: text): void or IoError` | Write text to a file. |
| `exists` | `fs.exists(path: text): bool` | Return true when path exists. |
| `is_dir` | `fs.is_dir(path: text): bool` | Return true when path is a directory. |
| `is_file` | `fs.is_file(path: text): bool` | Return true when path is a regular file. |
| `file_size` | `fs.file_size(path: text): int` | Return file size in bytes or -1 if unreadable. |
| `walk` | `fs.walk(root: text, glob?: text, include_hidden?: bool, no_ignore?: bool): text[]` | Recursively list non-binary files honoring .gitignore and globs. |
| `walk_opts` | `fs.walk_opts(root: text, opts: record): text[]` | Recursively walk files with globs, file types, nested .gitignore/.ignore, follow-symlinks, max_depth, and text mode. |
| `is_stdin_pipe` | `fs.is_stdin_pipe(): bool` | Return true when standard input is a pipe or redirected file. |
| `is_stdout_tty` | `fs.is_stdout_tty(): bool` | Return true when standard output is an interactive terminal. |
| `lock_directory` | `fs.lock_directory(path: text): bool` | Hold one exclusive directory lock until exit. Return false on contention, symlinks or unsupported hosts. |
| `modified_seconds` | `fs.modified_seconds(path: text): int` | Return a regular file's modification time in Unix seconds. Return -1 for missing, virtual or unsupported files. |
| `sha256` | `fs.sha256(path: text): text or IoError` | Read a regular file in blocks. Return its SHA-256 checksum as lowercase hexadecimal text. |
| `safe_path` | `fs.safe_path(base: text, rel: text): text or IoError` | Join a relative path to a trusted base. Reject absolute paths and parent components. |
| `list_entries` | `fs.list_entries(dir: text, follow?: bool): record[]` | List directory entries with native metadata. |
| `list_names` | `fs.list_names(dir: text, include_hidden?: bool): text[]` | Fast directory entry name listing using opendir/readdir with zero stat or passwd syscalls. |
| `stat_entry` | `fs.stat_entry(path: text, follow?: bool): record?` | Return native metadata record for a single path, or null when missing. |
| `mkdir` | `fs.mkdir(path: text): void or IoError` | Create a single directory. |
| `mkdir_all` | `fs.mkdir_all(path: text): void or IoError` | Recursively create a directory and all missing parents. |
| `remove` | `fs.remove(path: text): void or IoError` | Remove a file or empty directory. |
| `remove_all` | `fs.remove_all(path: text): void or IoError` | Recursively remove a file or directory tree. |
| `rename` | `fs.rename(from: text, to: text): void or IoError` | Rename or move a file or directory. |
| `copy` | `fs.copy(from: text, to: text): int or IoError` | Copy a file and return the number of bytes copied. |
| `append` | `fs.append(path: text, content: text): void or IoError` | Append UTF-8 text to a file, creating it if absent. |
| `read_bytes` | `fs.read_bytes(path: text): int[] or IoError` | Read raw bytes (0..255) from a file. |
| `write_bytes` | `fs.write_bytes(path: text, data: int[]): void or IoError` | Write raw bytes (0..255) to a file. |
| `readlink` | `fs.readlink(path: text): text or IoError` | Read the target of a symbolic link. |
| `symlink` | `fs.symlink(target: text, link: text): void or IoError` | Create a symbolic link at link pointing to target. |
| `canonicalize` | `fs.canonicalize(path: text): text or IoError` | Resolve all symlinks and relative segments to an absolute canonical path. |
| `chmod` | `fs.chmod(path: text, mode: int): void or IoError` | Set POSIX file permissions mode bits. |
| `temp_dir` | `fs.temp_dir(): text` | Return the system temporary directory path. |
| `temp_file` | `fs.temp_file(prefix?: text): text or IoError` | Create a unique temporary file and return its path. |

## Errors, faults, and complexity

- **Errors and faults:** Missing files or denied `fs:read`/`fs:write` capabilities return `IoError`.
- **Complexity:** Single-file metadata calls are `O(1)`. Tree walks scale with entry count.

## Runnable example

```prpl
use `std/fs`
let dir = fs.temp_dir()
assert(dir.len > 0 && fs.is_dir(dir), `temp_dir returns an existing directory`)
print(fs.is_dir(dir))
```

Back to [Standard Library Index](index.md).
