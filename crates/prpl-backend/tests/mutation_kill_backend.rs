//! Mutation-killing tests for `prpl-backend` (`fn_cache` and `mobile_targets`).

use prpl_backend::fn_cache::{FnArtifactCache, FnFacetDigest, FnUnitSpec};
use prpl_backend::mobile_targets::{
    MobileBuildPlan, MobileTarget, MobileToolchain, execute_mobile_build,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn fresh_temp_dir(label: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "prpl_backend_mut_{label}_{}_{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn sample_unit(name: &str) -> FnUnitSpec {
    FnUnitSpec {
        name: name.to_owned(),
        facets: FnFacetDigest {
            ir_digest: "ir_1".to_owned(),
            abi_digest: "abi_1".to_owned(),
            effects_digest: "eff_1".to_owned(),
            security_digest: "sec_1".to_owned(),
            resource_digest: "res_1".to_owned(),
            debug_digest: "dbg_1".to_owned(),
        },
        callees: Vec::new(),
    }
}

fn sample_mobile_plan(target: MobileTarget, compiler: &str, out_dir: &Path) -> MobileBuildPlan {
    let lib_name = "demo".to_owned();
    let artifact_path = if target.is_android() {
        out_dir.join("libdemo.so")
    } else {
        out_dir.join("Demo.xcframework")
    };
    let header_path = out_dir.join("prpl_demo.h");
    MobileBuildPlan {
        target,
        lib_name,
        artifact_path,
        header_path,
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
    let dir = fresh_temp_dir("fn_cache_hit");
    let units = vec![sample_unit("alpha")];

    let mut cache1 = FnArtifactCache::open(&dir, "x86_64-linux").expect("cache1");
    let (arts, stats1) = cache1
        .compile_units_incremental(&units, |_| Ok((b"pir".to_vec(), b"obj".to_vec())))
        .expect("initial compile");
    assert_eq!(stats1.misses, 1);
    let key = arts["alpha"].cache_key.clone();

    // Load from disk into a fresh cache, then remove disk files and verify memory hit.
    let mut cache2 = FnArtifactCache::open(&dir, "x86_64-linux").expect("cache2");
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
    let mut cache3 = FnArtifactCache::open(&dir, "x86_64-linux").expect("cache3");
    let (_, stats4) = cache3
        .compile_units_incremental(&units, |_| Ok((b"pir2".to_vec(), b"obj2".to_vec())))
        .expect("recompile on missing obj");
    assert_eq!(stats4.misses, 1);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fn_cache_propagates_store_and_object_write_errors() {
    let dir = fresh_temp_dir("fn_cache_err");
    let units = vec![sample_unit("beta")];

    // 1. Pre-create the `.o` destination as a directory so `.pir` writes but `.o` fails.
    let mut probe = FnArtifactCache::open(&dir, "x86_64-linux").expect("probe cache");
    let (arts, _) = probe
        .compile_units_incremental(&units, |_| Ok((b"p".to_vec(), b"o".to_vec())))
        .expect("probe compile");
    let key = arts["beta"].cache_key.clone();
    fs::remove_file(dir.join(format!("{key}.pir"))).expect("rm pir");
    fs::remove_file(dir.join(format!("{key}.o"))).expect("rm obj");
    fs::create_dir(dir.join(format!("{key}.o"))).expect("dir at obj path");

    let mut cache_obj_err = FnArtifactCache::open(&dir, "x86_64-linux").expect("cache obj err");
    let err = cache_obj_err
        .compile_units_incremental(&units, |_| Ok((b"p".to_vec(), b"o".to_vec())))
        .expect_err("directory at .o path must fail");
    assert!(!err.is_empty());

    // 2. Replace cache_dir with a regular file after opening so staging `.pir` fails.
    let dir2 = fresh_temp_dir("fn_cache_err2");
    let mut cache_file_err = FnArtifactCache::open(&dir2, "x86_64-linux").expect("open dir2");
    fs::remove_dir_all(&dir2).expect("rm dir2");
    fs::write(&dir2, b"not a directory").expect("file at cache dir2");
    let err2 = cache_file_err
        .compile_units_incremental(&units, |_| Ok((b"p".to_vec(), b"o".to_vec())))
        .expect_err("file as cache dir must fail");
    assert!(!err2.is_empty());

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_file(&dir2);
}

#[test]
fn mobile_build_propagates_stage_and_android_errors() {
    let dir = fresh_temp_dir("mobile_android");
    let file_blocker = dir.join("blocker");
    fs::write(&file_blocker, b"x").expect("write blocker");

    let plan = sample_mobile_plan(MobileTarget::AndroidAarch64, "/bin/true", &dir);
    assert!(execute_mobile_build(&plan, "", "", &file_blocker, None).is_err());

    let bad_override = file_blocker.join("libdemo.so");
    assert!(execute_mobile_build(&plan, "", "", &dir, Some(&bad_override)).is_err());

    let bad_compiler = sample_mobile_plan(
        MobileTarget::AndroidAarch64,
        "/nonexistent/prpl_missing_cc",
        &dir,
    );
    assert!(execute_mobile_build(&bad_compiler, "", "", &dir, None).is_err());

    let hdr_dir = dir.join("prpl_demo.h");
    fs::create_dir(&hdr_dir).expect("dir at header path");
    assert!(execute_mobile_build(&plan, "", "", &dir, None).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mobile_build_propagates_ios_stage_and_metadata_errors() {
    let dir = fresh_temp_dir("mobile_ios");
    let file_blocker = dir.join("blocker.xcframework");
    fs::write(&file_blocker, b"x").expect("write blocker");

    let plan = sample_mobile_plan(MobileTarget::IosAarch64, "/bin/true", &dir);
    assert!(execute_mobile_build(&plan, "", "", &dir, Some(&file_blocker)).is_err());

    let xcfw = dir.join("Demo.xcframework");
    let fw_dir = xcfw.join("ios-arm64").join("Demo.framework");
    fs::create_dir_all(&fw_dir).expect("create fw dir");
    fs::write(fw_dir.join("Modules"), b"file").expect("block Modules dir");
    assert!(execute_mobile_build(&plan, "", "", &dir, Some(&xcfw)).is_err());
    fs::remove_file(fw_dir.join("Modules")).expect("rm Modules blocker");

    // Block header write by making Headers/prpl_demo.h a directory.
    fs::create_dir_all(fw_dir.join("Headers").join("prpl_demo.h")).expect("block header");
    assert!(execute_mobile_build(&plan, "", "", &dir, Some(&xcfw)).is_err());
    fs::remove_dir(fw_dir.join("Headers").join("prpl_demo.h")).expect("unblock header");

    // Block modulemap write by making Modules/module.modulemap a directory.
    fs::create_dir_all(fw_dir.join("Modules").join("module.modulemap")).expect("block map");
    assert!(execute_mobile_build(&plan, "", "", &dir, Some(&xcfw)).is_err());
    fs::remove_dir(fw_dir.join("Modules").join("module.modulemap")).expect("unblock map");

    // Block Info.plist write by making Info.plist a directory.
    fs::create_dir_all(xcfw.join("Info.plist")).expect("block plist");
    assert!(execute_mobile_build(&plan, "", "", &dir, Some(&xcfw)).is_err());

    let _ = fs::remove_dir_all(&dir);
}
