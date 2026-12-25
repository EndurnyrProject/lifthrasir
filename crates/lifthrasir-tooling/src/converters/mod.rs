use crate::OperationReport;
pub mod accessory;
pub mod gltf_out;
pub mod gr2;
pub mod item;
pub mod job;
pub mod ktx2_out;
pub mod map;
pub mod mapcache;
pub mod maps;
pub mod model;
pub mod pet;
pub mod props;
pub mod quest;
pub mod random_option;
pub(crate) mod resnametable;
pub mod skill;
pub mod status_icon;
pub mod weapon;

use crate::grf_vfs::GrfVfs;
use anyhow::Context;
use std::path::Path;

/// English item/job names live in the on-disk SystemEN translation project
/// (zackdreaver/llchrisll), not the GRF. These are plaintext Lua, so no
/// decompile step is needed.
const SYSTEM_EN_DIR: &str = "assets/SystemEN";

pub(crate) fn read_system_en(rel: &str) -> anyhow::Result<Vec<u8>> {
    let path = Path::new(SYSTEM_EN_DIR).join(rel);
    std::fs::read(&path).with_context(|| format!("reading SystemEN file: {}", path.display()))
}

type ConverterFn = fn(&GrfVfs, &Path) -> anyhow::Result<OperationReport>;

const CONVERTERS: &[(&str, ConverterFn)] = &[
    ("job", job::run),
    ("item", item::run),
    ("quests", quest::run),
    ("pet", pet::run),
    ("random_option", random_option::run),
    ("skill", skill::run),
    ("accessory", accessory::run),
    ("weapon", weapon::run),
    ("status_icon", status_icon::run),
];

pub fn run(only: Option<&str>, vfs: &GrfVfs, out: &Path) -> anyhow::Result<OperationReport> {
    if let Some(name) = only
        && !CONVERTERS.iter().any(|(n, _)| *n == name)
    {
        anyhow::bail!("unknown converter: {name}");
    }
    let mut report = OperationReport::default();
    let mut failures = Vec::new();
    for (name, f) in CONVERTERS {
        if only.is_some_and(|selected| selected != *name) {
            continue;
        }
        if !report.include(
            f(vfs, out).with_context(|| format!("catalog '{name}'")),
            &mut failures,
        ) {
            return report.finish(failures);
        }
    }
    report.finish(failures)
}
