# Security Policy

PRPL treats security as a core compiler guarantee.
Do not open a public issue for an unpatched vulnerability.

## 1. Report a Flaw

1. Use GitHub Private Vulnerability Reporting on this repository.
2. Include the affected component, PRPL version, and minimal reproduction steps.
3. State whether the flaw breaks taint tracking, sandboxing, memory safety, or package locking.

## 2. Response Timeline

1. Maintainers acknowledge every private report within 48 hours.
2. Maintainers confirm impact and scope within 5 business days.
3. Fixes ship with a regression test and a security advisory.

## 3. Scope

This policy covers the `prpl` binary, `libprpl_rt`, `prpl-stdlib`, `prpl.lock`, the WASM playground, and the Docker web IDE.
