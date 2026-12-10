use clap::{CommandFactory, Parser};
use pk_cli_core::info::{AuthInfo, CliInfo};
use pk_cli_core::{output, CliError};
use pk_cli_selfupdate::Updater;

use youtube::cli::{AccountsCmd, Cli, Command};
use youtube::commands::{self, transport, Ctx, BIN, REPO};

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(&cli) {
        std::process::exit(output::fail(&e, cli.common.json));
    }
}

fn run(cli: &Cli) -> Result<(), CliError> {
    // Commands that need no config, vault or network.
    match &cli.command {
        Command::Completions { shell } => {
            clap_complete::generate(*shell, &mut Cli::command(), BIN, &mut std::io::stdout());
            return Ok(());
        }
        Command::Info => {
            let info = CliInfo::new(
                BIN,
                env!("CARGO_PKG_VERSION"),
                &format!("https://github.com/{REPO}"),
                AuthInfo {
                    required: true,
                    method: "browser-session".into(),
                    login_hint: Some(format!("{BIN} auth login")),
                },
                &[
                    "auth",
                    "channel",
                    "accounts",
                    "posts",
                    "comments",
                    "categories",
                    "quota",
                    "api",
                    "config",
                ],
            )
            .with_profiles(&[pk_cli_social::PROFILE])
            .with_build(pk_cli_core::build_info!());
            output::json(&commands::to_json(&info)?);
            return Ok(());
        }
        Command::SelfUpdate(args) => {
            return Updater {
                repo: REPO.into(),
                binary: BIN.into(),
                target: env!("BUILD_TARGET").into(),
                current: env!("CARGO_PKG_VERSION").into(),
            }
            .run(args, cli.common.json, cli.common.quiet);
        }
        Command::Quota => return commands::quota::run(cli.common.json),
        _ => {}
    }
    let ctx = Ctx::for_binary(cli.common.clone(), cli.config.clone())?;
    match &cli.command {
        Command::Auth(cmd) => commands::auth::run(&ctx, cmd),
        Command::Channel(a) => commands::channel::run(&ctx, a, &transport()?),
        Command::Accounts(AccountsCmd::List) => commands::channel::accounts(&ctx, &transport()?),
        Command::Posts(cmd) => commands::posts::run(&ctx, cmd),
        Command::Comments(cmd) => commands::comments::run(&ctx, cmd),
        Command::Categories(a) => commands::channel::categories(&ctx, a, &transport()?),
        Command::Api(a) => commands::api::run(&ctx, a, &transport()?),
        Command::Config(cmd) => commands::config::run(&ctx, cmd),
        Command::SelfUpdate(_) | Command::Completions { .. } | Command::Info | Command::Quota => {
            Ok(())
        }
    }
}
