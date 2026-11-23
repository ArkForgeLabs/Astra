use mlua::{ExternalError, FromLua, LuaSerdeExt};

pub mod astra_serde;
pub mod crypto;
pub mod database;
pub mod datetime;
pub mod file_system;
pub mod globals;
pub mod http;
pub mod import;
pub mod templates;
pub mod utils;
pub mod vm;

type Registrar = fn(&mlua::Lua) -> mlua::Result<()>;

const REGISTRARS: &[(SandboxFlags, Registrar)] = &[
    (SandboxFlags::Globals, globals::register_to_lua),
    (
        SandboxFlags::DateTime,
        datetime::AstraDateTime::register_to_lua,
    ),
    (SandboxFlags::VM, vm::register_to_lua),
    (SandboxFlags::AstraSerde, astra_serde::register_to_lua),
    (SandboxFlags::Crypto, crypto::register_to_lua),
    (SandboxFlags::Database, database::Database::register_to_lua),
    (SandboxFlags::FileSystem, file_system::register_to_lua),
    (
        SandboxFlags::HttpClient,
        http::client::HTTPClientRequest::register_to_lua,
    ),
    (SandboxFlags::HttpServer, http::server::register_to_lua),
    (SandboxFlags::Templates, templates::register_to_lua),
    (SandboxFlags::Utils, utils::register_to_lua),
];

pub async fn register_components(
    lua: &mlua::Lua,
    allow_list: &[crate::components::SandboxFlags],
) -> mlua::Result<()> {
    if allow_list.is_empty() {
        // fully open runtime: register everything
        for (_, method) in REGISTRARS {
            method(lua)?;
        }
    } else {
        // restricted VM: stub the base, then register only allowed components
        if allow_list.contains(&SandboxFlags::Globals) {
            globals::register_to_lua(lua)?;
        } else {
            globals::sanitize_base(lua)?;
        }
        if allow_list.contains(&SandboxFlags::None) {
            return Ok(());
        }
        if allow_list.contains(&SandboxFlags::Import) {
            import::register_to_lua(lua, allow_list.to_vec())?;
        }

        for (flag, method) in REGISTRARS {
            if allow_list.contains(flag) {
                method(lua)?;
            }
        }
    }

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum SandboxFlags {
    None,
    Globals,
    Import,
    VM,
    Utils,
    #[value(name = "serde")]
    AstraSerde,
    HttpServer,
    HttpClient,
    Database,
    #[value(name = "datetime")]
    DateTime,
    Crypto,
    FileSystem,
    Templates,
}

macro_rules! astra_buffer_types {
    ($name:ident, $buffer_type:ty) => {
        #[derive(Debug, Clone, FromLua)]
        pub struct $name(std::sync::Arc<tokio::sync::Mutex<$buffer_type>>);
        macros::impl_deref!($name, std::sync::Arc<tokio::sync::Mutex<$buffer_type>>);
        impl $name {
            pub fn new(bytes: $buffer_type) -> Self {
                Self(std::sync::Arc::new(tokio::sync::Mutex::new(bytes)))
            }
        }
        impl mlua::UserData for $name {
            fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
                methods.add_async_method("bytes", |_, this, ()| async move {
                    let bytes = this.lock().await;
                    Ok(bytes.to_vec())
                });
                methods.add_async_method("text", |_, this, ()| async move {
                    let bytes = this.lock().await;
                    Ok(String::from_utf8_lossy(&bytes).to_string())
                });
                methods.add_async_method("json", |lua, this, ()| async move {
                    let bytes = this.lock().await;
                    match serde_json::from_str::<serde_json::Value>(
                        &String::from_utf8_lossy(&bytes).to_string(),
                    ) {
                        Ok(parsed_json) => lua.to_value_with(
                            &parsed_json,
                            mlua::serde::SerializeOptions::new()
                                .serialize_none_to_null(false)
                                .serialize_unit_to_null(false),
                        ),
                        Err(e) => Err(e.into_lua_err()),
                    }
                });
            }
        }
    };
}

astra_buffer_types!(AstraBuffer, bytes::Bytes);
astra_buffer_types!(AstraBufferMut, bytes::BytesMut);

#[allow(unused)]
pub mod macros {
    macro_rules! impl_deref {
        ($struct:ty,$type:ty) => {
            impl std::ops::Deref for $struct {
                type Target = $type;

                fn deref(&self) -> &Self::Target {
                    &self.0
                }
            }
            impl std::ops::DerefMut for $struct {
                fn deref_mut(&mut self) -> &mut Self::Target {
                    &mut self.0
                }
            }
        };
    }

    macro_rules! impl_deref_field {
        ($struct:ty,$type:ty,$field:ident) => {
            impl std::ops::Deref for $struct {
                type Target = $type;

                fn deref(&self) -> &Self::Target {
                    &self.$field
                }
            }
            impl std::ops::DerefMut for $struct {
                fn deref_mut(&mut self) -> &mut Self::Target {
                    &mut self.$field
                }
            }
        };
    }

    pub(crate) use impl_deref;
    pub(crate) use impl_deref_field;
}

fn is_table_json(table: &mlua::Table) -> mlua::Result<bool> {
    let mut has_string_key = false;
    let mut has_non_sequential_integer_key = false;
    let mut max_int_key = 0;

    for pair in table.pairs::<mlua::Value, mlua::Value>() {
        let (key, _) = pair?;
        match key {
            mlua::Value::String(_) => has_string_key = true,
            mlua::Value::Integer(i) => {
                if i <= 0 || i > max_int_key + 1 {
                    has_non_sequential_integer_key = true;
                }
                max_int_key = max_int_key.max(i);
            }
            _ => return Ok(true), // Other key types (e.g., floats, booleans) are JSON-like
        }
    }

    Ok(has_string_key || has_non_sequential_integer_key)
}

pub(crate) fn is_table_byte_array(table: &mlua::Table) -> mlua::Result<bool> {
    let mut i = 1;
    for pair in table.pairs::<i64, i64>() {
        match pair {
            Ok((key, value)) => {
                if key != i || !(0..=255).contains(&value) {
                    return Ok(false);
                }
                i += 1;
            }
            Err(_) => return Ok(false),
        }
    }
    Ok(true)
}

#[allow(dead_code)]
pub async fn read_from_stdlib(
    stdlib_path: &std::path::Path,
    path: std::path::PathBuf,
) -> Option<String> {
    if let Ok(content) = tokio::fs::read_to_string(stdlib_path.join(path.clone())).await {
        return Some(content);
    }

    if let Some(file) = crate::ASTRA_STD_LIBS.get_file(path)
        && let Some(content) = file.contents_utf8()
    {
        return Some(content.to_string());
    }

    None
}
