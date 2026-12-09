//! Exports the server map cache (rAthena's `map_cache.dat` layout) from the
//! client GRFs, built exactly like rAthena's `mapcache` tool builds it: the map
//! names come from the server's map lists, each name resolves through
//! `resnametable.txt` (so `new_1-1` reads `new_zone01.gat`), and walkable cells
//! below the RSW water level become water cells.

use crate::OperationReport;
use crate::grf_vfs::AssetRead;
use anyhow::Context;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Water level meaning "this map has no water".
const NO_WATER: i32 = 1_000_000;
/// Bytes of the name field in a cache entry header.
const MAP_NAME_LENGTH: usize = 12;
/// Longest map name a map list line yields.
const MAP_NAME_LENGTH_EXT: usize = 15;
const GAT_HEADER: usize = 14;
const GAT_CELL: usize = 20;
const WATER_CELL: u8 = 3;

struct CachedMap {
    xs: i16,
    ys: i16,
    cells: Vec<u8>,
}

/// Writes the map cache for every map named in `map_lists` (rAthena's
/// `db/map_index.txt` format) to `out`. Maps missing from the GRFs are
/// reported and skipped.
pub fn run(
    vfs: &impl AssetRead,
    map_lists: &[PathBuf],
    out: &Path,
) -> anyhow::Result<OperationReport> {
    let aliases = vfs
        .read_asset("data/resnametable.txt")
        .map(|table| parse_resnametable(vfs, &String::from_utf8_lossy(&table)))
        .unwrap_or_default();

    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for list in map_lists {
        let text = std::fs::read_to_string(list)
            .with_context(|| format!("reading map list: {}", list.display()))?;
        names.extend(map_names(&text).filter(|name| seen.insert(name.clone())));
    }

    let mut report = OperationReport::default();
    let mut maps = Vec::with_capacity(names.len());
    for name in names {
        if name.len() > MAP_NAME_LENGTH {
            report.warning(format!(
                "map name '{name}' is longer than {MAP_NAME_LENGTH} bytes; truncated in the cache"
            ));
        }
        match read_map(vfs, &aliases, &name) {
            Some(map) => maps.push((name, map)),
            None => report.warning(format!("map '{name}' not found")),
        }
    }

    std::fs::write(out, encode_cache(&maps)?)
        .with_context(|| format!("writing map cache: {}", out.display()))?;
    report.info(format!("{} maps cached in {}", maps.len(), out.display()));
    report.outputs.push(out.to_path_buf());
    Ok(report)
}

/// Lowercased source file to the file it reads, for `.gat`/`.rsw` rows whose
/// target exists. A target aliased by an earlier row resolves to that row's file.
fn parse_resnametable(vfs: &impl AssetRead, table: &str) -> HashMap<String, String> {
    let mut aliases: HashMap<String, String> = HashMap::new();
    for row in table.lines() {
        let Some((src, rest)) = row.split_once('#') else {
            continue;
        };
        let dst = rest.split('#').next().unwrap_or_default();
        if src.is_empty() || dst.is_empty() || !(dst.contains(".gat") || dst.contains(".rsw")) {
            continue;
        }
        let target = match aliases.get(&dst.to_ascii_lowercase()) {
            Some(target) => target.clone(),
            None if vfs.has_asset(&format!("data/{dst}")) => dst.to_string(),
            None => continue,
        };
        aliases.insert(src.to_ascii_lowercase(), target);
    }
    aliases
}

/// Map names in list order: the first word of each line (or the word after a
/// leading `map:`), skipping `//` lines and dropping a `.gat` extension.
fn map_names(list: &str) -> impl Iterator<Item = String> + '_ {
    list.lines()
        .filter(|line| !line.starts_with("//"))
        .filter_map(|line| {
            let mut words = line
                .split_whitespace()
                .map(|word| word.chars().take(MAP_NAME_LENGTH_EXT).collect::<String>());
            let mut name = words.next()?;
            if name == "map:" {
                name = words.next()?;
            }
            if let Some(dot) = name.rfind('.')
                && &name[dot..] == ".gat"
            {
                name.truncate(dot);
            }
            Some(name)
        })
}

fn read_map(
    vfs: &impl AssetRead,
    aliases: &HashMap<String, String>,
    name: &str,
) -> Option<CachedMap> {
    let resolve = |file: String| {
        let file = aliases
            .get(&file.to_ascii_lowercase())
            .cloned()
            .unwrap_or(file);
        format!("data/{file}")
    };
    let gat = vfs.read_asset(&resolve(format!("{name}.gat")))?;
    let water = vfs
        .read_asset(&resolve(format!("{name}.rsw")))
        .map_or(NO_WATER, |rsw| water_level(&rsw));

    let xs = u32::from_le_bytes(gat.get(6..10)?.try_into().ok()?) as i16;
    let ys = u32::from_le_bytes(gat.get(10..14)?.try_into().ok()?) as i16;
    if xs <= 0 || ys <= 0 {
        return None;
    }
    let len = xs as usize * ys as usize * GAT_CELL;
    let cells = gat
        .get(GAT_HEADER..GAT_HEADER + len)?
        .as_chunks::<GAT_CELL>()
        .0
        .iter()
        .map(|cell| {
            let height = f32::from_le_bytes(cell[0..4].try_into().unwrap());
            let cell_type = u32::from_le_bytes(cell[16..20].try_into().unwrap());
            if cell_type == 0 && water != NO_WATER && height > water as f32 {
                WATER_CELL
            } else {
                cell_type as u8
            }
        })
        .collect();
    Some(CachedMap { xs, ys, cells })
}

/// RSW water level, truncated to an integer. Only versions 1.4 to 2.5 are
/// read; any other version (2.6+ keeps water in the GND) counts as no water.
fn water_level(rsw: &[u8]) -> i32 {
    if rsw.len() < 6 || &rsw[0..4] != b"GRSW" {
        return NO_WATER;
    }
    let version = u16::from(rsw[4]) << 8 | u16::from(rsw[5]);
    let offset = match version {
        0x205 => 171,
        0x202..=0x204 => 167,
        0x104..=0x201 => 166,
        _ => return NO_WATER,
    };
    rsw.get(offset..offset + 4).map_or(NO_WATER, |level| {
        f32::from_le_bytes(level.try_into().unwrap()) as i32
    })
}

fn encode_cache(maps: &[(String, CachedMap)]) -> anyhow::Result<Vec<u8>> {
    let mut body = Vec::new();
    for (name, map) in maps {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&map.cells)?;
        let zipped = encoder.finish()?;

        let mut name_field = [0u8; MAP_NAME_LENGTH];
        let name = &name.as_bytes()[..name.len().min(MAP_NAME_LENGTH)];
        name_field[..name.len()].copy_from_slice(name);
        body.extend_from_slice(&name_field);
        body.extend_from_slice(&map.xs.to_le_bytes());
        body.extend_from_slice(&map.ys.to_le_bytes());
        body.extend_from_slice(&i32::try_from(zipped.len())?.to_le_bytes());
        body.extend_from_slice(&zipped);
    }

    let mut cache = Vec::with_capacity(8 + body.len());
    cache.extend_from_slice(&u32::try_from(8 + body.len())?.to_le_bytes());
    cache.extend_from_slice(&u16::try_from(maps.len())?.to_le_bytes());
    cache.extend_from_slice(&[0, 0]);
    cache.extend_from_slice(&body);
    Ok(cache)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::converters::model::fixtures::FakeVfs;
    use flate2::read::ZlibDecoder;
    use std::io::Read;

    fn gat(xs: u32, ys: u32, cells: &[(f32, u32)]) -> Vec<u8> {
        let mut bytes = b"GRAT\x01\x02".to_vec();
        bytes.extend_from_slice(&xs.to_le_bytes());
        bytes.extend_from_slice(&ys.to_le_bytes());
        for (height, cell_type) in cells {
            for _ in 0..4 {
                bytes.extend_from_slice(&height.to_le_bytes());
            }
            bytes.extend_from_slice(&cell_type.to_le_bytes());
        }
        bytes
    }

    fn rsw(major: u8, minor: u8, level: f32) -> Vec<u8> {
        let mut bytes = vec![0u8; 200];
        bytes[0..4].copy_from_slice(b"GRSW");
        bytes[4] = major;
        bytes[5] = minor;
        let offset = match (major, minor) {
            (2, 5) => 171,
            (2, 2..=4) => 167,
            _ => 166,
        };
        bytes[offset..offset + 4].copy_from_slice(&level.to_le_bytes());
        bytes
    }

    #[test]
    fn map_list_lines_yield_names_like_the_reference() {
        let list =
            "// comment\nprontera 1\n  izlude\nmap: alberta\nmorocc.gat\nevt.gat.bak\n\n// x\n";
        assert_eq!(
            map_names(list).collect::<Vec<_>>(),
            ["prontera", "izlude", "alberta", "morocc", "evt.gat.bak"]
        );
    }

    #[test]
    fn aliased_maps_read_their_target_and_mark_water_cells() {
        let vfs = FakeVfs::with(&[
            (
                "data/resnametable.txt",
                b"new_1-1.gat#new_zone01.gat#\r\nnew_1-1.rsw#new_zone01.rsw#\r\nghost.gat#missing.gat#\r\n".to_vec(),
            ),
            ("data/new_zone01.gat", gat(2, 2, &[(0.5, 0), (2.9, 0), (2.9, 1), (-3.0, 0)])),
            ("data/new_zone01.rsw", rsw(2, 1, 2.7)),
            ("data/ghost.gat", gat(1, 1, &[(0.0, 5)])),
        ]);
        let table = String::from_utf8(vfs.read_asset("data/resnametable.txt").unwrap()).unwrap();
        let aliases = parse_resnametable(&vfs, &table);

        let map = read_map(&vfs, &aliases, "new_1-1").expect("alias resolves");
        // Water level 2.7 truncates to 2: only walkable cells strictly above it flood.
        assert_eq!(
            (map.xs, map.ys, map.cells),
            (2, 2, vec![0, WATER_CELL, 1, 0])
        );

        // A row whose target is missing leaves the source file in place.
        assert_eq!(read_map(&vfs, &aliases, "ghost").unwrap().cells, vec![5]);
    }

    #[test]
    fn water_level_reads_only_supported_rsw_versions() {
        assert_eq!(water_level(&rsw(1, 4, 3.5)), 3);
        assert_eq!(water_level(&rsw(2, 2, -1.5)), -1);
        assert_eq!(water_level(&rsw(2, 5, 7.0)), 7);
        assert_eq!(water_level(&rsw(2, 6, 7.0)), NO_WATER);
        assert_eq!(water_level(&rsw(1, 3, 7.0)), NO_WATER);
    }

    #[test]
    fn cache_layout_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("map_index.txt");
        std::fs::write(&list, "prontera\nmissing\nprontera\n").unwrap();
        let out = dir.path().join("map_cache.dat");
        let vfs = FakeVfs::with(&[("data/prontera.gat", gat(1, 2, &[(0.0, 0), (0.0, 0x101)]))]);

        let report = run(&vfs, &[list], &out).unwrap();
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.message == "map 'missing' not found")
        );

        let cache = std::fs::read(&out).unwrap();
        assert_eq!(
            u32::from_le_bytes(cache[0..4].try_into().unwrap()) as usize,
            cache.len()
        );
        assert_eq!(u16::from_le_bytes(cache[4..6].try_into().unwrap()), 1);
        assert_eq!(&cache[8..20], b"prontera\0\0\0\0");
        assert_eq!(&cache[20..24], &[1, 0, 2, 0]);
        let len = i32::from_le_bytes(cache[24..28].try_into().unwrap()) as usize;
        let mut cells = Vec::new();
        ZlibDecoder::new(&cache[28..28 + len])
            .read_to_end(&mut cells)
            .unwrap();
        assert_eq!(cells, [0, 1]);
    }
}
