//! Head sprite and hair palette discovery for local scans and offline publication.

/// Published catalog of head sprite paths, relative to `ro://`.
pub const HAIR_PATHS: &str = "ron/hair_paths.ron";

pub const HEAD_DIR: &str = "data/sprite/인간족/머리통/";
const PALETTE_PREFIX: &str = "data/palette/머리/머리";

fn sex_named(name: &str) -> Option<&str> {
    matches!(name, "남" | "여").then_some(name)
}

/// `data/sprite/인간족/머리통/남/7_남.spr` is style 7 for a male.
pub fn head_sprite(path: &str) -> Option<(u16, &str)> {
    let (folder, file) = path.strip_prefix(HEAD_DIR)?.split_once('/')?;
    let (style, sex) = file.strip_suffix(".spr")?.split_once('_')?;
    if folder != sex {
        return None;
    }
    Some((style.parse().ok()?, sex_named(sex)?))
}

/// `data/palette/머리/머리7_남_3.pal` is colour 3 of style 7 for a male.
pub fn hair_palette(path: &str) -> Option<(u16, &str, u16)> {
    let name = path.strip_prefix(PALETTE_PREFIX)?.strip_suffix(".pal")?;
    let mut parts = name.split('_');
    let style = parts.next()?.parse().ok()?;
    let sex = sex_named(parts.next()?)?;
    let color = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some((style, sex, color))
}

/// Select and sort only the paths needed to build the character creation catalog.
pub fn hair_paths(paths: &[String]) -> Vec<String> {
    let mut files: Vec<_> = paths
        .iter()
        .filter(|path| head_sprite(path).is_some() || hair_palette(path).is_some())
        .cloned()
        .collect();
    files.sort_unstable();
    files.dedup();
    files
}
