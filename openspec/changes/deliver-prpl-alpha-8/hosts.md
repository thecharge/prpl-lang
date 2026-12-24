# Hosted build checks

All checks ran on Linux x86-64. The development compiler still reports alpha.7.
Cross-compiled binaries establish architecture and format. The other hosts need native installation and execution.

## Compilation and recovery

The first reproduction in `target/hosts.nY0vJI1o` left an empty macOS output after an undeclared `O_NOFOLLOW`.
The strict Darwin headers now expose that flag. File operations keep their link checks.
Windows lacked the declarations for [FILETIME](https://learn.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-filetime)
and [GetSystemTimeAsFileTime](https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getsystemtimeasfiletime).
The emitted clock now uses the Windows declarations and bounds the conversion before multiplication.

Run `python3 -B tests/hooks/test_host_outputs.py target/debug/prpl`.
All five tests passed with Zig 0.14.0 and cache reuse disabled.
The Windows time fixture imported the system clock function in both PE images.
Eight conversion vectors passed UBSan against Python dates and a live host timestamp rounded to 100 ns.
Inputs before 1970 return zero. Overflow saturates at the largest signed 64-bit nanosecond value.

| Target | Checked output | Executed |
| --- | --- | --- |
| Linux x86-64 | ELF64 machine 62 | Hello, PRPL! |
| Linux Arm64 | ELF64 machine 183 | No |
| macOS x86-64 | Mach-O executable 0x1000007 | No |
| macOS Arm64 | Mach-O executable 0x100000c | No |
| Windows x86-64 | PE machine 0x8664 | No |
| Windows Arm64 | PE machine 0xaa64 | No |

The two macOS Arm64 aliases first differed in debug records containing compiler cache paths and timestamps.
Deterministic builds omit those records. Both names now produce identical bytes without the cache paths.
The installer also selected `macos-aarch64` for both Darwin machine spellings and rejected an unknown one.

The generated hello source previously included database drivers. Separating the database flag reduced 556,311 bytes to 520,878.
Positive fixtures still emitted HTTP and database drivers independently.
The [link tests](../../../crates/prpl-backend-c11/src/cross.rs) failed a real unresolved reference twice.
No empty file remained. An existing output survived, then the repaired executable returned 23.
Empty, missing and symlink outputs were rejected. A matching digest did not admit an empty cache entry.

## Installer checks

Run `python3 -B tests/hooks/test_host_install.py` with Bash and PowerShell 7.4 or newer on the test path.
All three tests passed. The [Bash installer](../../../scripts/install.sh) and [PowerShell installer](../../../scripts/install.ps1) used offline fixture archives.
Each rejected duplicate or wrong digests, missing or empty programs, bad version probes, links and a blocked destination.
All three previous programs retained their bytes and ran. A subsequent valid archive replaced them without leftover staging files.

PowerShell 7.6.5 came from the [Microsoft Ubuntu repository](https://learn.microsoft.com/en-us/powershell/scripting/install/install-ubuntu).
The local package matched SHA-256 `dd683d29a5c95ed43e426f4fe1679469d8b89e78ea955455f6238a0b0e6f1a24`.
It ran from a scratch directory with a private test home.
The Windows filenames contained executable Linux test scripts. Actual Windows package testing remains open in §19.
The release host needs PowerShell on its test path. No tool was installed system-wide.

## Linux development archives

The locked Z3 dependency rebuilt in 386.05 seconds.
The two independent builds in `target/paired.5wpY8QtG` produced identical compilers.
Their SHA-256 was `06d9fd173e9bfd8ef0eb32bd3c5cdc5ecce59e1b0e2ee65a871c167221c623fe`.
The first archive build stopped with E046 in the benchmark copy of grep.
The shipped grep now follows the example's separate argument and search budgets.

The [offline check](../../../scripts/verify_linux_archive.sh) used the same archive function as release packaging.
Both archives in `target/linux-install.LBYiCKBi` matched SHA-256 `1ec40af49030922f2b892f57d91c2c95e859be996d8735cde441bc76622b1b9c`.
Offline installation preserved the bytes of all three programs. Both the VM and standalone binary printed `Hello, PRPL!`.
The installed tools passed all 64 [grep comparisons](../../../benchmarks/grep_rg/test_parity.sh) and 40 [jq comparisons](../../../benchmarks/jq_1gb/test_parity.sh).
Later shared-library changes need another pair of builds. These are development results on the Linux maintainer host.

The [compiler cache](../../../crates/prpl-backend-c11/src/cas_cache.rs) retains the v2 semantic identity.
The initial version bump broke a public identity test. The v3 artifact key now distinguishes the changed toolchain output.
The five binary cache tests passed after this repair.
