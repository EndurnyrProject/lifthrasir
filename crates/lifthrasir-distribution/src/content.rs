//! Logical paths and identities shared by publishers and readers.

use crate::DistributionError;

/// Normalize the relative file portion of a `ro://` path, without its label.
pub fn normalize(path: &str) -> Result<String, DistributionError> {
    let normalized = path.replace('\\', "/").to_lowercase();
    if normalized.contains(['\0', ':'])
        || normalized
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."))
        || normalized == ".lifthrasir"
        || normalized.starts_with(".lifthrasir/")
    {
        return Err(DistributionError::InvalidPath(path.to_owned()));
    }
    Ok(normalized)
}

/// BLAKE3 of the decoded file, independent of path and transport representation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentId(pub [u8; 32]);

/// Identify one asset after decompression.
pub fn identify(bytes: &[u8]) -> ContentId {
    ContentId(*blake3::hash(bytes).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_bytes_same_id() {
        let aliases = [("old", b"abc"), ("renamed", b"abc")];
        let ids = aliases.map(|(_, bytes)| identify(bytes));
        assert_eq!(ids[0], ids[1]);
        assert_ne!(ids[0], identify(b"abd"));
        assert_eq!(
            blake3::Hash::from(ids[0].0).to_hex().as_str(),
            "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
        );
    }

    #[test]
    fn path_matches_pak() {
        let asset = "Data\\MÖDEL/Étage.GLB";
        assert_eq!(
            normalize(asset).unwrap(),
            lifthrasir_pak::normalize_path(asset)
        );
        for path in [
            "",
            "/a",
            "\\a",
            "C:\\a",
            "a//b",
            "a/",
            "a/./b",
            "a\\..\\b",
            "a\0b",
            ".Lifthrasir",
            ".lifthrasir/manifest.toml",
        ] {
            assert!(normalize(path).is_err(), "accepted {path:?}");
        }
    }
}
