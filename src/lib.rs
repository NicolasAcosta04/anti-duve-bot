//! Anti-Duve Bot - Solana memecoin trading bot
//!
//! A high-performance trading bot designed to:
//! - Monitor new Pump.fun token launches
//! - Analyze token quality (distribution, metadata, narrative)
//! - Track known "duve" wallets for bundling patterns
//! - Execute trades to front-run dumps

pub mod analysis;
pub mod config;
pub mod data;
pub mod rpc;
pub mod strategy;
pub mod trading;
pub mod utils;
pub mod wallet;

pub use config::Settings;

/// Program addresses for Solana programs
pub mod programs {
    use solana_sdk::pubkey::Pubkey;
    use std::str::FromStr;

    /// Pump.fun program ID
    /// Source: https://solana.stackexchange.com/questions/16485
    pub fn pumpfun_program_id() -> Pubkey {
        Pubkey::from_str("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P").unwrap()
    }

    /// SPL Token program ID
    pub fn token_program_id() -> Pubkey {
        spl_token::id()
    }

    /// Associated Token Account program ID
    pub fn ata_program_id() -> Pubkey {
        spl_associated_token_account::id()
    }
}

/// Result type alias for the bot
pub type Result<T> = std::result::Result<T, Error>;

/// Main error type for the bot
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Configuration error: {0}")]
    Config(String),

    #[error("RPC error: {0}")]
    Rpc(String),

    #[error("gRPC error: {0}")]
    Grpc(String),

    #[error("Trading error: {0}")]
    Trading(String),

    #[error("Wallet error: {0}")]
    Wallet(String),

    #[error("Analysis error: {0}")]
    Analysis(String),

    #[error("API error: {0}")]
    Api(String),

    #[error("Solana SDK error: {0}")]
    SolanaClient(#[from] solana_client::client_error::ClientError),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("HTTP request error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Parse error: {0}")]
    Parse(String),
}
