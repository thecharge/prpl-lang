//! Shared HDL IR factory helpers for `prpl-backend-hdl` mutation-killing integration tests.
#![allow(dead_code)]

use prpl_backend_hdl::HdlModule;
use std::collections::BTreeSet;

pub fn empty_module(name: &str) -> HdlModule {
    HdlModule {
        name: name.into(),
        clocks: BTreeSet::new(),
        ports: vec![],
        signals: vec![],
        synchronizers: vec![],
        comb_blocks: vec![],
        ff_blocks: vec![],
        sva_properties: vec![],
    }
}
