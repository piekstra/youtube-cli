//! `youtube config path|show|set|unset`.

use pk_cli_core::{output, CliError};
use serde_json::json;

use super::{to_json, Ctx};
use crate::cli::ConfigCmd;

pub fn run(ctx: &Ctx, cmd: &ConfigCmd) -> Result<(), CliError> {
    match cmd {
        ConfigCmd::Path => {
            let p = ctx.store.path()?;
            output::emit(
                ctx.json(),
                "config-path",
                json!({"path": p.display().to_string()}),
                |v| println!("{}", v["path"].as_str().unwrap_or_default()),
            );
        }
        ConfigCmd::Show => {
            let cfg = ctx.config()?;
            let doc = to_json(&cfg)?;
            output::emit(ctx.json(), "config", doc, |v| output::kv(v, 0));
        }
        ConfigCmd::Set { key, value } => {
            let mut cfg = ctx.config()?;
            cfg.set(key, value)?;
            crate::config::save(&ctx.store, &cfg)?;
            output::emit(
                ctx.json(),
                "config-set",
                json!({"key": key, "value": value}),
                |v| {
                    println!(
                        "{} = {}",
                        v["key"].as_str().unwrap_or_default(),
                        v["value"].as_str().unwrap_or_default()
                    )
                },
            );
        }
        ConfigCmd::Unset { key } => {
            let mut cfg = ctx.config()?;
            cfg.unset(key)?;
            crate::config::save(&ctx.store, &cfg)?;
            output::emit(ctx.json(), "config-unset", json!({"key": key}), |v| {
                println!("{} unset", v["key"].as_str().unwrap_or_default())
            });
        }
    }
    Ok(())
}
