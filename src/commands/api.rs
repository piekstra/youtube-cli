//! `youtube api METHOD PATH`: one request to the Data API as the channel.

use pk_cli_core::transport::{HttpRequest, Transport};
use pk_cli_core::{confirm, output, CliError};
use serde_json::Value;

use super::Ctx;
use crate::cli::ApiArgs;
use crate::session::parse;

/// The method, upper-cased, and the path, checked to stay under the API's
/// base: the bearer token goes with it.
pub fn check(a: &ApiArgs) -> Result<(String, String), CliError> {
    let method = a.method.to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "POST" | "PUT" | "DELETE") {
        return Err(CliError::Usage(format!(
            "the method is GET, POST, PUT or DELETE, not `{}`",
            a.method
        )));
    }
    let path = a.path.trim_start_matches('/');
    let route = path.split(['?', '#']).next().unwrap_or_default();
    if path.is_empty()
        || path.contains("://")
        || path.contains('#')
        || route.split('/').any(|seg| seg == ".." || seg == ".")
        || path.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(CliError::Usage(format!(
            "`{}` is not a path under the YouTube Data API (`channels?part=snippet&mine=true`)",
            a.path
        )));
    }
    if method == "GET" && a.data.is_some() {
        return Err(CliError::Usage("a GET takes no --data".into()));
    }
    if let Some(d) = &a.data {
        serde_json::from_str::<Value>(d)
            .map_err(|e| CliError::Usage(format!("--data is not JSON: {e}")))?;
    }
    Ok((method, path.to_string()))
}

pub fn run<T: Transport>(ctx: &Ctx, a: &ApiArgs, t: &T) -> Result<(), CliError> {
    let (method, path) = check(a)?;
    ctx.channel()?;
    if method != "GET" {
        confirm::gate(
            &ctx.common,
            a.force,
            &format!("{method} {path} as the YouTube channel?"),
        )?;
    }
    let s = ctx.session(t)?;
    let url = s.url(&path);
    let body = a.data.clone();
    let resp = s.send(method == "GET", || {
        let r = HttpRequest::new(&method, url.clone());
        match &body {
            Some(b) => r.header("Content-Type", "application/json").body(b.clone()),
            None => r,
        }
    })?;
    let v = parse(&resp)?;
    output::emit(ctx.json(), "api-response", v, output::render);
    Ok(())
}
