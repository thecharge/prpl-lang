# Cyclomatic complexity review

The release limit is 15. Run the check from the repository root.

```sh
tooling/standards/run.sh tooling/standards/complexity.py
```

The full working-tree scan reported zero first-party complexity findings. The initial scan reported 213.
The scanner checks tracked and untracked source files. The approved upstream LibYAML exception remains content-pinned.
The delivery chain also passed all six ownership fixtures and eight complexity fixtures.

## Files over 1,000 lines

The full scan found zero oversized files. Blank lines count.
