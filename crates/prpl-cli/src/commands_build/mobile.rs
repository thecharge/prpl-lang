//! Mobile shared-library build dispatch (Android NDK `.so` and iOS `.xcframework`).

use std::path::Path;

use prpl_backend::mobile_targets::{
    MobileBuildOutcome, MobileSdkConfig, MobileTarget, build_plan_for_paths, execute_mobile_build,
};
use prpl_pir::PirModule;
use prpl_syntax::ast::Item;

/// Build a mobile shared library target (Android/iOS) via C11 shared ABI emission.
pub(crate) fn build_mobile_target(
    prog: &prpl_syntax::Program,
    pir: &PirModule,
    path: &Path,
    work_dir: &Path,
    target: MobileTarget,
    out_path: Option<&Path>,
    cfg: &MobileSdkConfig,
) -> Result<MobileBuildOutcome, String> {
    let exports: Vec<String> = prog
        .items
        .iter()
        .filter_map(|item| {
            let Item::Export { item: inner, .. } = item else {
                return None;
            };
            let Item::FnDecl(fd) = inner.as_ref() else {
                return None;
            };
            Some(fd.name.clone())
        })
        .collect();
    let refs: Vec<&str> = exports.iter().map(String::as_str).collect();
    let plan = build_plan_for_paths(target, path, work_dir, out_path, &refs, cfg)
        .map_err(|e| e.to_string())?;
    let guard = format!("PRPL_{}_H", plan.lib_name.to_ascii_uppercase());
    let (c_src, hdr_src) =
        prpl_backend_c11::shared_abi::emit_shared_c_and_header(pir, &exports, &guard)
            .map_err(|e| e.to_string())?;
    let stage = tempfile::Builder::new()
        .prefix("prpl_mobile_")
        .tempdir()
        .map_err(|e| e.to_string())?;
    execute_mobile_build(&plan, &c_src, &hdr_src, stage.path(), out_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prpl_check::check_program;
    use prpl_pir::lower_program;

    #[test]
    fn mobile_targets_route_before_wasm_and_report_missing_sdk() {
        let td = tempfile::tempdir().expect("tempdir");
        let src = td.path().join("lib.prpl");
        let parsed = prpl_syntax::parse(
            "export fn add(a: int, b: int): int { return a + b }\n",
            "lib.prpl",
        );
        let pir = lower_program(&parsed.program, &check_program(&parsed.program, "lib.prpl"));
        let cfg = MobileSdkConfig {
            host_os: "linux".into(),
            ..Default::default()
        };
        for (target, code) in [
            (MobileTarget::AndroidAarch64, "MISSING_ANDROID_NDK"),
            (MobileTarget::IosAarch64, "IOS_REQUIRES_MACOS_XCODE"),
        ] {
            let err =
                build_mobile_target(&parsed.program, &pir, &src, td.path(), target, None, &cfg)
                    .unwrap_err();
            assert!(
                err.contains(code) && !err.to_ascii_lowercase().contains("wasm"),
                "{err}"
            );
        }
    }
}
