use crate::components::SandboxFlag;

pub fn register_to_lua(lua: &mlua::Lua) -> mlua::Result<()> {
    lua.globals().set(
        "astra_internal__new_astra",
        lua.create_async_function(|lua, options: Option<mlua::Value>| async move {
            let options = AstraVMOptions::parse(&lua, options)?;
            let features = options
                .features
                .pairs::<usize, String>()
                .flatten()
                .filter_map(|x| serde_json::from_str::<SandboxFlag>(&format!("\"{}\"", x.1)).ok())
                .collect::<Vec<_>>();

            let vm = AstraVM {
                lua: crate::create_lua_vm(false)?,
            };
            crate::commands::run_command_prerequisite(
                &vm.lua,
                &features,
                &options.name,
                None,
                None,
                true,
            )
            .await;

            Ok(vm)
        })?,
    )?;

    Ok(())
}

#[derive(Debug, Clone)]
pub struct AstraVMOptions {
    pub name: String,
    pub features: mlua::Table,
}
impl AstraVMOptions {
    pub fn parse(lua: &mlua::Lua, options: Option<mlua::Value>) -> mlua::Result<AstraVMOptions> {
        if let Some(options) = options
            && let Some(options) = options.as_table()
        {
            let name = options
                .get::<String>("name")
                .unwrap_or("@AstraVM".to_string());
            let features = options
                .get::<mlua::Table>("features")
                .unwrap_or(lua.create_table()?);
            Ok(AstraVMOptions { name, features })
        } else {
            Ok(AstraVMOptions {
                name: "@AstraVM".to_string(),
                features: lua.create_table()?,
            })
        }
    }
}

pub struct AstraVM {
    pub lua: mlua::Lua,
}
impl mlua::UserData for AstraVM {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_async_method(
            "eval",
            |_, this, (content, name): (String, Option<String>)| async move {
                let mut code = this.lua.load(content);
                if let Some(name) = name {
                    code = code.set_name(name);
                }
                code.eval_async::<mlua::Value>().await
            },
        );
    }
}
