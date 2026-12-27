//! Reuse a measured executable digest only inside the user's private native cache.
//! Linux keeps the running image pinned and denies writes while it executes.
//! Proof queries and profiling still measure the running image independently.
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::Path;
use std::sync::OnceLock;

pub(super) fn digest() -> &'static str {
    static DIGEST: OnceLock<String> = OnceLock::new();
    DIGEST.get_or_init(|| {
        let measure = || prpl_query::current_exe_sha256().to_owned();
        let Some(dir) = super::cache_dir() else {
            return measure();
        };
        cached(&dir, Path::new("/proc/self/exe"), measure).unwrap_or_else(|_| measure())
    })
}

fn image_key(image: &Path) -> io::Result<String> {
    let meta = image.metadata()?;
    measured_key(image, &meta)
}

fn measured_key(image: &Path, meta: &fs::Metadata) -> io::Result<String> {
    let mut hash = Sha256::new();
    hash.update(b"prpl-running-image-v1");
    hash.update(image.canonicalize()?.as_os_str().as_encoded_bytes());
    for x in [meta.dev(), meta.ino(), meta.len()] {
        hash.update(x.to_le_bytes());
    }
    for x in [
        meta.ctime(),
        meta.ctime_nsec(),
        meta.mtime(),
        meta.mtime_nsec(),
    ] {
        hash.update(x.to_le_bytes());
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn receipt(key: &str, digest: &str) -> String {
    let checksum = Sha256::new()
        .chain_update(key)
        .chain_update(digest)
        .finalize();
    format!("{digest}{checksum:x}")
}

fn owner_only(meta: &fs::Metadata, uid: u32) -> bool {
    if meta.mode() & 0o077 != 0 {
        return false;
    }
    meta.uid() == uid
}

fn private_record(meta: &fs::Metadata, uid: u32) -> bool {
    meta.is_file() && owner_only(meta, uid) && meta.len() == 128
}

fn private_directory(meta: &fs::Metadata, uid: u32) -> bool {
    meta.is_dir() && owner_only(meta, uid)
}

fn read_record(path: &Path, key: &str, uid: u32) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !private_record(&meta, uid) {
        return None;
    }
    read_receipt(path, key)
}

fn read_receipt(path: &Path, key: &str) -> Option<String> {
    let mut data = String::new();
    fs::File::open(path)
        .ok()?
        .take(129)
        .read_to_string(&mut data)
        .ok()?;
    let digest = data.get(..64)?;
    (digest.bytes().all(|b| b.is_ascii_hexdigit()) && data == receipt(key, digest))
        .then(|| digest.to_owned())
}

fn cache_owner(dir: &Path, process: &Path) -> io::Result<Option<u32>> {
    let uid = fs::metadata(process)?.uid();
    let meta = fs::symlink_metadata(dir)?;
    Ok(private_directory(&meta, uid).then_some(uid))
}

fn publish(mut file: tempfile::NamedTempFile, path: &Path, record: &str) -> io::Result<()> {
    file.write_all(record.as_bytes())?;
    file.persist(path)?;
    Ok(())
}

fn cached(dir: &Path, image: &Path, measure: impl FnOnce() -> String) -> io::Result<String> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let Some(uid) = cache_owner(dir, Path::new("/proc/self"))? else {
        return Ok(measure());
    };
    let key = image_key(image)?;
    let path = dir.join(format!("{key}.image"));
    if let Some(digest) = read_record(&path, &key, uid) {
        return Ok(digest);
    }
    let digest = measure();
    let file = tempfile::NamedTempFile::new_in(dir)?;
    publish(file, &path, &receipt(&key, &digest))?;
    Ok(digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disappearing_inputs_are_misses_and_never_panics() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let image = temp.path().join("cli");
        let dir = temp.path().join("cas");
        let process = Path::new("/proc/self");
        fs::write(&image, "release")?;
        let meta = image.metadata()?;
        fs::remove_file(&image)?;
        assert!(measured_key(&image, &meta).is_err());
        assert_eq!(read_receipt(&image, "missing"), None);
        assert!(cache_owner(temp.path(), &image).is_err());
        assert!(cache_owner(&dir, process).is_err());
        fs::write(&image, "next release")?;
        // Recursive creation accepts an empty path, but the owner lookup must fail.
        let unavailable = cached(Path::new(""), &image, || unreachable!());
        assert_eq!(unavailable.unwrap_err().kind(), io::ErrorKind::NotFound);
        let interrupted = cached(&dir, &image, || {
            fs::remove_dir(&dir).unwrap();
            "a".repeat(64)
        });
        assert_eq!(interrupted.unwrap_err().kind(), io::ErrorKind::NotFound);
        let digest = "b".repeat(64);
        assert_eq!(cached(&dir, &image, || digest.clone())?, digest);
        assert_eq!(cached(&dir, &image, || unreachable!())?, digest);
        Ok(())
    }

    #[test]
    fn failed_receipt_write_preserves_the_previous_measurement() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let target = temp.path().join("key.image");
        let previous = receipt("key", &"1".repeat(64));
        let next = receipt("key", &"2".repeat(64));
        fs::write(&target, &previous)?;
        let path = tempfile::NamedTempFile::new_in(temp.path())?.into_temp_path();
        let read_only = tempfile::NamedTempFile::from_parts(fs::File::open(&path)?, path);
        assert!(publish(read_only, &target, &next).is_err());
        assert_eq!(fs::read_to_string(&target)?, previous);
        publish(
            tempfile::NamedTempFile::new_in(temp.path())?,
            &target,
            &next,
        )?;
        assert_eq!(fs::read_to_string(&target)?, next);
        Ok(())
    }

    #[test]
    fn verify_cache_metadata_before_opening_a_record() -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("cli.image");
        fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700))?;
        let dir = temp.path().metadata()?;
        let uid = dir.uid();
        assert!(private_directory(&dir, uid));
        assert!(!private_directory(&dir, uid.wrapping_add(1)));
        assert!(!private_record(&dir, uid));
        fs::write(&path, "a".repeat(128))?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        let meta = path.metadata()?;
        assert!(!private_directory(&meta, uid));
        assert!(private_record(&meta, uid));
        assert!(!private_record(&meta, uid.wrapping_add(1)));
        fs::write(&path, "a".repeat(127))?;
        assert!(!private_record(&path.metadata()?, uid));
        Ok(())
    }

    #[test]
    fn image_identity_binds_path_and_stat_even_across_hard_links() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let image = temp.path().join("cli");
        assert_eq!(
            image_key(&image).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        fs::write(&image, b"release")?;
        let link = temp.path().join("second");
        fs::hard_link(&image, &link)?;
        let meta = fs::metadata(&image)?;
        let expected = Sha256::new()
            .chain_update(b"prpl-running-image-v1")
            .chain_update(image.canonicalize()?.as_os_str().as_encoded_bytes())
            .chain_update(meta.dev().to_le_bytes())
            .chain_update(meta.ino().to_le_bytes())
            .chain_update(7u64.to_le_bytes())
            .chain_update(meta.ctime().to_le_bytes())
            .chain_update(meta.ctime_nsec().to_le_bytes())
            .chain_update(meta.mtime().to_le_bytes())
            .chain_update(meta.mtime_nsec().to_le_bytes())
            .finalize();
        assert_eq!(image_key(&image)?, format!("{expected:x}"));
        assert_ne!(image_key(&image)?, image_key(&link)?);
        Ok(())
    }

    #[test]
    fn records_require_a_private_owner_and_a_complete_hex_digest() -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("entry");
        let digest = "f".repeat(64);
        let valid = receipt("key", &digest);
        fs::write(&path, &valid)?;
        let uid = fs::metadata(&path)?.uid();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        assert_eq!(read_record(&path, "key", uid), Some(digest.clone()));
        assert_eq!(read_record(&path, "key", uid.wrapping_add(1)), None);
        assert_eq!(read_record(&path, "other", uid), None);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640))?;
        assert_eq!(read_record(&path, "key", uid), None);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        for invalid in [
            vec![255; 128],
            b"short".to_vec(),
            receipt("key", &format!("z{}", "f".repeat(63))).into_bytes(),
            format!("{}é{}", "f".repeat(63), "1".repeat(63)).into_bytes(),
        ] {
            fs::write(&path, invalid)?;
            assert_eq!(read_record(&path, "key", uid), None);
        }
        fs::write(&path, valid)?;
        assert_eq!(read_record(&path, "key", uid), Some(digest));
        Ok(())
    }

    #[test]
    fn unusable_cache_preserves_files_and_retries_measurement() -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir()?;
        let image = temp.path().join("cli");
        let dir = temp.path().join("cas");
        let measure = || "1".repeat(64);
        fs::write(&image, b"release")?;
        assert!(cached(&image, &image, measure).is_err());
        assert_eq!(fs::read(&image)?, b"release");
        assert!(cached(&dir, &temp.path().join("missing"), measure).is_err());
        let target = dir.join(format!("{}.image", image_key(&image)?));
        fs::create_dir(&target)?;
        assert!(cached(&dir, &image, measure).is_err());
        assert!(target.is_dir());
        fs::remove_dir(&target)?;
        assert_eq!(cached(&dir, &image, measure)?, measure());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o750))?;
        assert_eq!(cached(&dir, &image, || "2".repeat(64))?, "2".repeat(64));
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        assert_eq!(cached(&dir, &image, || unreachable!())?, measure());
        Ok(())
    }

    #[test]
    fn unchanged_image_hits_edit_and_corruption_remeasure() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("cas");
        let image = temp.path().join("cli");
        let measure = || format!("{:x}", Sha256::digest(fs::read(&image).unwrap()));
        fs::write(&image, b"alpha1")?;
        let first = cached(&dir, &image, measure)?;
        assert_eq!(cached(&dir, &image, || unreachable!())?, first);
        let path = dir.join(format!("{}.image", image_key(&image)?));
        fs::write(&path, "0".repeat(128))?;
        assert_eq!(cached(&dir, &image, measure)?, first);
        assert_eq!(cached(&dir, &image, || unreachable!())?, first);
        fs::write(&image, b"alpha2")?;
        let changed = cached(&dir, &image, measure)?;
        assert_ne!(changed, first);
        assert_eq!(changed, measure());
        Ok(())
    }

    #[test]
    fn linked_cache_directory_is_ignored() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("cas");
        let alias = temp.path().join("link");
        let image = temp.path().join("cli");
        fs::write(&image, b"alpha")?;
        cached(&dir, &image, || "1".repeat(64))?;
        std::os::unix::fs::symlink(&dir, &alias)?;
        assert_eq!(cached(&alias, &image, || "2".repeat(64))?, "2".repeat(64));
        Ok(())
    }
}
