//! Registry credential boundaries and private download staging.
use std::io::Write as _;
use std::process::{Command, Stdio};
use std::{fs, path::Path};

pub(super) fn loopback_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = authority
        .split_once(':')
        .map_or((authority, None), |(host, port)| (host, Some(port)));
    matches!(host, "127.0.0.1" | "localhost")
        && port.is_none_or(|value| value.parse::<u16>().is_ok_and(|number| number != 0))
}

pub(super) fn stage(
    destination: &Path,
    download: impl FnOnce(&Path) -> crate::PkgResult<()>,
) -> crate::PkgResult<()> {
    let failure =
        |_: std::io::Error| Box::new(prpl_diag::dependencies::cache_directory("pkg.toml", 1));
    let parent = destination.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(failure)?;
    let staging = tempfile::tempdir_in(parent).map_err(failure)?;
    let incoming = staging.path().join("incoming");
    fs::create_dir(&incoming).map_err(failure)?;
    download(&incoming)?;
    let previous = staging.path().join("previous");
    let replace = destination.try_exists().map_err(failure)?;
    if replace {
        fs::rename(destination, &previous).map_err(failure)?;
    }
    if let Err(error) = fs::rename(incoming, destination) {
        if replace && fs::rename(previous, destination).is_err() {
            let _ = staging.keep();
        }
        return Err(failure(error));
    }
    Ok(())
}

pub(super) fn fetch_optional_https_file(
    url: &str,
    reg_name: &str,
    dest: &Path,
    opts: &super::FetchOptions,
) -> crate::PkgResult<bool> {
    let cfg_stdin = super::build_curl_config(url, reg_name, opts)?;
    let proto_arg = if url.starts_with("https://") {
        "=https"
    } else {
        "=https,http"
    };
    let mut curl = Command::new("curl");
    curl.args(["--disable", "--globoff"]);
    if loopback_http(url) {
        curl.args(["--noproxy", "*"]);
    }
    let mut child = curl
        .args([
            "--silent",
            "--fail",
            "--location",
            "--proto",
            proto_arg,
            "--output",
            dest.to_str().unwrap_or(""),
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| {
            Box::new(prpl_diag::dependencies::curl_invocation(
                "pkg.toml", 1, reg_name,
            ))
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(cfg_stdin.as_bytes());
    }
    Ok(child.wait_with_output().is_ok_and(|o| o.status.success()) && dest.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_requires_an_exact_host_and_valid_port() {
        for url in [
            "http://localhost",
            "http://localhost:9000/x",
            "http://127.0.0.1:65535/x",
        ] {
            assert!(loopback_http(url), "{url}");
        }
        for url in [
            "http://localhost.invalid/x",
            "http://127.0.0.10/x",
            "http://localhost@other.invalid",
            "http://127.0.0.1:0",
            "http://localhost:65536",
            "http://localhost:80.invalid",
            "http://localhost:",
            "http://example.invalid/localhost",
        ] {
            assert!(!loopback_http(url), "{url}");
        }
    }

    #[test]
    fn failed_extraction_cannot_replace_the_last_usable_package() {
        let root = tempfile::tempdir().unwrap();
        let package = root.path().join("package");
        let install = |content: &str| {
            stage(&package, |dir| {
                fs::write(dir.join("lib.prpl"), content).unwrap();
                Ok(())
            })
        };
        install("print(1)").unwrap();
        let failed = stage(&package, |dir| {
            let archive = dir.join("broken.tar.gz");
            fs::write(&archive, "invalid").unwrap();
            super::super::extract_registry_tarball("sample", "1.0.0", &archive, dir)
        });
        assert!(failed.is_err());
        assert_eq!(
            fs::read_to_string(package.join("lib.prpl")).unwrap(),
            "print(1)"
        );
        install("print(2)").unwrap();
        assert_eq!(
            fs::read_to_string(package.join("lib.prpl")).unwrap(),
            "print(2)"
        );
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}

#[test]
fn missing_staged_download_restores_the_original_package() {
    let root = tempfile::tempdir().unwrap();
    let package = root.path().join("original");
    fs::create_dir(&package).unwrap();
    fs::write(package.join("saved"), "usable").unwrap();
    let result = stage(&package, |dir| {
        fs::remove_dir(dir).unwrap();
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(package.join("saved")).unwrap(), "usable");
}
