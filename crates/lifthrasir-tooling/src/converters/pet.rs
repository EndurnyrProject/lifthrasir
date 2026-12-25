use crate::OperationReport;
use crate::decompile::decompile;
use crate::encoding::decode_euckr;
use crate::grf_vfs::GrfVfs;
use crate::lua;
use anyhow::Context;
use lifthrasir_data::{PetAct, PetData, PetHunger, PetLines, PetSpecies};
use std::collections::BTreeMap;
use std::path::Path;

const JOB_IDENTITY: &str = "data/luafiles514/lua files/datainfo/jobidentity.lub";
const NPC_IDENTITY: &str = "data/luafiles514/lua files/datainfo/npcidentity.lub";
const PET_INFO: &str = "data/luafiles514/lua files/datainfo/petinfo.lub";
const TALK_TABLE: &str = "data/pettalktable.xml";
/// The root element of the talk table.
const TALK_ROOT: &str = "monster_talk_table";
/// First bytes of compiled Lua. The translated `petinfo.lub` is plain Lua.
const LUA_BYTECODE: &[u8] = b"\x1bLua";

pub fn run(vfs: &GrfVfs, out: &Path) -> anyhow::Result<OperationReport> {
    let lua = lua::new_vm().map_err(lua_err)?;
    lua::exec_chunk(&lua, &read_lub(vfs, JOB_IDENTITY)?).map_err(lua_err)?;
    lua::install_job_metatables(&lua).map_err(lua_err)?;
    for path in [NPC_IDENTITY, PET_INFO] {
        lua::exec_chunk(&lua, &read_lub(vfs, path)?).map_err(lua_err)?;
    }

    let mut data = extract_pet_info(&lua)?;
    let talk = vfs
        .read(TALK_TABLE)
        .with_context(|| format!("pet talk table not found in GRFs: {TALK_TABLE}"))?;
    data.talk =
        parse_talk(&decode_euckr(&talk)).with_context(|| format!("parsing {TALK_TABLE}"))?;

    let ron = ron::ser::to_string_pretty(&data, ron::ser::PrettyConfig::default())?;
    std::fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    let dest = out.join("pet_data.ron");
    std::fs::write(&dest, ron).with_context(|| format!("writing {}", dest.display()))?;

    let mut report = OperationReport {
        outputs: vec![dest],
        ..Default::default()
    };
    report.info(format!(
        "pet_data.ron: {} species, {} eggs, {} accessories, {} talkers",
        data.species.len(),
        data.eggs.len(),
        data.accessories.len(),
        data.talk.len()
    ));
    Ok(report)
}

fn lua_err(e: mlua::Error) -> anyhow::Error {
    anyhow::anyhow!("{e}")
}

fn read_lub(vfs: &GrfVfs, path: &str) -> anyhow::Result<Vec<u8>> {
    let bytes = vfs
        .read(path)
        .with_context(|| format!("pet lub not found in GRFs: {path}"))?;
    if !bytes.starts_with(LUA_BYTECODE) {
        return Ok(bytes);
    }
    decompile(&bytes).with_context(|| format!("decompiling {path}"))
}

/// Everything but the talk lines, from the globals `petinfo.lub` defines.
fn extract_pet_info(lua: &mlua::Lua) -> anyhow::Result<PetData> {
    let names = string_table(lua, "PetStringTable")?;
    let species = string_table(lua, "PetNameTable")?
        .into_iter()
        .map(|(class, talk)| {
            let species = PetSpecies {
                name: names.get(&class).cloned().unwrap_or_default(),
                talk: talk.to_lowercase(),
            };
            (class, species)
        })
        .collect();
    let accessories = string_table(lua, "PetAccActNameTable")?
        .into_iter()
        .map(|(view, act)| {
            let stem = act.strip_suffix(".act").unwrap_or(&act).to_string();
            (view, stem)
        })
        .collect();

    let mut eggs = BTreeMap::new();
    let egg_table: mlua::Table = global(lua, "PetEggItemID_PetJobID")?;
    for pair in egg_table.pairs::<mlua::Value, mlua::Value>() {
        let (egg, class) = pair.map_err(lua_err)?;
        if let (Some(egg), Some(class)) = (id(&egg), id(&class)) {
            eggs.insert(egg, class);
        }
    }
    Ok(PetData {
        species,
        eggs,
        accessories,
        ..Default::default()
    })
}

fn global(lua: &mlua::Lua, name: &str) -> anyhow::Result<mlua::Table> {
    lua.globals()
        .get(name)
        .map_err(lua_err)
        .with_context(|| format!("reading {name}"))
}

/// A global table of id to EUC-KR text. Rows whose symbol the client does not know
/// have no positive id and are left out.
fn string_table(lua: &mlua::Lua, name: &str) -> anyhow::Result<BTreeMap<u32, String>> {
    let mut rows = BTreeMap::new();
    for pair in global(lua, name)?.pairs::<mlua::Value, mlua::LuaString>() {
        let (key, text) = pair.map_err(lua_err)?;
        if let Some(id) = id(&key) {
            rows.insert(id, decode_euckr(text.as_bytes().as_ref()));
        }
    }
    Ok(rows)
}

fn id(value: &mlua::Value) -> Option<u32> {
    match value {
        mlua::Value::Integer(id) => u32::try_from(*id).ok(),
        mlua::Value::Number(id) if id.fract() == 0.0 => u32::try_from(*id as i64).ok(),
        _ => None,
    }
}

fn hunger(tag: &str) -> Option<PetHunger> {
    Some(match tag {
        "hungry" => PetHunger::VeryHungry,
        "bit_hungry" => PetHunger::Hungry,
        "noting" => PetHunger::Neutral,
        "full" => PetHunger::Satisfied,
        "so_full" => PetHunger::Stuffed,
        _ => return None,
    })
}

fn act(tag: &str) -> Option<PetAct> {
    Some(match tag {
        "feeding" => PetAct::Feeding,
        "hunting" => PetAct::Hunting,
        "danger" => PetAct::Danger,
        "dead" => PetAct::Dead,
        "stand" => PetAct::Stand,
        "connect" => PetAct::Connect,
        "levelup" => PetAct::LevelUp,
        "perfor_1" => PetAct::Trick1,
        "perfor_2" => PetAct::Trick2,
        "perfor_3" => PetAct::Trick3,
        "perfor_s" => PetAct::SpecialTrick,
        _ => return None,
    })
}

/// Reads `<monster_talk_table>` > species > hunger > act, each act holding one line.
///
/// NOTE: only the plain elements the file uses are read (no attributes, comments or
/// entities), switch to an XML crate if a client ever ships more than that.
fn parse_talk(xml: &str) -> anyhow::Result<BTreeMap<String, PetLines>> {
    let mut talk: BTreeMap<String, PetLines> = BTreeMap::new();
    let mut open: Vec<&str> = Vec::new();
    for chunk in xml.split('<').skip(1) {
        let (tag, text) = chunk
            .split_once('>')
            .with_context(|| format!("unclosed tag <{chunk}"))?;
        if tag.starts_with('?') {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            anyhow::ensure!(open.pop() == Some(name), "unexpected </{name}>");
            continue;
        }
        open.push(tag);
        let line = text.trim();
        if let [TALK_ROOT, species, level, what] = open[..]
            && !line.is_empty()
            && let (Some(level), Some(what)) = (hunger(level), act(what))
        {
            talk.entry(species.to_lowercase())
                .or_default()
                .entry(level)
                .or_default()
                .entry(what)
                .or_default()
                .push(line.to_string());
        }
    }
    anyhow::ensure!(!talk.is_empty(), "no pet lines found");
    Ok(talk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pet_info_joins_species_eggs_and_accessories() -> anyhow::Result<()> {
        let lua = lua::new_vm().map_err(lua_err)?;
        lua::exec_chunk(
            &lua,
            br#"
            local known = { JT_PORING = 1002 }
            jobtbl = setmetatable({}, { __index = function(_, k) return known[k] or -999999 end })
            PetNameTable = { [jobtbl.JT_PORING] = "PORING", [jobtbl.JT_GONE] = "gone" }
            PetStringTable = { [jobtbl.JT_PORING] = "Poring" }
            PetEggItemID_PetJobID = { [9001] = jobtbl.JT_PORING, [9999] = jobtbl.JT_GONE }
            PetAccActNameTable = { [10013] = "poring_bag.act" }
            "#,
        )
        .map_err(lua_err)?;

        let data = extract_pet_info(&lua)?;

        assert_eq!(
            data.species,
            BTreeMap::from([(
                1002,
                PetSpecies {
                    name: "Poring".into(),
                    talk: "poring".into(),
                }
            )])
        );
        assert_eq!(data.eggs, BTreeMap::from([(9001, 1002)]));
        assert_eq!(
            data.accessories,
            BTreeMap::from([(10013, "poring_bag".to_string())])
        );
        Ok(())
    }

    #[test]
    fn talk_lines_are_grouped_by_species_hunger_and_act() -> anyhow::Result<()> {
        let talk = parse_talk(
            "<?xml version=\"1.0\" ?>\r\n<monster_talk_table>\r\n\t<Poring>\r\n\t\t<hungry>\r\n\
             \t\t\t<feeding>\tMore?\t</feeding>\r\n\t\t\t<feeding>\tYum.\t</feeding>\r\n\
             \t\t\t<dead>\t\t</dead>\r\n\t\t</hungry>\r\n\t\t<so_full>\r\n\
             \t\t\t<perfor_s>\tTa-da!\t</perfor_s>\r\n\t\t</so_full>\r\n\t</Poring>\r\n\
             </monster_talk_table>",
        )?;

        let lines = &talk["poring"];
        assert_eq!(
            lines[&PetHunger::VeryHungry],
            BTreeMap::from([(PetAct::Feeding, vec!["More?".into(), "Yum.".into()])])
        );
        assert_eq!(
            lines[&PetHunger::Stuffed][&PetAct::SpecialTrick],
            ["Ta-da!"]
        );
        Ok(())
    }

    #[test]
    fn a_scrambled_or_broken_talk_table_is_an_error() {
        assert!(parse_talk("<nlmhgvi_gzop_gzyov></nlmhgvi_gzop_gzyov>").is_err());
        assert!(parse_talk("<monster_talk_table><poring></monster_talk_table>").is_err());
    }
}
