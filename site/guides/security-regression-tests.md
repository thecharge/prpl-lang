# Security regression tests

Run these checks from a source checkout with Python 3.11 or later.
Build the compiler first, or set `PRPL_BIN` to an existing compiler.

```sh
cargo build --locked -p prpl-cli
PRPL_BIN=target/debug/prpl python3 -B tests/security/run_stride_suite.py
```

## Spoofing

- Changing a locked dependency invalidates its integrity check. Test `test_s1_lockfile_tampering_rejected`.
- Package operations reject unsafe repository arguments. Test `test_s2_git_option_injection_in_pkg_url_rejected`.
- Publication fails outside a qualified release repository. Test `test_s3_publish_rejects_unclean_or_unsigned_repo`.
- Workspace settings and project executables cannot select the editor compiler automatically. Test `test_s4_editor_compiler_selection`.
- Release entry points reject compiler overrides before building. Test `test_s5_release_compiler_selection`.
- Native builds reject project-local compiler paths and recover with an installed driver. Test `test_s6_native_compiler_selection`.
- Stage TCP RPC authenticates requests with HMAC-SHA256 and rejects malformed framing flags. Test `test_s7_stage_tcp_hmac_and_frame_validation`.
- Package signatures reject trust-root downgrades and JWT checks reject spoofed claims. Test `test_s8_pqc_trust_root_and_jwt_claim_spoofing_blocked`.

## Tampering

- Restoring a changed checkpoint fails its integrity check. Test `test_t1_checkpoint_tampering_rejected`.
- The C compiler preserves PRPL string data. Test `test_t2_c11_codegen_string_escape_injection_blocked`.
- Package checks enforce the license policy. Test `test_t3_copyleft_license_rejected`.
- The packaged compiler must match the independent build digest. Test `test_t4_packaged_compiler_identity`.
- OpenAPI generation scopes auth security requirements strictly to @group-protected routes. Test `test_t5_openapi_auth_scoped_per_route`.
- Optimizer LICM preserves impure bounds and HDL lowers nested control and proofs. Test `test_t6_licm_impure_bounds_and_hdl_proofs_sound`.

## Repudiation

- The security checker reports embedded secrets. Test `test_r1_hardcoded_secret_e035_cannot_be_bypassed`.
- The security checker reports weak cryptography. Test `test_r2_weak_crypto_e036_cannot_be_bypassed`.
- MCP proof checks fail closed on Unknown and CLI emits CycloneDX 1.6 CBOM. Test `test_r3_mcp_prove_fails_closed_and_cbom_emitted`.

## Information disclosure

- The checker follows untrusted data into a restricted operation. Test `test_i1_taint_laundering_blocked_e016`.
- Documentation output stays inside its target directory. Test `test_i2_doc_target_path_traversal_rejected_e039`.
- Registry downloads block credentials on HTTP hosts that only resemble loopback addresses. Test `test_i3_registry_token_transport`.
- Stage TCP server zeroizes and shrinks receive buffers on client disconnect. Test `test_i4_stage_disconnect_zeroizes_scratch`.
- MCP manifest reads reject symlinked pkg.toml escapes outside the workspace root. Test `test_i5_mcp_manifest_symlink_jail_enforced`.

## Denial of service

- The compiler handles the tested expression depth without a panic. Test `test_d1_deeply_nested_expressions_bounded_no_crash`.
- The VM handles the tested JSON depth without a panic. Test `test_d2_deeply_nested_json_bounded_no_crash`.
- The VM and native runtime report memory exhaustion at a declared limit. Test `test_d3_mem_limit_enforced_with_memory_error_vm_and_native`.
- Both VM and C11 runtimes bound deeply nested JSON without crashing. Test `test_d4_deeply_nested_json_bounded_on_c11`.
- Accepted stage TCP sockets enforce SO_RCVTIMEO and SO_SNDTIMEO against Slowloris stalls. Test `test_d5_stage_and_http_socket_timeouts_enforced`.
- Snapshot decoding and VM read builtins reject unbounded allocation sizes. Test `test_d6_snapshot_codec_and_vm_read_oom_bounded`.

## Elevation of privilege

- Package checking rejects capabilities outside the parent package limit. Test `test_e1_native_sandbox_and_capability_enforcement`.
- The toolchain container declares an unprivileged user. Test `test_e2_toolchain_dockerfile_is_rootless`.
- Dependency checks cover all configured features and enforce the advisory policy. Test `test_e3_deny_toml_enforces_all_features_and_zero_advisories`.
- Taint analysis blocks untrusted os.run commands, variable shells, pipes, and fs paths. Test `test_e4_taint_sinks_os_run_and_fs_paths_blocked_e016`.
- VM sandbox_fs blocks host filesystem or OS access and rejects temp_file traversal. Test `test_e5_vm_sandbox_fs_and_temp_file_traversal_blocked`.
