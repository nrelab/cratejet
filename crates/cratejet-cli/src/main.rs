use std::net::SocketAddr;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "cratejet", version, about = "CrateJet remote Cargo cache server")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Start the HTTP server (health endpoints only in the current scaffold).
    Serve {
        #[arg(long, env = "CRATEJET_BIND", default_value = "127.0.0.1:8080")]
        bind: SocketAddr,
    },
    /// Print basic local CLI health information.
    Health,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    match Cli::parse().command {
        Command::Serve { bind } => cratejet_server::serve(bind).await,
        Command::Health => {
            println!("CrateJet CLI is installed; server dependencies are not yet fully wired.");
            Ok(())
        }
    }
}
