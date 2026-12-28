//! Offline content conversion, independent of Bevy and client policy.

mod config;
pub mod converters;
mod decompile;
pub mod distribution;
mod encoding;
mod grf_vfs;
mod lua;
mod pack_inputs;
mod report;
pub use pack_inputs::collect_entries;
pub use report::{
    BatchFailure, Diagnostic, DiagnosticLevel, OperationReport, PackInputs, Progress,
};

pub use config::LoaderConfig;
pub use converters::model::corpus::{CorpusReport, PreflightReport};
pub use grf_vfs::{AssetRead, GrfVfs};
use std::path::{Path, PathBuf};

pub fn convert_catalogs(
    only: Option<&str>,
    source: &GrfVfs,
    out: &Path,
) -> anyhow::Result<OperationReport> {
    converters::run(only, source, out)
}

pub fn convert_map(
    source: &GrfVfs,
    map_name: &str,
    out_dir: &Path,
    models_dir: &Path,
    ground_dir: &Path,
    force_models: bool,
) -> anyhow::Result<OperationReport> {
    converters::map::run(
        source,
        map_name,
        out_dir,
        models_dir,
        ground_dir,
        force_models,
    )
}

pub fn convert_maps(
    source: &GrfVfs,
    out_dir: &Path,
    models_dir: &Path,
    ground_dir: &Path,
    force_models: bool,
) -> anyhow::Result<OperationReport> {
    convert_maps_with_progress(
        source,
        out_dir,
        models_dir,
        ground_dir,
        force_models,
        &|_| {},
    )
}

/// Map conversion that hands each finished map to `progress` as it lands, so a
/// host can draw a bar and print the map's lines without waiting for the batch.
/// The callback runs on the converting worker thread and must stay cheap.
pub fn convert_maps_with_progress(
    source: &GrfVfs,
    out_dir: &Path,
    models_dir: &Path,
    ground_dir: &Path,
    force_models: bool,
    progress: &(dyn Fn(Progress<'_>) + Sync),
) -> anyhow::Result<OperationReport> {
    converters::maps::run(
        source,
        out_dir,
        models_dir,
        ground_dir,
        force_models,
        progress,
    )
}

pub fn convert_props(
    source: &GrfVfs,
    models_dir: &Path,
    models: &[String],
    force: bool,
) -> anyhow::Result<OperationReport> {
    converters::props::run(source, models_dir, models, force)
}

pub fn convert_gr2(
    source: &GrfVfs,
    out: &Path,
    selected: Option<&str>,
) -> anyhow::Result<OperationReport> {
    converters::gr2::run(source, out, selected)
}

/// Writes the server map cache (rAthena `map_cache.dat` layout) for the maps
/// named in `map_lists`.
pub fn export_mapcache(
    source: &GrfVfs,
    map_lists: &[PathBuf],
    out: &Path,
) -> anyhow::Result<OperationReport> {
    converters::mapcache::run(source, map_lists, out)
}

pub fn extract_corpus(source: &GrfVfs, extracted_root: &Path) -> anyhow::Result<usize> {
    converters::model::corpus::extract(source, extracted_root)
}

pub fn write_preflight(
    source: &GrfVfs,
    output: &Path,
    extracted_root: &Path,
) -> anyhow::Result<PreflightReport> {
    converters::model::corpus::write_preflight(source, output, extracted_root)
}

pub fn convert_corpus(
    source: &GrfVfs,
    extracted_root: &Path,
    output_root: &Path,
    report_path: &Path,
    force: bool,
) -> anyhow::Result<CorpusReport> {
    converters::model::corpus::convert_corpus(
        source,
        extracted_root,
        output_root,
        report_path,
        force,
    )
}
