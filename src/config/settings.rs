//! Configuration settings for the bot
//!
//! Loads configuration from TOML files with environment variable overrides.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;
use solana_sdk::signer::Signer;
use std::path::Path;
use std::str::FromStr;

/// Main settings struct containing all configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// RPC connection settings
    pub rpc: RpcSettings,
    /// gRPC streaming settings
    pub grpc: GrpcSettings,
    /// Wallet settings
    pub wallet: WalletSettings,
    /// Trading settings
    pub trading: TradingSettings,
    /// Strategy settings
    pub strategy: StrategySettings,
    /// Tracked wallets (duve wallets to monitor)
    #[serde(default)]
    pub tracked_wallets: Vec<String>,
    /// API keys for external services
    #[serde(default)]
    pub api_keys: ApiKeys,
}

impl Settings {
    /// Load settings from a TOML file with environment variable overrides
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path = path.as_ref();

        // Read the config file
        let contents = std::fs::read_to_string(path).map_err(|e| {
            Error::Config(format!("Failed to read config file {}: {}", path.display(), e))
        })?;

        // Parse TOML
        let mut settings: Settings = toml::from_str(&contents)
            .map_err(|e| Error::Config(format!("Failed to parse config: {}", e)))?;

        // Apply environment variable overrides
        settings.apply_env_overrides();

        // Validate settings
        settings.validate()?;

        Ok(settings)
    }

    /// Apply environment variable overrides
    fn apply_env_overrides(&mut self) {
        // RPC endpoint override
        if let Ok(endpoint) = std::env::var("SOLANA_RPC_ENDPOINT") {
            self.rpc.endpoint = endpoint;
        }

        // gRPC endpoint override
        if let Ok(endpoint) = std::env::var("GRPC_ENDPOINT") {
            self.grpc.endpoint = endpoint;
        }

        // gRPC token override
        if let Ok(token) = std::env::var("GRPC_TOKEN") {
            self.grpc.token = Some(token);
        }

        // Wallet private key override
        if let Ok(key) = std::env::var("WALLET_PRIVATE_KEY") {
            self.wallet.private_key = Some(key);
        }

        // Wallet keypair path override
        if let Ok(path) = std::env::var("WALLET_KEYPAIR_PATH") {
            self.wallet.keypair_path = Some(path);
        }

        // API key overrides
        if let Ok(key) = std::env::var("HELIUS_API_KEY") {
            self.api_keys.helius = Some(key);
        }
        if let Ok(key) = std::env::var("BIRDEYE_API_KEY") {
            self.api_keys.birdeye = Some(key);
        }
        if let Ok(key) = std::env::var("PUMPPORTAL_API_KEY") {
            self.api_keys.pumpportal = Some(key);
        }
        if let Ok(key) = std::env::var("JITO_API_KEY") {
            self.api_keys.jito = Some(key);
        }
    }

    /// Validate settings
    fn validate(&self) -> Result<()> {
        // Validate RPC endpoint
        if self.rpc.endpoint.is_empty() {
            return Err(Error::Config("RPC endpoint is required".to_string()));
        }

        // Validate wallet configuration
        if self.wallet.private_key.is_none() && self.wallet.keypair_path.is_none() {
            return Err(Error::Config(
                "Either wallet private_key or keypair_path must be provided".to_string(),
            ));
        }

        // Validate trading settings
        if self.trading.max_buy_sol <= 0.0 {
            return Err(Error::Config(
                "max_buy_sol must be greater than 0".to_string(),
            ));
        }

        if self.trading.slippage_bps > 10000 {
            return Err(Error::Config(
                "slippage_bps must be <= 10000 (100%)".to_string(),
            ));
        }

        Ok(())
    }
}

/// RPC connection settings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcSettings {
    /// RPC endpoint URL
    pub endpoint: String,
    /// WebSocket endpoint URL (optional, derived from endpoint if not provided)
    pub ws_endpoint: Option<String>,
    /// Request timeout in seconds
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
    /// Maximum retries for failed requests
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    /// Commitment level
    #[serde(default = "default_commitment")]
    pub commitment: String,
}

fn default_timeout() -> u64 {
    30
}

fn default_max_retries() -> u32 {
    3
}

fn default_commitment() -> String {
    "confirmed".to_string()
}

/// gRPC streaming settings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrpcSettings {
    /// gRPC endpoint URL
    pub endpoint: String,
    /// Authentication token
    pub token: Option<String>,
    /// Enable TLS
    #[serde(default = "default_true")]
    pub tls: bool,
    /// Reconnect delay in seconds
    #[serde(default = "default_reconnect_delay")]
    pub reconnect_delay_secs: u64,
}

fn default_true() -> bool {
    true
}

fn default_reconnect_delay() -> u64 {
    5
}

/// Wallet settings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletSettings {
    /// Private key as base58 string (prefer using environment variable)
    pub private_key: Option<String>,
    /// Path to keypair JSON file
    pub keypair_path: Option<String>,
}

impl WalletSettings {
    /// Get the public key from the wallet configuration
    pub fn pubkey(&self) -> Result<Pubkey> {
        if let Some(ref private_key) = self.private_key {
            // Decode base58 private key
            let bytes = bs58::decode(private_key)
                .into_vec()
                .map_err(|e| Error::Wallet(format!("Invalid private key: {}", e)))?;
            let keypair = solana_sdk::signature::Keypair::from_bytes(&bytes)
                .map_err(|e| Error::Wallet(format!("Invalid keypair: {}", e)))?;
            Ok(keypair.pubkey())
        } else if let Some(ref path) = self.keypair_path {
            let contents = std::fs::read_to_string(path)
                .map_err(|e| Error::Wallet(format!("Failed to read keypair file: {}", e)))?;
            let bytes: Vec<u8> = serde_json::from_str(&contents)
                .map_err(|e| Error::Wallet(format!("Invalid keypair JSON: {}", e)))?;
            let keypair = solana_sdk::signature::Keypair::from_bytes(&bytes)
                .map_err(|e| Error::Wallet(format!("Invalid keypair: {}", e)))?;
            Ok(keypair.pubkey())
        } else {
            Err(Error::Wallet("No wallet configuration provided".to_string()))
        }
    }

    /// Get the keypair from the wallet configuration
    pub fn keypair(&self) -> Result<solana_sdk::signature::Keypair> {
        if let Some(ref private_key) = self.private_key {
            let bytes = bs58::decode(private_key)
                .into_vec()
                .map_err(|e| Error::Wallet(format!("Invalid private key: {}", e)))?;
            solana_sdk::signature::Keypair::from_bytes(&bytes)
                .map_err(|e| Error::Wallet(format!("Invalid keypair: {}", e)))
        } else if let Some(ref path) = self.keypair_path {
            let contents = std::fs::read_to_string(path)
                .map_err(|e| Error::Wallet(format!("Failed to read keypair file: {}", e)))?;
            let bytes: Vec<u8> = serde_json::from_str(&contents)
                .map_err(|e| Error::Wallet(format!("Invalid keypair JSON: {}", e)))?;
            solana_sdk::signature::Keypair::from_bytes(&bytes)
                .map_err(|e| Error::Wallet(format!("Invalid keypair: {}", e)))
        } else {
            Err(Error::Wallet("No wallet configuration provided".to_string()))
        }
    }
}

/// Trading settings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradingSettings {
    /// Maximum SOL to spend per buy
    #[serde(default = "default_max_buy_sol")]
    pub max_buy_sol: f64,
    /// Slippage tolerance in basis points (100 = 1%)
    #[serde(default = "default_slippage")]
    pub slippage_bps: u16,
    /// Priority fee in lamports
    #[serde(default = "default_priority_fee")]
    pub priority_fee_lamports: u64,
    /// Use Jito bundles for transactions
    #[serde(default = "default_true")]
    pub use_jito: bool,
    /// Jito tip in lamports
    #[serde(default = "default_jito_tip")]
    pub jito_tip_lamports: u64,
    /// Maximum open positions
    #[serde(default = "default_max_positions")]
    pub max_positions: u32,
    /// Auto-sell on tracked wallet activity
    #[serde(default = "default_true")]
    pub auto_sell_on_tracked_wallet: bool,
}

fn default_max_buy_sol() -> f64 {
    0.1
}

fn default_slippage() -> u16 {
    500 // 5%
}

fn default_priority_fee() -> u64 {
    100_000 // 0.0001 SOL
}

fn default_jito_tip() -> u64 {
    10_000 // 0.00001 SOL (minimum is 1000)
}

fn default_max_positions() -> u32 {
    5
}

/// Strategy settings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategySettings {
    /// Minimum token score to consider buying (0-100)
    #[serde(default = "default_min_score")]
    pub min_score: u32,
    /// Maximum bundled percentage to allow
    #[serde(default = "default_max_bundled")]
    pub max_bundled_pct: f64,
    /// Maximum top holder percentage to allow
    #[serde(default = "default_max_top_holder")]
    pub max_top_holder_pct: f64,
    /// Take profit percentage
    #[serde(default = "default_take_profit")]
    pub take_profit_pct: f64,
    /// Stop loss percentage
    #[serde(default = "default_stop_loss")]
    pub stop_loss_pct: f64,
    /// Time to wait before selling (seconds) - 0 for no time limit
    #[serde(default)]
    pub max_hold_time_secs: u64,
    /// Skip tokens that have any tracked wallets
    #[serde(default = "default_true")]
    pub skip_tracked_wallets: bool,
}

fn default_min_score() -> u32 {
    60
}

fn default_max_bundled() -> f64 {
    25.0
}

fn default_max_top_holder() -> f64 {
    20.0
}

fn default_take_profit() -> f64 {
    100.0 // 2x
}

fn default_stop_loss() -> f64 {
    50.0 // -50%
}

/// API keys for external services
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ApiKeys {
    /// Helius API key
    pub helius: Option<String>,
    /// Birdeye API key
    pub birdeye: Option<String>,
    /// PumpPortal API key
    pub pumpportal: Option<String>,
    /// Jito API key
    pub jito: Option<String>,
}

impl ApiKeys {
    /// Check if Helius API key is configured
    pub fn has_helius(&self) -> bool {
        self.helius.as_ref().map(|k| !k.is_empty()).unwrap_or(false)
    }

    /// Check if Birdeye API key is configured
    pub fn has_birdeye(&self) -> bool {
        self.birdeye.as_ref().map(|k| !k.is_empty()).unwrap_or(false)
    }
}

/// Parse a pubkey from a string, with helpful error messages
pub fn parse_pubkey(s: &str) -> Result<Pubkey> {
    Pubkey::from_str(s).map_err(|e| Error::Parse(format!("Invalid pubkey '{}': {}", s, e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_values() {
        let toml = r#"
[rpc]
endpoint = "https://api.mainnet-beta.solana.com"

[grpc]
endpoint = "https://grpc.example.com"

[wallet]
private_key = "base58key"

[trading]

[strategy]
"#;
        let settings: Settings = toml::from_str(toml).unwrap();
        assert_eq!(settings.trading.max_buy_sol, 0.1);
        assert_eq!(settings.trading.slippage_bps, 500);
        assert_eq!(settings.strategy.min_score, 60);
    }
}
