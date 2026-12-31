//! Integration tests for pluggable Android NDK and iOS Xcode mobile targets (`Task 9.5a`).

use prpl_backend::mobile_targets::{
    MobileSdkConfig, MobileTarget, build_plan, render_c_header, render_ios_modulemap,
    render_xcframework_info_plist, resolve_mobile_toolchain,
};
use prpl_test_support::TempWorkspace;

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
        &[MobileTarget::IosAarch64, MobileTarget::IosAarch64Sim],
    );
    assert!(plist.contains("ios-arm64</string>"));
    assert!(plist.contains("ios-arm64-simulator</string>"));
}
