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

fn read_record(path: &Path, key: &str, uid: u32) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.uid() != uid || meta.mode() & 0o077 != 0 || meta.len() != 128 {
        return None;
    }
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

fn cached(dir: &Path, image: &Path, measure: impl FnOnce() -> String) -> io::Result<String> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let uid = fs::metadata("/proc/self")?.uid();
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Ok(measure());
    }
    let key = image_key(image)?;
    let path = dir.join(format!("{key}.image"));
    if let Some(digest) = read_record(&path, &key, uid) {
        return Ok(digest);
    }
    let digest = measure();
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(receipt(&key, &digest).as_bytes())?;
    file.persist(path)?;
    Ok(digest)
}

#[cfg(test)]
mod tests {
    use super::*;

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
