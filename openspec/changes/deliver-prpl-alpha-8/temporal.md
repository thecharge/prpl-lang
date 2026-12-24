# Civil time and clocks

## Civil time checks for 9.1 through 9.14

`tests/language/time_boundaries.prpl` reproduces incorrect native results at both signed limits.
One previous conversion produced -1000 instead of the greatest millisecond count.
UndefinedBehaviorSanitizer reported signed overflow. Checked scaling, remainder arithmetic and final-result range checks fixed the reproducer.
Legacy operations saturate. UTC day arithmetic reports overflow and handles cancellation across both limits.

`tests/language/temporal.prpl` covers the six distinct record shapes and their typed fields.
Instants and durations need exact signed milliseconds. Calendar inputs reject invalid days and excess precision.
A local date and clock carry no implied offset. Supplying a zone converts them to an instant.
Parsing validates offsets against that zone. A repeated hour can be identified by its offset.
The default advice is to pass `reject`. Callers explicitly select a resolution policy.

The VM, C11 and optimized C11 printed the same fourteen expected lines.
The browser repeated the fixture through `web/test_iso_registry.mjs`.
Generated C passed GCC AddressSanitizer and UndefinedBehaviorSanitizer with immediate failure enabled.
Results included `15/01/2026 14:05 +02:00` and the recovered `2026-01-15T12:05:00Z`.
The invalid directive in `%Y-%Q` reported `pattern[3]`.
A spring calendar day kept noon. Adding 24 elapsed hours reached 13:00.
The rejects and recoveries cover Sofia, Lord Howe Island, Apia and a missing zone.

## Zone provenance

Use [IANA 2026f](https://www.iana.org/time-zones) from the public-domain compiled source distribution.
The snapshot covers UTC years 1970 through 2100 inclusive. Other UTC years return a range error.
`scripts/generate_zone_transitions.py` verifies the source hash before compiling `tzdata.zi` with `zic`.
It checks each change from `zdump` against Python ZoneInfo on both sides.
Source SHA-256 is `49d01476c12dacecef55c4b02dc7080c743325880081f332701f682ca840262c`.
A second generation reproduced SHA-256 `766c7607c8e7da4d8191d3e7b0ede7124dcb1645a429d831ef0b02f0bddff2d5`.
The 598 names share 308 timelines and 30,895 intervals.

`cargo test --locked -p prpl-stdlib time::` passed four tests.
The transition test checks both adjacent milliseconds and all three resolution policies at every change.
The round trip checks each timeline near both limits, including historical offsets with seconds.
Use `offset_seconds` to keep these offsets exact. Minute-only output refuses to discard seconds.

## Configured time checks for 9.15 through 9.28

The optional `pkg.toml` table `[ntp]` takes a host, port, deadline in milliseconds and retry count.
The host is required. Defaults are port 123, 1,000 milliseconds and no retries.
Two configuration tests covered missing settings, malformed hosts, numeric limits and recovery.
The CLI rejects invalid settings before executing a program.
Both runtimes read host time first and check the package network grant before name resolution.
The VM and Unix C client use one connected UDP socket per sample and a total monotonic deadline.
A platform name lookup can outlive that deadline. Each runtime limits outstanding resolver work to one thread.

The [NTP timestamp exchange](https://www.rfc-editor.org/rfc/rfc5905.html#section-8) supplies timing information only.
No physical clock adjustment or public time service is part of these tests.
A fixed exchange spanning the 2036 rollover gave 100,000 microseconds offset and 30,000 microseconds delay.
The conservative uncertainty estimate was 140,001 microseconds. The response is unauthenticated.

Ten tests in `tests/hooks/test_clock.py` passed against the candidate VM and independent local binaries.
The loopback responder checked request timestamps and returned a known quarter-second shift.
Invalid quality, stale references and mismatched replies failed before recovery in the same process.
Timeout retained host time and a failure reason. The caller rejected fallback.
Linux syscall traces showed no sockets for offline or denied reads.
Successful and timed-out samples closed their UDP descriptors. No tested path invoked a clock setter.
Compilation, imports, formatting and monotonic reads sent no packets to the listener.
Chromium used its host date and reported network unavailability with zero attempts.
Other host platforms and public servers remain untested.

## Reader examples for 30.8 through 30.11

The generated [reference](../../../docs/guides/stdlib-reference.md) demonstrates country lookup and email validation with errors followed by repairs.
It also demonstrates Sofia formatting, parsing, calendar arithmetic, offline operation and a configured clock.
All eight catalog checks and nine registry and time checks passed.
The latter include LLVM execution of the four fixtures.
The clock test executed the documented source with and without the example settings, substituting only the loopback port.
