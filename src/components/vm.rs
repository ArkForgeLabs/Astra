use mlua::LuaSerdeExt;

use crate::components::SandboxFlags;

pub fn register_to_lua(lua: &mlua::Lua) -> mlua::Result<()> {
    lua.globals().set(
        "astra_internal__new_astra",
        lua.create_async_function(
            |lua, (name, features): (String, Option<mlua::Value>)| async move {
                let features = features.unwrap_or(lua.to_value(&Vec::<SandboxFlags>::new())?);
                let features = lua.from_value::<Vec<SandboxFlags>>(features)?;

                let vm = AstraVM {
                    lua: crate::create_lua_vm(false)?,
                };
                crate::commands::run_command_prerequisite(
                    &vm.lua, &features, &name, None, None, true,
                )
                .await;

                Ok(vm)
            },
        )?,
    )?;

    Ok(())
}

pub struct AstraVM {
    lua: mlua::Lua,
}
impl mlua::UserData for AstraVM {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_async_method(
            "eval",
            |_, this, (content, name): (String, Option<String>)| async move {
                let code = this.lua.load(content);
                let code = if let Some(name) = name {
                    code.set_name(name)
                } else {
                    code
                };
                code.eval_async::<mlua::Value>().await
            },
        );
    }
}
