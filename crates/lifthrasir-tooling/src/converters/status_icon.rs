use crate::OperationReport;
use crate::decompile::decompile;
use crate::encoding::decode_euckr;
use crate::grf_vfs::{AssetRead, GrfVfs};
use crate::lua;
use anyhow::Context;
use lifthrasir_data::{StatusIconData, StatusIconEntry};
use std::path::Path;

mod bundled;

const EFSTIDS_PATH: &str = "data/luafiles514/lua files/stateicon/efstids.lub";
const IMGINFO_PATH: &str = "data/luafiles514/lua files/stateicon/stateiconimginfo.lub";
const INFO_PATH: &str = "data/luafiles514/lua files/stateicon/stateiconinfo.lub";

/// EFST names referenced by the img/info tables that are absent from `EFST_IDs`
/// resolve to this sentinel via a metatable, so a missing name never crashes the
/// `[EFST_IDs.MISSING] = ...` assignment. Sentinel entries are dropped by `efst_id`.
const UNKNOWN_EFST_SENTINEL: i64 = -999_999;

const LUA_BYTECODE_MAGIC: &[u8] = b"\x1bLua";

/// Archive directory of the status textures.
const TEXTURE_DIR: &str = "data/texture/effect";

/// HUD textures the GRF ships without a `StateIconImgList` entry. 69 is only the
/// fallback for a performance whose skill icon is unknown; its texture is the
/// retail "Bard Song" tile.
const UNLISTED_ARCHIVE_ICONS: &[(u32, &str)] = &[
    (69, "바드노래.tga"),
    (87, "steelbody.tga"),
    (485, "aspdcash.tga"),
    (486, "add_atk_potion.tga"),
    (487, "add_matk_potion.tga"),
    (488, "hp_increase_potion.tga"),
    (489, "sp_increase_potion.tga"),
];

/// English labels for statuses missing a name in `stateiconinfo.lub`.
const NAME_FALLBACKS: &[(u32, &str)] = &[
    (40, "Poison Bottle"),
    (41, "Speed Potion"),
    (44, "Venom Splasher"),
    (45, "Ankle Snare"),
    (47, "No Action"),
    (60, "Devotion"),
    (63, "Magic Rod"),
    (69, "Performing"),
    (85, "Blade Stop"),
    (95, "Stop"),
    (107, "Berserk"),
    (109, "Gospel"),
    (119, "Chase Walk"),
    (126, "Mind Breaker"),
    (127, "Memorize"),
    (128, "Wall of Fog"),
    (129, "Spider Web"),
    (131, "Secondary Weapon Property"),
    (133, "Running"),
    (153, "Kaite"),
    (154, "Eswoo"),
    (159, "Esma Ready"),
    (165, "Warmth"),
    (184, "Clairvoyance"),
    (187, "Gravitational Field"),
    (189, "Longing for Freedom"),
    (190, "Hermode's Rod"),
    (199, "Charming Wink"),
    (211, "Watery Evasion"),
    (247, "Flee Food"),
    (248, "Hit Food"),
    (249, "Critical Food"),
    (289, "Movement Speed Boost"),
    (298, "Mental Potion"),
    (305, "Spark Candy"),
    (313, "Party Flee"),
    (388, "STR Scroll"),
    (389, "INT Scroll"),
    (395, "Raid"),
    (479, "Banana Bomb: Forced Sit"),
    (485, "Boost500"),
    (486, "Full Swing K"),
    (487, "Mana Plus"),
    (488, "Stamina Up M"),
    (489, "Falmons F"),
    (632, "Eden Cast Speed Food"),
    (633, "Eden Attack Speed Food"),
    (673, "Cart"),
    (1034, "Ultimate Cook"),
    (1064, "Infinity Drink"),
    (1114, "Blade Stop Ready"),
];

pub fn run(vfs: &GrfVfs, out: &Path) -> anyhow::Result<OperationReport> {
    let lua = lua::new_vm_unbounded().map_err(lua_err)?;

    lua::exec_chunk(&lua, &read_grf_lub(vfs, EFSTIDS_PATH)?).map_err(lua_err)?;
    install_efst_fallback(&lua)?;
    lua::exec_chunk(&lua, &read_grf_lub(vfs, IMGINFO_PATH)?).map_err(lua_err)?;
    lua::exec_chunk(&lua, &read_state_icon_info(vfs)?).map_err(lua_err)?;

    let mut data = extract_status_icons(&lua)?;
    apply_unlisted_archive_icons(&mut data, |path| vfs.has_asset(path));
    apply_bundled_icons(&mut data);

    let ron = ron::ser::to_string_pretty(&data, ron::ser::PrettyConfig::default())?;
    std::fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    let dest = out.join("status_icons.ron");
    std::fs::write(&dest, ron).with_context(|| format!("writing {}", dest.display()))?;

    let mut report = OperationReport {
        outputs: vec![dest],
        ..Default::default()
    };
    report.info(format!("status_icons.ron: {} icons", data.icons.len()));
    Ok(report)
}

fn lua_err(e: mlua::Error) -> anyhow::Error {
    anyhow::anyhow!("{e}")
}

fn read_grf_lub(vfs: &GrfVfs, path: &str) -> anyhow::Result<Vec<u8>> {
    let bytes = vfs
        .read(path)
        .with_context(|| format!("status icon lub not found in GRFs: {path}"))?;
    decompile(&bytes).with_context(|| format!("decompiling {path}"))
}

/// The English display names live in the en.grf plaintext copy of
/// `stateiconinfo.lub` (the data.grf copy is Korean bytecode). The GRF layer
/// serves en.grf first, so `vfs.read` returns the plaintext copy; guard against a
/// GRF ordering that yields bytecode by decompiling only when it is bytecode.
fn read_state_icon_info(vfs: &GrfVfs) -> anyhow::Result<Vec<u8>> {
    let bytes = vfs
        .read(INFO_PATH)
        .with_context(|| format!("status icon info not found in GRFs: {INFO_PATH}"))?;
    if bytes.starts_with(LUA_BYTECODE_MAGIC) {
        return decompile(&bytes).with_context(|| format!("decompiling {INFO_PATH}"));
    }
    Ok(bytes)
}

fn install_efst_fallback(lua: &mlua::Lua) -> anyhow::Result<()> {
    lua.load(format!(
        r#"
        setmetatable(EFST_IDs, {{
            __index = function(t, k)
                return {UNKNOWN_EFST_SENTINEL}
            end
        }})
        "#
    ))
    .exec()
    .map_err(lua_err)
}

fn extract_status_icons(lua: &mlua::Lua) -> anyhow::Result<StatusIconData> {
    let mut images = collect_images(lua)?;
    let names = collect_names(lua)?;

    let mut data = StatusIconData::default();
    for (id, name) in names {
        let image = images.remove(&id).unwrap_or_default();
        if name.is_empty() && image.is_empty() {
            continue;
        }
        data.icons.insert(id, StatusIconEntry { image, name });
    }
    for (id, image) in images {
        if image.is_empty() {
            continue;
        }
        data.icons.insert(
            id,
            StatusIconEntry {
                image,
                name: String::new(),
            },
        );
    }
    for &(id, name) in NAME_FALLBACKS {
        let entry = data.icons.entry(id).or_default();
        if entry.name.is_empty() || entry.name == "%s" {
            entry.name = name.into();
        }
    }
    Ok(data)
}

/// Gives every EFST in [`UNLISTED_ARCHIVE_ICONS`] its archive texture when the
/// retail tables left it without an image and the archive ships the texture.
fn apply_unlisted_archive_icons(data: &mut StatusIconData, has_asset: impl Fn(&str) -> bool) {
    for &(id, file) in UNLISTED_ARCHIVE_ICONS {
        if !has_asset(&format!("{TEXTURE_DIR}/{file}")) {
            continue;
        }
        let entry = data.icons.entry(id).or_default();
        if entry.image.is_empty() {
            entry.image = file.into();
        }
    }
}

/// Gives every EFST in [`bundled::ICONS`] its bundled image when the retail
/// tables left it without one.
fn apply_bundled_icons(data: &mut StatusIconData) {
    for (id, file) in bundled::ICONS {
        let entry = data.icons.entry(*id).or_default();
        if entry.image.is_empty() {
            entry.image = format!("{}/{file}", bundled::DIR);
        }
    }
}

/// `StateIconImgList` is `{ [priority] = { [efst_id] = "NAME.TGA" } }`. Flatten the
/// priority buckets into a single `efst id -> image` map (image names EUC-KR decoded,
/// original case preserved).
fn collect_images(lua: &mlua::Lua) -> anyhow::Result<std::collections::BTreeMap<u32, String>> {
    let list = lua
        .globals()
        .get::<mlua::Table>("StateIconImgList")
        .map_err(lua_err)?;

    let mut images = std::collections::BTreeMap::new();
    for bucket in list.pairs::<mlua::Value, mlua::Table>() {
        let (_priority, inner) = bucket.map_err(lua_err)?;
        for pair in inner.pairs::<mlua::Value, mlua::LuaString>() {
            let (key, image) = pair.map_err(lua_err)?;
            if let Some(id) = efst_id(&key) {
                images.insert(id, decode_euckr(image.as_bytes().as_ref()));
            }
        }
    }
    Ok(images)
}

/// `StateIconList[efst_id] = { descript = { { "Name", color }, ... } }`. The English
/// display name is the first string of the first descript row.
fn collect_names(lua: &mlua::Lua) -> anyhow::Result<std::collections::BTreeMap<u32, String>> {
    let list = lua
        .globals()
        .get::<mlua::Table>("StateIconList")
        .map_err(lua_err)?;

    let mut names = std::collections::BTreeMap::new();
    for pair in list.pairs::<mlua::Value, mlua::Table>() {
        let (key, entry) = pair.map_err(lua_err)?;
        let Some(id) = efst_id(&key) else {
            continue;
        };
        if let Some(name) = descript_name(&entry) {
            names.insert(id, name);
        }
    }
    Ok(names)
}

fn descript_name(entry: &mlua::Table) -> Option<String> {
    let descript = entry.get::<mlua::Table>("descript").ok()?;
    let first_row = descript.get::<mlua::Table>(1).ok()?;
    let name = first_row.get::<mlua::LuaString>(1).ok()?;
    Some(decode_euckr(name.as_bytes().as_ref()))
}

fn efst_id(key: &mlua::Value) -> Option<u32> {
    match key {
        mlua::Value::Integer(id) if *id >= 0 && *id != UNKNOWN_EFST_SENTINEL => Some(*id as u32),
        mlua::Value::Number(id) if *id >= 0.0 => Some(*id as u32),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_entries_with_name_or_image_drops_neither() -> anyhow::Result<()> {
        let lua = lua::new_vm_unbounded().map_err(lua_err)?;
        lua::exec_chunk(
            &lua,
            br#"
            EFST_IDs = { EFST_BLESSING = 10, EFST_PROVOKE = 0, EFST_NAMEONLY = 3, EFST_EMPTY = 5 }
            StateIconImgList = {
                [0] = {
                    [EFST_IDs.EFST_BLESSING] = "BLESSING.TGA",
                    [EFST_IDs.EFST_EMPTY] = ""
                },
                [1] = {
                    [EFST_IDs.EFST_PROVOKE] = "provoke.tga"
                }
            }
            StateIconList = {}
            StateIconList[EFST_IDs.EFST_BLESSING] = {
                descript = { { "Blessing", { 155, 202, 155 } }, { "buff" } }
            }
            StateIconList[EFST_IDs.EFST_NAMEONLY] = {
                descript = { { "Concentration" } }
            }
            "#,
        )
        .map_err(lua_err)?;

        let data = extract_status_icons(&lua)?;

        // Both name and image present.
        let blessing = data.icons.get(&10).expect("efst 10");
        assert_eq!(blessing.image, "BLESSING.TGA");
        assert_eq!(blessing.name, "Blessing");

        // Name only (no image) is KEPT with image = "".
        let name_only = data.icons.get(&3).expect("efst 3 name-only kept");
        assert_eq!(name_only.image, "");
        assert_eq!(name_only.name, "Concentration");

        // Image only (no name) is KEPT with name = "".
        let image_only = data.icons.get(&0).expect("efst 0 image-only kept");
        assert_eq!(image_only.image, "provoke.tga");
        assert_eq!(image_only.name, "");

        // Neither name nor image -> DROPPED (empty image string, no name entry).
        assert!(
            !data.icons.contains_key(&5),
            "empty-image no-name entry dropped"
        );
        Ok(())
    }

    #[test]
    fn name_override_adds_name_only_entry_when_absent_from_tables() -> anyhow::Result<()> {
        let lua = lua::new_vm_unbounded().map_err(lua_err)?;
        lua::exec_chunk(
            &lua,
            b"EFST_IDs = {}\nStateIconImgList = {}\nStateIconList = {}",
        )
        .map_err(lua_err)?;

        let data = extract_status_icons(&lua)?;

        // efst 673 (EFST_ON_PUSH_CART) has no name/image in the tables, but the
        // override adds it as a name-only entry so the cart shows a labelled tile.
        let cart = data.icons.get(&673).expect("efst 673 added by override");
        assert_eq!(cart.name, "Cart");
        assert_eq!(cart.image, "");
        Ok(())
    }

    #[test]
    fn missing_status_names_are_filled_without_replacing_archive_names() -> anyhow::Result<()> {
        let lua = lua::new_vm_unbounded().map_err(lua_err)?;
        lua::exec_chunk(
            &lua,
            br#"StateIconImgList = {}
                StateIconList = { [107] = { descript = { { "Frenzy" } } } }"#,
        )
        .map_err(lua_err)?;

        let data = extract_status_icons(&lua)?;
        assert_eq!(data.icons[&107].name, "Frenzy");
        assert_eq!(data.icons[&60].name, "Devotion");
        Ok(())
    }

    #[test]
    fn bundled_icons_fill_only_missing_images() {
        let mut data = StatusIconData::default();
        data.icons.insert(
            0,
            StatusIconEntry {
                image: "PROVOKE.TGA".to_string(),
                name: "Provoke".to_string(),
            },
        );
        data.icons.insert(
            30,
            StatusIconEntry {
                image: String::new(),
                name: "Crazy Uproar".to_string(),
            },
        );

        apply_bundled_icons(&mut data);

        assert_eq!(data.icons[&0].image, "PROVOKE.TGA");
        assert_eq!(data.icons[&30].image, "textures/status_icons/shout.png");
        assert_eq!(data.icons[&30].name, "Crazy Uproar");
    }

    #[test]
    fn unlisted_archive_icons_fill_only_missing_images_the_archive_has() {
        let mut data = StatusIconData::default();
        data.icons.insert(
            87,
            StatusIconEntry {
                image: "LISTED.TGA".to_string(),
                name: "Steel Body".to_string(),
            },
        );

        apply_unlisted_archive_icons(&mut data, |path| {
            path == "data/texture/effect/steelbody.tga"
                || path == "data/texture/effect/바드노래.tga"
        });
        assert_eq!(data.icons[&87].image, "LISTED.TGA");
        assert_eq!(data.icons[&69].image, "바드노래.tga");

        let mut without_art = StatusIconData::default();
        apply_unlisted_archive_icons(&mut without_art, |_| false);
        assert!(without_art.icons.is_empty());
    }

    #[test]
    fn bundled_icons_are_hud_sized() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/data")
            .join(bundled::DIR);
        for (id, file) in bundled::ICONS {
            let size = image::image_dimensions(dir.join(file)).expect("readable icon");
            assert_eq!(size, (32, 32), "EFST {id}: {file}");
        }
    }

    #[test]
    fn statuses_absent_from_the_tables_get_a_name_with_their_bundled_icon() -> anyhow::Result<()> {
        let lua = lua::new_vm_unbounded().map_err(lua_err)?;
        lua::exec_chunk(&lua, b"StateIconImgList = {}\nStateIconList = {}").map_err(lua_err)?;

        let mut data = extract_status_icons(&lua)?;
        apply_bundled_icons(&mut data);

        for id in [
            44, 45, 63, 109, 119, 126, 127, 128, 129, 131, 133, 159, 184, 187, 189, 190, 199, 211,
            395, 1114,
        ] {
            let icon = data.icons.get(&id).unwrap_or_else(|| panic!("EFST {id}"));
            assert!(!icon.image.is_empty(), "EFST {id}: image");
            assert!(!icon.name.is_empty(), "EFST {id}: name");
        }
        assert_ne!(data.icons[&133].image, data.icons[&145].image);
        Ok(())
    }

    #[test]
    fn consumables_fill_name_slots_without_overwriting_localized_labels() -> anyhow::Result<()> {
        let lua = lua::new_vm_unbounded().map_err(lua_err)?;
        lua::exec_chunk(
            &lua,
            br#"
            StateIconImgList = {}
            StateIconList = {
                [41] = { descript = { { "%s" } } },
                [247] = { descript = { { "Honey Pastry" } } },
            }
            "#,
        )
        .map_err(lua_err)?;

        let mut data = extract_status_icons(&lua)?;
        apply_unlisted_archive_icons(&mut data, |_| true);
        apply_bundled_icons(&mut data);
        assert_eq!(data.icons[&41].name, "Speed Potion");
        assert_eq!(data.icons[&247].name, "Honey Pastry");
        for id in [40, 41, 247, 248, 289, 485, 486, 487, 488, 489] {
            let icon = &data.icons[&id];
            assert!(!icon.name.is_empty() && !icon.image.is_empty(), "EFST {id}");
        }
        Ok(())
    }

    #[test]
    fn infinity_drink_uses_the_server_id_without_moving_the_archive_entry() -> anyhow::Result<()> {
        let lua = lua::new_vm_unbounded().map_err(lua_err)?;
        lua::exec_chunk(
            &lua,
            br#"
            StateIconImgList = { [0] = { [1065] = "HANDICAPTOLERANCE_LEVELGAP.tga" } }
            StateIconList = { [1065] = { descript = { { "Infinity Drink" } } } }
            "#,
        )
        .map_err(lua_err)?;
        let mut data = extract_status_icons(&lua)?;
        apply_bundled_icons(&mut data);
        assert_eq!(data.icons[&1064].name, "Infinity Drink");
        assert_eq!(
            data.icons[&1064].image,
            "textures/status_icons/infinity_drink.png"
        );
        assert_eq!(data.icons[&1065].image, "HANDICAPTOLERANCE_LEVELGAP.tga");
        Ok(())
    }

    #[test]
    fn eden_foods_replace_the_archive_placeholders_with_distinct_labels() -> anyhow::Result<()> {
        let lua = lua::new_vm_unbounded().map_err(lua_err)?;
        lua::exec_chunk(
            &lua,
            br#"
            StateIconImgList = {}
            local placeholder = { descript = { { "%s" } } }
            StateIconList = { [632] = placeholder, [633] = placeholder }
            "#,
        )
        .map_err(lua_err)?;
        let data = extract_status_icons(&lua)?;
        assert_eq!(data.icons[&632].name, "Eden Cast Speed Food");
        assert_eq!(data.icons[&633].name, "Eden Attack Speed Food");
        Ok(())
    }

    #[test]
    fn bundled_icon_files_exist() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/data")
            .join(bundled::DIR);
        for (id, file) in bundled::ICONS {
            assert!(dir.join(file).is_file(), "EFST {id}: missing {file}");
        }
    }

    #[test]
    fn unknown_efst_name_resolves_to_sentinel_and_is_skipped() -> anyhow::Result<()> {
        let lua = lua::new_vm_unbounded().map_err(lua_err)?;
        lua::exec_chunk(&lua, b"EFST_IDs = { EFST_KNOWN = 7 }").map_err(lua_err)?;
        install_efst_fallback(&lua)?;
        lua::exec_chunk(
            &lua,
            br#"
            StateIconImgList = {
                [0] = {
                    [EFST_IDs.EFST_KNOWN] = "KNOWN.TGA",
                    [EFST_IDs.EFST_MISSING] = "MISSING.TGA"
                }
            }
            StateIconList = {}
            "#,
        )
        .map_err(lua_err)?;

        let data = extract_status_icons(&lua)?;
        // The known efst is kept; the sentinel-keyed "MISSING.TGA" produced no entry.
        assert_eq!(data.icons.get(&7).expect("efst 7 kept").image, "KNOWN.TGA");
        assert!(
            !data.icons.values().any(|e| e.image == "MISSING.TGA"),
            "sentinel-keyed entry dropped"
        );
        Ok(())
    }
}
