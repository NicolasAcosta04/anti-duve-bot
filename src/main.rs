use anyhow::Result;
use clap::Parser;
use tracing::{info, Level};

use anti_duve_bot::{
    config::Settings,
    rpc::SolanaRpcClient,
    utils::logging,
};

/// Anti-Duve Bot - Solana memecoin trading bot
#[derive(Parser, Debug)]
#[command(name = "anti-duve-bot")]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Path to configuration file
    #[arg(short, long, default_value = "config/default.toml")]
    config: String,

    /// Enable verbose logging
    #[arg(short, long)]
    verbose: bool,

    /// Run in dry-run mode (no actual trades)
    #[arg(long)]
    dry_run: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    // Load environment variables from .env if present
    dotenvy::dotenv().ok();

    // Parse CLI arguments
    let args = Args::parse();

    // Initialize logging
    let log_level = if args.verbose { Level::DEBUG } else { Level::INFO };
    logging::init_logging(log_level)?;

    info!("Starting Anti-Duve Bot v{}", env!("CARGO_PKG_VERSION"));

    // Load configuration
    let settings = Settings::load(&args.config)?;
    info!("Loaded configuration from {}", args.config);

    if args.dry_run {
        info!("Running in DRY-RUN mode - no actual trades will be executed");
    }

    // Initialize RPC client
    let rpc_client = SolanaRpcClient::new(&settings.rpc)?;
    info!("Connected to Solana RPC at {}", settings.rpc.endpoint);

    // Check wallet balance
    let balance = rpc_client.get_sol_balance(&settings.wallet.pubkey()?).await?;
    info!("Wallet balance: {} SOL", balance);

    // TODO: Initialize gRPC streaming
    // TODO: Start strategy engine
    // TODO: Begin monitoring

    info!("Bot initialized successfully. Press Ctrl+C to stop.");

    // Keep the bot running
    tokio::signal::ctrl_c().await?;
    info!("Shutting down...");

    Ok(())
}
