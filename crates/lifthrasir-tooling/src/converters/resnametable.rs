//! Retail `data/resnametable.txt`: `source#target#` rows that make the client
//! read one resource file in place of another.

use crate::encoding::decode_euckr;
use crate::grf_vfs::AssetRead;
use std::collections::HashMap;

/// The decoded table, or an empty one when the GRFs carry none.
pub(crate) fn read(vfs: &impl AssetRead) -> String {
    vfs.read_asset("data/resnametable.txt")
        .map(|bytes| decode_euckr(&bytes))
        .unwrap_or_default()
}

/// Lowercased source file to the lowercased file it finally reads, for rows
/// whose source ends in `.{extension}`. Chains resolve whatever their row
/// order, and a row is kept only when its final target `exists`.
pub(crate) fn aliases(
    table: &str,
    extension: &str,
    exists: impl Fn(&str) -> bool,
) -> HashMap<String, String> {
    let suffix = format!(".{extension}");
    let mut rows: HashMap<String, String> = HashMap::new();
    for row in table.lines() {
        let mut fields = row.split('#');
        let (Some(src), Some(dst)) = (fields.next(), fields.next()) else {
            continue;
        };
        let (src, dst) = (src.to_ascii_lowercase(), dst.to_ascii_lowercase());
        if dst.is_empty() || !src.ends_with(&suffix) {
            continue;
        }
        rows.entry(src).or_insert(dst);
    }
    rows.keys()
        .filter_map(|src| {
            let target = follow(&rows, src);
            exists(target).then(|| (src.clone(), target.to_string()))
        })
        .collect()
}

/// The last file of `src`'s chain, stopping at a cycle.
fn follow<'a>(rows: &'a HashMap<String, String>, src: &'a str) -> &'a str {
    let mut file = src;
    for _ in 0..rows.len() {
        match rows.get(file) {
            Some(next) if next != file => file = next,
            _ => break,
        }
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chains_resolve_in_any_order_and_missing_targets_drop() {
        let table = "// comment\r\n\
            New_1-1_evt.rsw#new_1-1.rsw#\r\n\
            prontera.rsw#prontera.rsw#\r\n\
            ghost.rsw#missing.rsw#\r\n\
            new_1-1.gat#new_zone01.gat#\r\n\
            new_1-1.rsw#NEW_ZONE01.rsw#\r\n";
        let present = ["new_zone01.rsw", "prontera.rsw"];

        let aliases = aliases(table, "rsw", |file| present.contains(&file));

        assert_eq!(aliases.len(), 3);
        assert_eq!(aliases["new_1-1_evt.rsw"], "new_zone01.rsw");
        assert_eq!(aliases["new_1-1.rsw"], "new_zone01.rsw");
        assert_eq!(aliases["prontera.rsw"], "prontera.rsw");
    }
}
