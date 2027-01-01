//! Integration tests for pluggable Android NDK and iOS Xcode mobile targets (`Task 9.5a`).

use prpl_backend::mobile_targets::{
    MobileSdkConfig, MobileTarget, build_plan, build_plan_for_paths, execute_mobile_build,
    render_c_header, render_ios_modulemap, render_xcframework_info_plist, resolve_mobile_toolchain,
    sanitize_lib_name,
};
use prpl_test_support::TempWorkspace;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

#[test]
fn parses_all_four_mobile_target_triples_and_rejects_unknowns() {
    assert_eq!(
        MobileTarget::parse("aarch64-linux-android"),
        Some(MobileTarget::AndroidAarch64)
    );
    assert_eq!(
        MobileTarget::parse("x86_64-linux-android"),
        Some(MobileTarget::AndroidX86_64)
    );
    assert_eq!(
        MobileTarget::parse("aarch64-apple-ios"),
        Some(MobileTarget::IosAarch64)
    );
    assert_eq!(
        MobileTarget::parse("aarch64-apple-ios-sim"),
        Some(MobileTarget::IosAarch64Sim)
    );
    assert_eq!(MobileTarget::parse("wasm32-wasip1"), None);
    assert_eq!(
        MobileTarget::AndroidAarch64.android_abi(),
        Some("arm64-v8a")
    );
    assert_eq!(MobileTarget::AndroidX86_64.android_abi(), Some("x86_64"));
    assert_eq!(MobileTarget::IosAarch64.apple_sdk(), Some("iphoneos"));
    assert_eq!(
        MobileTarget::IosAarch64Sim.apple_sdk(),
        Some("iphonesimulator")
    );
}

#[test]
fn android_fails_closed_when_ndk_missing_and_resolves_when_present() {
    let empty_cfg = MobileSdkConfig {
        android_ndk_home: None,
        host_os: "linux".to_owned(),
        ..MobileSdkConfig::default()
    };
    let err = resolve_mobile_toolchain(MobileTarget::AndroidAarch64, &empty_cfg).unwrap_err();
    assert_eq!(err.code, "MISSING_ANDROID_NDK");
    assert!(err.message.contains("ANDROID_NDK_HOME"));

    let ws = TempWorkspace::new("fake-android-ndk");
    ws.write_file(
        "toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang",
        "#!/bin/sh\n",
    );
    let cfg = MobileSdkConfig {
        android_ndk_home: Some(ws.path().to_path_buf()),
        android_api_level: 24,
        host_os: "linux".to_owned(),
        ..MobileSdkConfig::default()
    };
    let plan = build_plan(
        MobileTarget::AndroidAarch64,
        "demo-core",
        ws.path(),
        &["score", "rank"],
        &cfg,
    )
    .unwrap();
    assert!(
        plan.artifact_path
            .ends_with("jniLibs/arm64-v8a/libdemo_core.so")
    );
    assert!(plan.toolchain.linker_flags.contains(&"-shared".to_owned()));
    assert!(
        plan.toolchain
            .linker_flags
            .contains(&"-Wl,-z,relro".to_owned())
    );
    assert!(plan.header_contents.contains("prpl_v1_score"));
    assert!(plan.header_contents.contains("prpl_last_error"));
    assert!(plan.modulemap_contents.is_none());
}

#[test]
fn ios_fails_closed_off_macos_and_builds_xcframework_plan_on_macos() {
    let linux_cfg = MobileSdkConfig {
        host_os: "linux".to_owned(),
        ..MobileSdkConfig::default()
    };
    let err = resolve_mobile_toolchain(MobileTarget::IosAarch64Sim, &linux_cfg).unwrap_err();
    assert_eq!(err.code, "IOS_REQUIRES_MACOS_XCODE");
    assert!(err.message.contains("macOS"));

    let ws = TempWorkspace::new("fake-xcode");
    ws.write_file("usr/bin/xcrun", "#!/bin/sh\n");
    let macos_cfg = MobileSdkConfig {
        xcode_developer_dir: Some(ws.path().to_path_buf()),
        ios_min_version: "16.0".to_owned(),
        host_os: "macos".to_owned(),
        ..MobileSdkConfig::default()
    };
    let plan = build_plan(
        MobileTarget::IosAarch64Sim,
        "prpl_core",
        ws.path(),
        &["infer"],
        &macos_cfg,
    )
    .unwrap();
    assert!(plan.artifact_path.ends_with("PrplCore.xcframework"));
    assert!(
        plan.toolchain
            .base_flags
            .contains(&"-mios-simulator-version-min=16.0".to_owned())
    );
    let modulemap = plan.modulemap_contents.as_deref().unwrap();
    assert!(modulemap.contains("framework module PrplCore"));
    assert!(modulemap.contains("prpl_prpl_core.h"));
    let plist = plan.xcframework_plist.as_deref().unwrap();
    assert!(plist.contains("ios-arm64-simulator"));
    assert!(plist.contains("SupportedPlatformVariant"));
}

#[test]
fn header_modulemap_and_plist_helpers_emit_valid_artifacts() {
    let hdr = render_c_header("my-lib", &["eval"]);
    assert!(hdr.contains("#ifndef PRPL_MY_LIB_H"));
    assert!(hdr.contains("prpl_v1_eval"));

    let mm = render_ios_modulemap("PrplCore", "prpl_core.h");
    assert!(mm.contains("umbrella header \"prpl_core.h\""));

    let plist = render_xcframework_info_plist(
        "PrplCore",
        &[
            MobileTarget::AndroidAarch64,
            MobileTarget::IosAarch64,
            MobileTarget::IosAarch64Sim,
        ],
    );
    assert!(plist.contains("ios-arm64</string>"));
    assert!(plist.contains("ios-arm64-simulator</string>"));
    assert!(!plist.contains("android"));
    assert!(plist.ends_with("  </array>\n</dict>\n</plist>\n"));
}

#[test]
fn android_windows_and_macos_host_tags_missing_clang_and_error_display() {
    let ws = TempWorkspace::new("android-hosts");
    ws.write_file(
        "toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android24-clang.cmd",
        "@echo off\n",
    );
    ws.write_file(
        "toolchains/llvm/prebuilt/darwin-x86_64/bin/armv7a-linux-androideabi26-clang",
        "#!/bin/sh\n",
    );
    let win_cfg = MobileSdkConfig {
        android_ndk_home: Some(ws.path().to_path_buf()),
        android_api_level: 24,
        host_os: "windows".to_owned(),
        ..MobileSdkConfig::default()
    };
    let win_tc = resolve_mobile_toolchain(MobileTarget::AndroidAarch64, &win_cfg).unwrap();
    assert!(
        win_tc
            .compiler
            .ends_with("windows-x86_64/bin/aarch64-linux-android24-clang.cmd")
    );

    let mac_cfg = MobileSdkConfig {
        android_ndk_home: Some(ws.path().to_path_buf()),
        android_api_level: 26,
        host_os: "macos".to_owned(),
        ..MobileSdkConfig::default()
    };
    let mac_tc = resolve_mobile_toolchain(MobileTarget::AndroidArmv7, &mac_cfg).unwrap();
    assert!(
        mac_tc
            .compiler
            .ends_with("darwin-x86_64/bin/armv7a-linux-androideabi26-clang")
    );

    let missing_clang_cfg = MobileSdkConfig {
        android_ndk_home: Some(ws.path().to_path_buf()),
        android_api_level: 29,
        host_os: "linux".to_owned(),
        ..MobileSdkConfig::default()
    };
    let err = build_plan(
        MobileTarget::AndroidAarch64,
        "demo",
        ws.path(),
        &[],
        &missing_clang_cfg,
    )
    .unwrap_err();
    assert_eq!(err.code, "MISSING_ANDROID_NDK_CLANG");
    let rendered = err.to_string();
    assert!(rendered.starts_with("[MISSING_ANDROID_NDK_CLANG] (aarch64-linux-android): "));
    assert_eq!(sanitize_lib_name(""), "prpl_core");
    assert_eq!(sanitize_lib_name("a_b-c"), "a_b_c");
}

#[test]
fn ios_device_target_uses_iphoneos_min_flag_and_missing_xcrun_fails_closed() {
    let ws = TempWorkspace::new("ios-device");
    let empty_cfg = MobileSdkConfig {
        xcode_developer_dir: Some(ws.path().to_path_buf()),
        host_os: "macos".to_owned(),
        ..MobileSdkConfig::default()
    };
    let err = resolve_mobile_toolchain(MobileTarget::IosAarch64, &empty_cfg).unwrap_err();
    assert_eq!(err.code, "MISSING_XCODE_XCRUN");

    ws.write_file("usr/bin/xcrun", "#!/bin/sh\n");
    let plan = build_plan_for_paths(
        MobileTarget::IosAarch64,
        Path::new("src/my_app.prpl"),
        ws.path(),
        None,
        &["run"],
        &empty_cfg,
    )
    .unwrap();
    assert_eq!(plan.lib_name, "my_app");
    assert!(
        plan.toolchain
            .base_flags
            .contains(&"-miphoneos-version-min=15.0".to_owned())
    );
    assert!(
        !plan
            .toolchain
            .base_flags
            .iter()
            .any(|f| f.contains("simulator"))
    );
    let plist = plan.xcframework_plist.as_deref().unwrap();
    assert!(plist.contains("ios-arm64</string>"));
    assert!(!plist.contains("SupportedPlatformVariant"));
}

#[cfg(unix)]
fn write_fake_compiler(ws: &TempWorkspace, rel: &str, succeed: bool) {
    let script = if succeed {
        "#!/bin/sh\nout=\"\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"-o\" ]; then\n    shift\n    out=\"$1\"\n  fi\n  shift\ndone\nprintf 'FAKE_BIN' > \"$out\"\n"
    } else {
        "#!/bin/sh\necho 'fake compiler failure' >&2\nexit 1\n"
    };
    let p = ws.write_file(rel, script);
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn execute_mobile_build_android_default_override_and_failure() {
    let ws = TempWorkspace::new("exec-android");
    let clang_rel = "toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang";
    write_fake_compiler(&ws, clang_rel, true);
    let cfg = MobileSdkConfig {
        android_ndk_home: Some(ws.path().to_path_buf()),
        android_api_level: 24,
        host_os: "linux".to_owned(),
        ..MobileSdkConfig::default()
    };
    let out_dir = ws.path().join("dist");
    let plan = build_plan_for_paths(
        MobileTarget::AndroidAarch64,
        Path::new("src/demo.prpl"),
        &out_dir,
        Some(&out_dir.join("libcustom.so")),
        &["eval"],
        &cfg,
    )
    .unwrap();
    assert_eq!(plan.lib_name, "custom");

    let stage = ws.path().join("stage");
    std::fs::create_dir_all(&stage).unwrap();
    let outcome = execute_mobile_build(&plan, "int x = 0;", "/* hdr */", &stage, None).unwrap();
    assert_eq!(outcome.artifact_path, plan.artifact_path);
    assert_eq!(
        std::fs::read_to_string(&outcome.artifact_path).unwrap(),
        "FAKE_BIN"
    );
    assert_eq!(
        std::fs::read_to_string(&outcome.header_path).unwrap(),
        "/* hdr */"
    );

    let custom_out = ws.path().join("override/libalt.so");
    let outcome2 =
        execute_mobile_build(&plan, "int x = 1;", "/* hdr2 */", &stage, Some(&custom_out)).unwrap();
    assert_eq!(outcome2.artifact_path, custom_out);
    assert!(outcome2.header_path.ends_with("override/prpl_custom.h"));
    assert_eq!(
        std::fs::read_to_string(&outcome2.header_path).unwrap(),
        "/* hdr2 */"
    );

    write_fake_compiler(&ws, clang_rel, false);
    let err = execute_mobile_build(&plan, "int x = 2;", "/* hdr3 */", &stage, None).unwrap_err();
    assert!(err.contains("fake compiler failure"));
}

#[cfg(unix)]
#[test]
fn execute_mobile_build_ios_creates_xcframework_bundle_and_propagates_error() {
    let ws = TempWorkspace::new("exec-ios");
    write_fake_compiler(&ws, "usr/bin/xcrun", true);
    let cfg = MobileSdkConfig {
        xcode_developer_dir: Some(ws.path().to_path_buf()),
        ios_min_version: "16.0".to_owned(),
        host_os: "macos".to_owned(),
        ..MobileSdkConfig::default()
    };
    let out_dir = ws.path().join("ios_out");
    let plan = build_plan(
        MobileTarget::IosAarch64Sim,
        "core_mod",
        &out_dir,
        &["step"],
        &cfg,
    )
    .unwrap();
    let stage = ws.path().join("stage_ios");
    std::fs::create_dir_all(&stage).unwrap();

    let custom_fw = ws.path().join("custom/MyKit.xcframework");
    let outcome = execute_mobile_build(
        &plan,
        "int y = 0;",
        "/* ios hdr */",
        &stage,
        Some(&custom_fw),
    )
    .unwrap();
    assert_eq!(outcome.artifact_path, custom_fw);
    assert!(
        outcome
            .header_path
            .ends_with("ios-arm64-simulator/MyKit.framework/Headers/prpl_core_mod.h")
    );
    assert_eq!(
        std::fs::read_to_string(&outcome.header_path).unwrap(),
        "/* ios hdr */"
    );
    let mm = std::fs::read_to_string(
        custom_fw.join("ios-arm64-simulator/MyKit.framework/Modules/module.modulemap"),
    )
    .unwrap();
    assert!(mm.contains("framework module MyKit"));
    let plist = std::fs::read_to_string(custom_fw.join("Info.plist")).unwrap();
    assert!(plist.contains("MyKit.framework"));

    write_fake_compiler(&ws, "usr/bin/xcrun", false);
    let err = execute_mobile_build(&plan, "int y = 1;", "/* ios hdr */", &stage, None).unwrap_err();
    assert!(err.contains("fake compiler failure"));
}
