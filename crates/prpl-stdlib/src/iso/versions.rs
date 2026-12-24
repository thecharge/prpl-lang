//! Strict semantic versions with unbounded numeric components and explicit precedence.
use prpl_diag::native::INVALID_SEMVER;
use std::cmp::Ordering;

/// Keep numeric components as decimal text to avoid truncating long identifiers.
#[derive(Debug, PartialEq, Eq)]
pub struct Version<'a> {
    /// Major number.
    pub major: &'a str,
    /// Minor number.
    pub minor: &'a str,
    /// Patch number.
    pub patch: &'a str,
    /// Dot-separated prerelease identifiers.
    pub prerelease: Option<&'a str>,
    /// Build metadata has no effect on ordering.
    pub build: Option<&'a str>,
}

fn valid_identifiers(s: &str, prerelease: bool) -> bool {
    s.split('.').all(|id| {
        !id.is_empty()
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !(prerelease && id.len() > 1 && id.starts_with('0') && numeric(id))
    })
}

fn numeric(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_digit())
}

/// Parse a complete version including both optional suffixes.
pub fn parse(raw: &str) -> Result<Version<'_>, &'static str> {
    let source = raw.trim_matches([' ', '\t', '\n', '\r']);
    if !source.is_ascii() || source.contains(['\x0b', '\x0c']) {
        return Err(INVALID_SEMVER);
    }
    super::semver(source)?;
    let (version, build) = super::parts::split_optional(source, '+');
    let (core, prerelease) = super::parts::split_optional(version, '-');
    if build.is_some_and(|s| !valid_identifiers(s, false))
        || prerelease.is_some_and(|s| !valid_identifiers(s, true))
    {
        return Err(INVALID_SEMVER);
    }
    let (major, tail) = core.split_once('.').ok_or(INVALID_SEMVER)?;
    let (minor, patch) = tail.split_once('.').ok_or(INVALID_SEMVER)?;
    if !numeric(major) || !numeric(patch) {
        return Err(INVALID_SEMVER);
    }
    Ok(Version {
        major,
        minor,
        patch,
        prerelease,
        build,
    })
}

fn compare_identifier(a: &str, b: &str) -> Ordering {
    match (numeric(a), numeric(b)) {
        (true, true) => a.len().cmp(&b.len()).then_with(|| a.cmp(b)),
        (false, true) => Ordering::Greater,
        (true, false) => Ordering::Less,
        (false, false) => a.cmp(b),
    }
}

fn compare_pre(a: Option<&str>, b: Option<&str>) -> Ordering {
    let (Some(a), Some(b)) = (a, b) else {
        return b.is_some().cmp(&a.is_some());
    };
    for (left, right) in a.split('.').zip(b.split('.')) {
        let cmp = compare_identifier(left, right);
        if cmp != Ordering::Equal {
            return cmp;
        }
    }
    a.len().cmp(&b.len())
}

/// Compare by precedence, ignoring build metadata.
pub fn compare(left: &str, right: &str) -> Result<Ordering, &'static str> {
    let a = parse(left)?;
    let b = parse(right)?;
    Ok(compare_identifier(a.major, b.major)
        .then_with(|| compare_identifier(a.minor, b.minor))
        .then_with(|| compare_identifier(a.patch, b.patch))
        .then_with(|| compare_pre(a.prerelease, b.prerelease)))
}
