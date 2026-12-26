#!/usr/bin/env bash
# Keep the normal Cargo build available on machines without a prepared dependency.
native_args=()
if [[ "${PRPL_USE_PREPARED_Z3:-0}" == 1 ]]; then
    native="$(python3 -B scripts/native_dependency.py verify)"
    host="$(rustc -vV | sed -n 's/^host: //p')"
    native_args=(--config "target.$host.z3.rustc-link-search=[\"native=$native\"]"
                 --config "target.$host.z3.rustc-link-lib=[\"static=z3\",\"stdc++\"]")
fi
