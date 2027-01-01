//! Mutation-killing tests for `prpl-backend` (`fn_cache` and `mobile_targets`).

use prpl_backend::fn_cache::{FnArtifactCache, FnFacetDigest, FnUnitSpec};
use prpl_backend::mobile_targets::{
    MobileBuildPlan, MobileTarget, MobileToolchain, execute_mobile_build,
};
use prpl_test_support::TempWorkspace;
use std::fs;
use std::path::{Path, PathBuf};

const TEST_TARGET_TAG: &str = "x86_64-linux";
const MOCK_COMPILER: &str = "/bin/true";
const MISSING_COMPILER: &str = "/nonexistent/prpl_missing_cc";
const DEMO_LIB_NAME: &str = "demo";
const DEMO_HEADER_FILE: &str = "prpl_demo.h";
const IOS_SLICE_ARM64: &str = "ios-arm64";
const MODULEMAP_FILE: &str = "module.modulemap";
const INFO_PLIST_FILE: &str = "Info.plist";

fn sample_unit(name: &str) -> FnUnitSpec {
    FnUnitSpec {
        name: name.to_owned(),
        facets: FnFacetDigest::from_symbol_facets(
            "ir_1", "abi_1", "eff_1", "sec_1", "res_1", "dbg_1",
        ),
        callees: Vec::new(),
    }
}

fn sample_mobile_plan(target: MobileTarget, compiler: &str, out_dir: &Path) -> MobileBuildPlan {
    let artifact_path = if target.is_android() {
        out_dir.join(format!("lib{DEMO_LIB_NAME}.so"))
    } else {
        out_dir.join("Demo.xcframework")
    };
    MobileBuildPlan {
        target,
        lib_name: DEMO_LIB_NAME.to_owned(),
        artifact_path,
        header_path: out_dir.join(DEMO_HEADER_FILE),
        header_contents: String::new(),
        modulemap_contents: None,
        xcframework_plist: None,
        toolchain: MobileToolchain {
            target,
            compiler: PathBuf::from(compiler),
            base_flags: Vec::new(),
            linker_flags: Vec::new(),
        },
    }
}

#[test]
fn fn_cache_handles_missing_object_and_populates_memory_on_disk_hit() {
    let ws = TempWorkspace::new("backend_fn_cache_hit");
    let dir = ws.path();
    let units = vec![sample_unit("alpha")];

    let mut cache1 = FnArtifactCache::open(dir, TEST_TARGET_TAG).expect("cache1");
    let (arts, stats1) = cache1
        .compile_units_incremental(&units, |_| Ok((b"pir".to_vec(), b"obj".to_vec())))
        .expect("initial compile");
    assert_eq!(stats1.misses, 1);
    let key = arts["alpha"].cache_key.clone();

    // Load from disk into a fresh cache, then remove disk files and verify memory hit.
    let mut cache2 = FnArtifactCache::open(dir, TEST_TARGET_TAG).expect("cache2");
    let (_, stats2) = cache2
        .compile_units_incremental(&units, |_| panic!("must hit disk cache"))
        .expect("disk hit");
    assert_eq!(stats2.hits, 1);
    fs::remove_file(dir.join(format!("{key}.pir"))).expect("remove pir");
    fs::remove_file(dir.join(format!("{key}.o"))).expect("remove obj");
    let (_, stats3) = cache2
        .compile_units_incremental(&units, |_| panic!("must hit memory cache"))
        .expect("memory hit");
    assert_eq!(stats3.hits, 1);

    // Recreate only .pir (missing .o) and verify fresh cache treats it as a miss.
    fs::write(dir.join(format!("{key}.pir")), b"pir").expect("write pir only");
    let mut cache3 = FnArtifactCache::open(dir, TEST_TARGET_TAG).expect("cache3");
    let (_, stats4) = cache3
        .compile_units_incremental(&units, |_| Ok((b"pir2".to_vec(), b"obj2".to_vec())))
        .expect("recompile on missing obj");
    assert_eq!(stats4.misses, 1);
}

#[test]
fn fn_cache_propagates_store_and_object_write_errors() {
    let ws = TempWorkspace::new("backend_fn_cache_err");
    let dir = ws.path();
    let units = vec![sample_unit("beta")];

    // 1. Pre-create the `.o` destination as a directory so `.pir` writes but `.o` fails.
    let mut probe = FnArtifactCache::open(dir, TEST_TARGET_TAG).expect("probe cache");
    let (arts, _) = probe
        .compile_units_incremental(&units, |_| Ok((b"p".to_vec(), b"o".to_vec())))
        .expect("probe compile");
    let key = arts["beta"].cache_key.clone();
    fs::remove_file(dir.join(format!("{key}.pir"))).expect("rm pir");
    fs::remove_file(dir.join(format!("{key}.o"))).expect("rm obj");
    fs::create_dir(dir.join(format!("{key}.o"))).expect("dir at obj path");

    let mut cache_obj_err = FnArtifactCache::open(dir, TEST_TARGET_TAG).expect("cache obj err");
    let err = cache_obj_err
        .compile_units_incremental(&units, |_| Ok((b"p".to_vec(), b"o".to_vec())))
        .expect_err("directory at .o path must fail");
    assert!(!err.is_empty());

    // 2. Replace a child cache directory with a regular file after opening so staging `.pir` fails.
    let sub_cache = dir.join("sub_cache");
    let mut cache_file_err = FnArtifactCache::open(&sub_cache, TEST_TARGET_TAG).expect("open sub");
    fs::remove_dir_all(&sub_cache).expect("rm sub");
    fs::write(&sub_cache, b"not a directory").expect("file at sub_cache");
    let err2 = cache_file_err
        .compile_units_incremental(&units, |_| Ok((b"p".to_vec(), b"o".to_vec())))
        .expect_err("file as cache dir must fail");
    assert!(!err2.is_empty());
}

#[test]
fn mobile_build_propagates_stage_and_android_errors() {
    let ws = TempWorkspace::new("backend_mobile_android");
    let dir = ws.path();
    let file_blocker = ws.write_file("blocker", "x");

    let plan = sample_mobile_plan(MobileTarget::AndroidAarch64, MOCK_COMPILER, dir);
    assert!(execute_mobile_build(&plan, "", "", &file_blocker, None).is_err());

    let bad_override = file_blocker.join(format!("lib{DEMO_LIB_NAME}.so"));
    assert!(execute_mobile_build(&plan, "", "", dir, Some(&bad_override)).is_err());

    let bad_compiler = sample_mobile_plan(MobileTarget::AndroidAarch64, MISSING_COMPILER, dir);
    assert!(execute_mobile_build(&bad_compiler, "", "", dir, None).is_err());

    fs::create_dir(dir.join(DEMO_HEADER_FILE)).expect("dir at header path");
    assert!(execute_mobile_build(&plan, "", "", dir, None).is_err());
}

#[test]
fn mobile_build_propagates_ios_stage_and_metadata_errors() {
    let ws = TempWorkspace::new("backend_mobile_ios");
    let dir = ws.path();
    let file_blocker = ws.write_file("blocker.xcframework", "x");

    let plan = sample_mobile_plan(MobileTarget::IosAarch64, MOCK_COMPILER, dir);
    assert!(execute_mobile_build(&plan, "", "", dir, Some(&file_blocker)).is_err());

    let xcfw = dir.join("Demo.xcframework");
    let fw_dir = xcfw.join(IOS_SLICE_ARM64).join("Demo.framework");
    fs::create_dir_all(&fw_dir).expect("create fw dir");
    fs::write(fw_dir.join("Modules"), b"file").expect("block Modules dir");
    assert!(execute_mobile_build(&plan, "", "", dir, Some(&xcfw)).is_err());
    fs::remove_file(fw_dir.join("Modules")).expect("rm Modules blocker");

    for blocked in [
        fw_dir.join("Headers").join(DEMO_HEADER_FILE),
        fw_dir.join("Modules").join(MODULEMAP_FILE),
        xcfw.join(INFO_PLIST_FILE),
    ] {
        fs::create_dir_all(&blocked).expect("block artifact path");
        assert!(execute_mobile_build(&plan, "", "", dir, Some(&xcfw)).is_err());
        fs::remove_dir(&blocked).expect("unblock artifact path");
    }
}
