//! `youtube channel`, `youtube accounts list` and `youtube categories`.

use pk_cli_core::list::Paged;
use pk_cli_core::transport::Transport;
use pk_cli_core::{output, CliError};
use serde_json::{json, Value};

use super::{to_json, Ctx};
use crate::cli::CategoriesArgs;
use crate::youtube;

pub fn channel<T: Transport>(ctx: &Ctx, t: &T) -> Result<(), CliError> {
    ctx.channel()?;
    let s = ctx.session(t)?;
    let c = youtube::my_channel(&s)?;
    let doc = to_json(&c)?;
    output::emit(ctx.json(), "channel", doc, |v| output::kv(v, 0));
    Ok(())
}

pub fn accounts<T: Transport>(ctx: &Ctx, t: &T) -> Result<(), CliError> {
    let doc = accounts_doc(ctx, t)?;
    output::emit(ctx.json(), "account-list", doc, |v| {
        let rows: Vec<Value> = v["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| {
                json!({
                    "platform": a["platform"],
                    "name": a["name"],
                    "handle": a["handle"],
                    "followers": a["followers"],
                    "posts": a["posts"],
                    "url": a["url"],
                })
            })
            .collect();
        output::table(&rows)
    });
    Ok(())
}

pub fn categories<T: Transport>(ctx: &Ctx, a: &CategoriesArgs, t: &T) -> Result<(), CliError> {
    if a.region.len() != 2 || !a.region.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(CliError::Usage(format!(
            "--region takes a two-letter country code (US, NL), not `{}`",
            a.region
        )));
    }
    super::posts::check_language(&a.language)?;
    ctx.channel()?;
    let s = ctx.session(t)?;
    let items = youtube::categories(&s, &a.region.to_ascii_uppercase(), &a.language)?;
    let doc = to_json(&Paged::new("category", items))?;
    output::emit(ctx.json(), "category-list", doc, |v| {
        let rows: Vec<Value> = v["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["assignable"] == true)
            .map(|c| json!({"id": c["id"], "title": c["title"]}))
            .collect();
        output::table(&rows);
        eprintln!("(categories a video cannot be filed under are left out; --json lists them)");
    });
    Ok(())
}

/// The signed-in channel as `account-list/v1`.
pub fn accounts_doc<T: Transport>(ctx: &Ctx, t: &T) -> Result<Value, CliError> {
    ctx.channel()?;
    let s = ctx.session(t)?;
    let c = youtube::my_channel(&s)?;
    to_json(&Paged::new("account", vec![youtube::account(&c)]))
}
