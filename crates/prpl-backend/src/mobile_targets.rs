//! Pluggable mobile `--target` support for Android NDK and iOS Xcode (`Task 9.5a`).
//!
//! Resolves host Android NDK `clang` (producing JNI-ready `lib<name>.so` + C header)
//! and host Xcode `xcrun` (producing `PrplCore.xcframework` + `module.modulemap`)
//! without bundling external SDK toolchains, failing closed with actionable diagnostics
//! when the required host SDK is absent.

use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};

/// Supported mobile cross-compilation target triples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MobileTarget {
    /// 64-bit ARM Android (`aarch64-linux-android`).
    AndroidAarch64,
    /// 32-bit ARM Android (`armv7-linux-androideabi`).
    AndroidArmv7,
    /// 64-bit x86 Android emulator (`x86_64-linux-android`).
    AndroidX86_64,
    /// 64-bit ARM iOS device (`aarch64-apple-ios`).
    IosAarch64,
    /// 64-bit ARM iOS Simulator (`aarch64-apple-ios-sim`).
    IosAarch64Sim,
    /// 64-bit x86 iOS Simulator (`x86_64-apple-ios`).
    IosX86_64Sim,
}

impl MobileTarget {
    /// All supported mobile targets in canonical order.
    pub const ALL: [Self; 6] = [
        Self::AndroidAarch64,
        Self::AndroidArmv7,
        Self::AndroidX86_64,
        Self::IosAarch64,
        Self::IosAarch64Sim,
        Self::IosX86_64Sim,
    ];

    /// Parse a target triple string into a [`MobileTarget`].
    pub fn parse(triple: &str) -> Option<Self> {
        match triple.trim() {
            "aarch64-linux-android" => Some(Self::AndroidAarch64),
            "armv7-linux-androideabi" | "armv7a-linux-androideabi" => Some(Self::AndroidArmv7),
            "x86_64-linux-android" => Some(Self::AndroidX86_64),
            "aarch64-apple-ios" => Some(Self::IosAarch64),
            "aarch64-apple-ios-sim" => Some(Self::IosAarch64Sim),
            "x86_64-apple-ios" | "x86_64-apple-ios-sim" => Some(Self::IosX86_64Sim),
            _ => None,
        }
    }

    /// Canonical LLVM/Clang target triple.
    pub const fn triple(self) -> &'static str {
        match self {
            Self::AndroidAarch64 => "aarch64-linux-android",
            Self::AndroidArmv7 => "armv7-linux-androideabi",
            Self::AndroidX86_64 => "x86_64-linux-android",
            Self::IosAarch64 => "aarch64-apple-ios",
            Self::IosAarch64Sim => "aarch64-apple-ios-sim",
            Self::IosX86_64Sim => "x86_64-apple-ios",
        }
    }

    /// True if this target is an Android NDK target.
    pub const fn is_android(self) -> bool {
        matches!(
            self,
            Self::AndroidAarch64 | Self::AndroidArmv7 | Self::AndroidX86_64
        )
    }

    /// True if this target is an Apple iOS target.
    pub const fn is_ios(self) -> bool {
        matches!(
            self,
            Self::IosAarch64 | Self::IosAarch64Sim | Self::IosX86_64Sim
        )
    }

    /// Android ABI directory name (`arm64-v8a` / `armeabi-v7a` / `x86_64`) or `None` for iOS.
    pub const fn android_abi(self) -> Option<&'static str> {
        match self {
            Self::AndroidAarch64 => Some("arm64-v8a"),
            Self::AndroidArmv7 => Some("armeabi-v7a"),
            Self::AndroidX86_64 => Some("x86_64"),
            Self::IosAarch64 | Self::IosAarch64Sim | Self::IosX86_64Sim => None,
        }
    }

    /// Android NDK prebuilt clang triple prefix.
    const fn ndk_clang_prefix(self) -> &'static str {
        match self {
            Self::AndroidArmv7 => "armv7a-linux-androideabi",
            _ => self.triple(),
        }
    }

    /// Apple Xcode SDK identifier (`iphoneos` / `iphonesimulator`) or `None` for Android.
    pub const fn apple_sdk(self) -> Option<&'static str> {
        match self {
            Self::IosAarch64 => Some("iphoneos"),
            Self::IosAarch64Sim | Self::IosX86_64Sim => Some("iphonesimulator"),
            Self::AndroidAarch64 | Self::AndroidArmv7 | Self::AndroidX86_64 => None,
        }
    }

    /// Apple Clang `-arch` slice architecture (`arm64` / `x86_64`).
    const fn apple_arch(self) -> &'static str {
        match self {
            Self::IosX86_64Sim => "x86_64",
            _ => "arm64",
        }
    }

    /// Apple `XCFramework` slice library identifier.
    const fn ios_slice_id(self) -> &'static str {
        match self {
            Self::IosAarch64 => "ios-arm64",
            Self::IosAarch64Sim => "ios-arm64-simulator",
            Self::IosX86_64Sim => "ios-x86_64-simulator",
            Self::AndroidAarch64 | Self::AndroidArmv7 | Self::AndroidX86_64 => "",
        }
    }
}

/// External SDK configuration supplied by host environment or explicit overrides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobileSdkConfig {
    /// Path to host Android NDK root (`ANDROID_NDK_HOME` or `ANDROID_NDK_ROOT`).
    pub android_ndk_home: Option<PathBuf>,
    /// Minimum Android API level (defaults to `24` for 64-bit JNI).
    pub android_api_level: u32,
    /// Host Xcode `DEVELOPER_DIR` override or `xcrun` directory.
    pub xcode_developer_dir: Option<PathBuf>,
    /// Minimum iOS deployment target (defaults to `"15.0"`).
    pub ios_min_version: String,
    /// Host OS tag (`"linux"`, `"macos"`, `"windows"`).
    pub host_os: String,
}

impl Default for MobileSdkConfig {
    fn default() -> Self {
        Self {
            android_ndk_home: None,
            android_api_level: 24,
            xcode_developer_dir: None,
            ios_min_version: "15.0".to_owned(),
            host_os: std::env::consts::OS.to_owned(),
        }
    }
}

const ANDROID_NDK_HOME_ENV: &str = "ANDROID_NDK_HOME";
const ANDROID_NDK_ROOT_ENV: &str = "ANDROID_NDK_ROOT";
const DEVELOPER_DIR_ENV: &str = "DEVELOPER_DIR";

impl MobileSdkConfig {
    /// Populate SDK paths from host environment variables (`ANDROID_NDK_HOME`,
    /// `ANDROID_NDK_ROOT`, `DEVELOPER_DIR`).
    pub fn from_env() -> Self {
        let ndk = std::env::var_os(ANDROID_NDK_HOME_ENV)
            .or_else(|| std::env::var_os(ANDROID_NDK_ROOT_ENV))
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let xcode = std::env::var_os(DEVELOPER_DIR_ENV)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        Self {
            android_ndk_home: ndk,
            xcode_developer_dir: xcode,
            ..Self::default()
        }
    }
}

/// Fail-closed diagnostic error returned when a required host mobile SDK is missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobileSdkError {
    /// Target triple requested by the user.
    pub target: MobileTarget,
    /// Short machine-readable error code (e.g. `"MISSING_ANDROID_NDK"`).
    pub code: &'static str,
    /// Plain-English explanation and remediation steps.
    pub message: String,
}

impl fmt::Display for MobileSdkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}] ({}): {}",
            self.code,
            self.target.triple(),
            self.message
        )
    }
}

impl std::error::Error for MobileSdkError {}

/// Resolved host mobile compiler and linker driver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobileToolchain {
    /// Target triple.
    pub target: MobileTarget,
    /// Path to host compiler executable (`<triple><api>-clang` or `xcrun`).
    pub compiler: PathBuf,
    /// Base flags passed before source files.
    pub base_flags: Vec<String>,
    /// Hardening and ABI linker flags.
    pub linker_flags: Vec<String>,
}

/// Complete deterministic build plan for a mobile shared library or `XCFramework`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobileBuildPlan {
    /// Target triple.
    pub target: MobileTarget,
    /// Sanitized library identifier.
    pub lib_name: String,
    /// Resolved host toolchain.
    pub toolchain: MobileToolchain,
    /// Primary binary artifact path (`lib<name>.so` or `PrplCore.xcframework`).
    pub artifact_path: PathBuf,
    /// Generated C header path (`prpl_<name>.h`).
    pub header_path: PathBuf,
    /// Generated C header contents.
    pub header_contents: String,
    /// Optional iOS `module.modulemap` contents.
    pub modulemap_contents: Option<String>,
    /// Optional iOS `Info.plist` contents for `XCFramework`.
    pub xcframework_plist: Option<String>,
}

/// Resolve the host Android NDK or Xcode toolchain for `target`.
///
/// Fails closed with an actionable [`MobileSdkError`] if the required external SDK
/// is not installed or does not contain the expected host binary.
pub fn resolve_mobile_toolchain(
    target: MobileTarget,
    cfg: &MobileSdkConfig,
) -> Result<MobileToolchain, MobileSdkError> {
    if target.is_android() {
        return resolve_android_toolchain(target, cfg);
    }
    resolve_ios_toolchain(target, cfg)
}

fn resolve_android_toolchain(
    target: MobileTarget,
    cfg: &MobileSdkConfig,
) -> Result<MobileToolchain, MobileSdkError> {
    let Some(ndk_home) = &cfg.android_ndk_home else {
        return Err(MobileSdkError {
            target,
            code: "MISSING_ANDROID_NDK",
            message: "Android NDK not found. Install Android NDK r26+ and set ANDROID_NDK_HOME or ANDROID_NDK_ROOT.".to_owned(),
        });
    };
    let host_tag = match cfg.host_os.as_str() {
        "macos" => "darwin-x86_64",
        "windows" => "windows-x86_64",
        _ => "linux-x86_64",
    };
    let ext = if cfg.host_os == "windows" { ".cmd" } else { "" };
    let clang_name = format!(
        "{}{}-clang{ext}",
        target.ndk_clang_prefix(),
        cfg.android_api_level
    );
    let compiler = ndk_home
        .join("toolchains")
        .join("llvm")
        .join("prebuilt")
        .join(host_tag)
        .join("bin")
        .join(&clang_name);
    if !compiler.is_file() {
        return Err(MobileSdkError {
            target,
            code: "MISSING_ANDROID_NDK_CLANG",
            message: format!(
                "Expected Android NDK compiler `{}` under ANDROID_NDK_HOME=`{}`.",
                compiler.display(),
                ndk_home.display()
            ),
        });
    }
    Ok(MobileToolchain {
        target,
        compiler,
        base_flags: vec![
            "-std=c11".to_owned(),
            "-O2".to_owned(),
            "-fPIC".to_owned(),
            "-fstack-protector-strong".to_owned(),
            "-D_FORTIFY_SOURCE=2".to_owned(),
            "-ftrivial-auto-var-init=zero".to_owned(),
            "-DPRPL_SHARED_ABI=1".to_owned(),
        ],
        linker_flags: vec![
            "-shared".to_owned(),
            "-Wl,-z,relro".to_owned(),
            "-Wl,-z,now".to_owned(),
            "-Wl,-z,noexecstack".to_owned(),
            "-llog".to_owned(),
            "-lm".to_owned(),
        ],
    })
}

fn resolve_ios_toolchain(
    target: MobileTarget,
    cfg: &MobileSdkConfig,
) -> Result<MobileToolchain, MobileSdkError> {
    if cfg.host_os != "macos" {
        return Err(MobileSdkError {
            target,
            code: "IOS_REQUIRES_MACOS_XCODE",
            message: format!(
                "Building iOS target `{}` requires a macOS host with Xcode Command Line Tools (`xcrun`); current host OS is `{}`.",
                target.triple(),
                cfg.host_os
            ),
        });
    }
    let xcrun = cfg
        .xcode_developer_dir
        .as_ref()
        .map(|d| d.join("usr").join("bin").join("xcrun"))
        .filter(|p| p.is_file())
        .or_else(|| {
            let sys = PathBuf::from("/usr/bin/xcrun");
            sys.is_file().then_some(sys)
        });
    let Some(compiler) = xcrun else {
        return Err(MobileSdkError {
            target,
            code: "MISSING_XCODE_XCRUN",
            message: "Xcode `xcrun` not found. Install Xcode and run `xcode-select --install` or set DEVELOPER_DIR.".to_owned(),
        });
    };
    let sdk = target.apple_sdk().unwrap_or("iphoneos");
    let min_flag = if matches!(
        target,
        MobileTarget::IosAarch64Sim | MobileTarget::IosX86_64Sim
    ) {
        format!("-mios-simulator-version-min={}", cfg.ios_min_version)
    } else {
        format!("-miphoneos-version-min={}", cfg.ios_min_version)
    };
    Ok(MobileToolchain {
        target,
        compiler,
        base_flags: vec![
            "--sdk".to_owned(),
            sdk.to_owned(),
            "clang".to_owned(),
            "-std=c11".to_owned(),
            "-O2".to_owned(),
            "-arch".to_owned(),
            target.apple_arch().to_owned(),
            min_flag,
            "-fPIC".to_owned(),
            "-fstack-protector-strong".to_owned(),
            "-ftrivial-auto-var-init=zero".to_owned(),
            "-DPRPL_SHARED_ABI=1".to_owned(),
        ],
        linker_flags: vec![
            "-dynamiclib".to_owned(),
            "-install_name".to_owned(),
            "@rpath/PrplCore.framework/PrplCore".to_owned(),
            "-lm".to_owned(),
        ],
    })
}

/// Sanitize a library name into an ASCII identifier safe for C headers and sonames.
pub fn sanitize_lib_name(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "prpl_core".to_owned()
    } else {
        clean
    }
}

/// Render a JNI-ready / C11 FFI header declaring exported PRPL ABI entry points.
pub fn render_c_header(lib_name: &str, exports: &[&str]) -> String {
    let safe = sanitize_lib_name(lib_name);
    let guard = format!("PRPL_{}_H", safe.to_ascii_uppercase());
    let mut out = String::new();
    let _ = writeln!(out, "#ifndef {guard}");
    let _ = writeln!(out, "#define {guard}");
    let _ = writeln!(out, "#include <stddef.h>");
    let _ = writeln!(out, "#include <stdint.h>");
    let _ = writeln!(out, "#ifdef __cplusplus");
    let _ = writeln!(out, "extern \"C\" {{");
    let _ = writeln!(out, "#endif");
    let _ = writeln!(out, "int32_t prpl_last_error(void);");
    for sym in exports {
        let sym_clean = sanitize_lib_name(sym);
        let _ = writeln!(
            out,
            "int32_t prpl_v1_{sym_clean}(const void* in_ptr, size_t in_len, void* out_ptr, size_t out_cap);"
        );
    }
    let _ = writeln!(out, "#ifdef __cplusplus");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out, "#endif");
    let _ = writeln!(out, "#endif /* {guard} */");
    out
}

/// Render a Clang/Swift `module.modulemap` for an iOS `PrplCore.xcframework`.
pub fn render_ios_modulemap(framework_name: &str, header_name: &str) -> String {
    format!(
        "framework module {framework_name} {{\n  umbrella header \"{header_name}\"\n  export *\n  module * {{ export * }}\n}}\n"
    )
}

/// Render an Apple `XCFramework` `Info.plist` describing the packaged iOS slices.
pub fn render_xcframework_info_plist(framework_name: &str, slices: &[MobileTarget]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
           <key>CFBundlePackageType</key>\n\
           <string>XFWK</string>\n\
           <key>XCFrameworkFormatVersion</key>\n\
           <string>1.0</string>\n\
           <key>AvailableLibraries</key>\n\
           <array>\n",
    );
    for slice in slices {
        let (lib_id, arch, variant) = match slice {
            MobileTarget::IosAarch64 => ("ios-arm64", "arm64", None),
            MobileTarget::IosAarch64Sim => ("ios-arm64-simulator", "arm64", Some("simulator")),
            MobileTarget::IosX86_64Sim => ("ios-x86_64-simulator", "x86_64", Some("simulator")),
            MobileTarget::AndroidAarch64
            | MobileTarget::AndroidArmv7
            | MobileTarget::AndroidX86_64 => continue,
        };
        let _ = writeln!(out, "    <dict>");
        let _ = writeln!(
            out,
            "      <key>LibraryIdentifier</key><string>{lib_id}</string>"
        );
        let _ = writeln!(
            out,
            "      <key>LibraryPath</key><string>{framework_name}.framework</string>"
        );
        let _ = writeln!(
            out,
            "      <key>SupportedArchitectures</key><array><string>{arch}</string></array>"
        );
        let _ = writeln!(
            out,
            "      <key>SupportedPlatform</key><string>ios</string>"
        );
        if let Some(v) = variant {
            let _ = writeln!(
                out,
                "      <key>SupportedPlatformVariant</key><string>{v}</string>"
            );
        }
        let _ = writeln!(out, "    </dict>");
    }
    out.push_str("  </array>\n</dict>\n</plist>\n");
    out
}

/// Assemble a complete [`MobileBuildPlan`] for `target`, failing closed if the host SDK is absent.
pub fn build_plan(
    target: MobileTarget,
    lib_name: &str,
    out_dir: &Path,
    exports: &[&str],
    cfg: &MobileSdkConfig,
) -> Result<MobileBuildPlan, MobileSdkError> {
    let toolchain = resolve_mobile_toolchain(target, cfg)?;
    let safe = sanitize_lib_name(lib_name);
    let header_name = format!("prpl_{safe}.h");
    let header_path = out_dir.join(&header_name);
    let header_contents = render_c_header(&safe, exports);

    let (artifact_path, modulemap_contents, xcframework_plist) = if target.is_android() {
        let abi = target.android_abi().unwrap_or("arm64-v8a");
        (
            out_dir
                .join("jniLibs")
                .join(abi)
                .join(format!("lib{safe}.so")),
            None,
            None,
        )
    } else {
        (
            out_dir.join("PrplCore.xcframework"),
            Some(render_ios_modulemap("PrplCore", &header_name)),
            Some(render_xcframework_info_plist("PrplCore", &[target])),
        )
    };

    Ok(MobileBuildPlan {
        target,
        lib_name: safe,
        toolchain,
        artifact_path,
        header_path,
        header_contents,
        modulemap_contents,
        xcframework_plist,
    })
}

/// Derive library name and output directory from source/override paths, then assemble a [`MobileBuildPlan`].
pub fn build_plan_for_paths(
    target: MobileTarget,
    src_path: &Path,
    work_dir: &Path,
    out_path: Option<&Path>,
    exports: &[&str],
    cfg: &MobileSdkConfig,
) -> Result<MobileBuildPlan, MobileSdkError> {
    let raw_stem = out_path
        .and_then(Path::file_stem)
        .or_else(|| src_path.file_stem())
        .and_then(|s| s.to_str())
        .unwrap_or("prpl_core");
    let lib_name = raw_stem.strip_prefix("lib").unwrap_or(raw_stem);
    let out_dir = out_path
        .and_then(Path::parent)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(work_dir);
    build_plan(target, lib_name, out_dir, exports, cfg)
}

/// Output paths produced by executing a [`MobileBuildPlan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobileBuildOutcome {
    /// Final `.so` shared library or `.xcframework` bundle path.
    pub artifact_path: PathBuf,
    /// Final generated C header path.
    pub header_path: PathBuf,
}

fn write_stage_file(path: &Path, content: &str) -> std::io::Result<()> {
    std::fs::write(path, content)
}

fn create_stage_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

/// Execute a validated [`MobileBuildPlan`] against generated C11 shared-ABI source and header.
pub fn execute_mobile_build(
    plan: &MobileBuildPlan,
    c_src: &str,
    header_src: &str,
    stage_dir: &Path,
    artifact_override: Option<&Path>,
) -> Result<MobileBuildOutcome, String> {
    let c_file = stage_dir.join(format!("{}.c", plan.lib_name));
    write_stage_file(&c_file, c_src).map_err(|e| e.to_string())?;
    if plan.target.is_android() {
        return execute_android_build(plan, &c_file, header_src, artifact_override);
    }
    execute_ios_build(plan, &c_file, header_src, artifact_override)
}

fn execute_android_build(
    plan: &MobileBuildPlan,
    c_file: &Path,
    header_src: &str,
    artifact_override: Option<&Path>,
) -> Result<MobileBuildOutcome, String> {
    let artifact_path =
        artifact_override.map_or_else(|| plan.artifact_path.clone(), Path::to_path_buf);
    let header_path = artifact_override.map_or_else(
        || plan.header_path.clone(),
        |out| out.with_file_name(format!("prpl_{}.h", plan.lib_name)),
    );
    if let Some(parent) = artifact_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        create_stage_dir(parent).map_err(|e| e.to_string())?;
    }
    run_mobile_compiler(&plan.toolchain, c_file, &artifact_path)?;
    write_stage_file(&header_path, header_src).map_err(|e| e.to_string())?;
    Ok(MobileBuildOutcome {
        artifact_path,
        header_path,
    })
}

fn execute_ios_build(
    plan: &MobileBuildPlan,
    c_file: &Path,
    header_src: &str,
    artifact_override: Option<&Path>,
) -> Result<MobileBuildOutcome, String> {
    let xcframework =
        artifact_override.map_or_else(|| plan.artifact_path.clone(), Path::to_path_buf);
    let framework_name = xcframework
        .file_stem()
        .and_then(|s| s.to_str())
        .map(sanitize_lib_name)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "PrplCore".to_owned());
    let fw_dir = xcframework
        .join(plan.target.ios_slice_id())
        .join(format!("{framework_name}.framework"));
    let headers_dir = fw_dir.join("Headers");
    let modules_dir = fw_dir.join("Modules");
    create_stage_dir(&headers_dir).map_err(|e| e.to_string())?;
    create_stage_dir(&modules_dir).map_err(|e| e.to_string())?;
    let binary_path = fw_dir.join(&framework_name);
    run_mobile_compiler(&plan.toolchain, c_file, &binary_path)?;
    let header_name = format!("prpl_{}.h", plan.lib_name);
    let header_path = headers_dir.join(&header_name);
    write_stage_file(&header_path, header_src).map_err(|e| e.to_string())?;
    let modulemap = render_ios_modulemap(&framework_name, &header_name);
    write_stage_file(&modules_dir.join("module.modulemap"), &modulemap)
        .map_err(|e| e.to_string())?;
    let plist = render_xcframework_info_plist(&framework_name, &[plan.target]);
    write_stage_file(&xcframework.join("Info.plist"), &plist).map_err(|e| e.to_string())?;
    Ok(MobileBuildOutcome {
        artifact_path: xcframework,
        header_path,
    })
}

fn run_mobile_compiler(
    toolchain: &MobileToolchain,
    c_file: &Path,
    output_path: &Path,
) -> Result<(), String> {
    let out = std::process::Command::new(&toolchain.compiler)
        .args(&toolchain.base_flags)
        .arg(c_file)
        .arg("-o")
        .arg(output_path)
        .args(&toolchain.linker_flags)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(stderr.trim().to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_armv7_and_x86_64_ios_triples() {
        assert_eq!(
            MobileTarget::parse("armv7-linux-androideabi"),
            Some(MobileTarget::AndroidArmv7)
        );
        assert_eq!(
            MobileTarget::AndroidArmv7.android_abi(),
            Some("armeabi-v7a")
        );
        assert_eq!(
            MobileTarget::parse("x86_64-apple-ios"),
            Some(MobileTarget::IosX86_64Sim)
        );
        assert_eq!(
            MobileTarget::IosX86_64Sim.apple_sdk(),
            Some("iphonesimulator")
        );
        let plist = render_xcframework_info_plist("PrplCore", &[MobileTarget::IosX86_64Sim]);
        assert!(
            plist.contains("ios-x86_64-simulator") && plist.contains("<string>x86_64</string>")
        );
    }
}
