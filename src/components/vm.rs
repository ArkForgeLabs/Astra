use std::sync::Arc;

use crate::components::SandboxFlag;

pub fn register_to_lua(lua: &mlua::Lua) -> mlua::Result<()> {
    lua.globals().set(
        "astra_internal__new_astra",
        lua.create_async_function(|lua, options: Option<mlua::Value>| async move {
            let options = AstraVMOptions::parse(&lua, options)?;
            let vm = AstraVM::new(&options)?;

            crate::commands::run_command_prerequisite(
                &vm.lua,
                &options.features,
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
pub struct AstraVM {
    pub lua: mlua::Lua,
    pub name: Arc<str>,
}
impl AstraVM {
    pub fn new(options: &AstraVMOptions) -> mlua::Result<Self> {
        Ok(AstraVM {
            lua: crate::create_lua_vm(!options.features.is_empty())?,
            name: options.name.as_str().into(),
        })
    }
}
impl mlua::UserData for AstraVM {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_async_method(
            "eval",
            |_, this, (content, name): (String, Option<String>)| async move {
                let mut code = this.lua.load(content).set_name(this.name.to_string());
                if let Some(name) = name {
                    code = code.set_name(name);
                }
                code.eval_async::<mlua::Value>().await
            },
        );
    }
}

#[derive(Debug, Clone)]
pub struct AstraVMOptions {
    pub name: String,
    pub features: Vec<SandboxFlag>,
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
                .unwrap_or(lua.create_table()?)
                .pairs::<usize, String>()
                .flatten()
                .filter_map(|x| serde_json::from_str::<SandboxFlag>(&format!("\"{}\"", x.1)).ok())
                .collect::<Vec<_>>();

            Ok(AstraVMOptions { name, features })
        } else {
            Ok(AstraVMOptions {
                name: "@AstraVM".to_string(),
                features: Vec::new(),
            })
        }
    }
}
