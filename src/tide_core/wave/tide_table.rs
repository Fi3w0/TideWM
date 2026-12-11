use mlua::Lua;

use super::TideInfo;

/// Builds the `tide` table from the caller's live-compositor facts.
pub(crate) fn build_tide_table(lua: &Lua, tide: &TideInfo) -> Result<mlua::Table, mlua::Error> {
    let table = lua.create_table()?;
    table.set("backend", tide.backend)?;
    let gpu = lua.create_table()?;
    gpu.set("vendor", tide.gpu_vendor)?;
    table.set("gpu", gpu)?;
    let outputs = lua.create_table()?;
    for (i, (name, width, height)) in tide.outputs.iter().enumerate() {
        let output = lua.create_table()?;
        output.set("name", name.as_str())?;
        output.set("width", *width)?;
        output.set("height", *height)?;
        outputs.set(i + 1, output)?;
    }
    table.set("outputs", outputs)?;
    table.set("workspace", tide.workspace)?;
    crate::wave_timers::attach(lua, &table)?;
    Ok(table)
}
