//! Keypair management for signing transactions

use crate::config::WalletSettings;
use crate::{Error, Result};
use solana_sdk::pubkey::Pubkey;
use solana_sdk::signature::{Keypair, Signer};
use std::sync::Arc;

/// Wallet manager for signing transactions
pub struct WalletManager {
    keypair: Arc<Keypair>,
}

impl WalletManager {
    /// Create a new wallet manager from settings
    pub fn from_settings(settings: &WalletSettings) -> Result<Self> {
        let keypair = settings.keypair()?;
        Ok(Self {
            keypair: Arc::new(keypair),
        })
    }

    /// Create from a base58 private key
    pub fn from_base58(private_key: &str) -> Result<Self> {
        let bytes = bs58::decode(private_key)
            .into_vec()
            .map_err(|e| Error::Wallet(format!("Invalid base58 key: {}", e)))?;

        let keypair = Keypair::from_bytes(&bytes)
            .map_err(|e| Error::Wallet(format!("Invalid keypair bytes: {}", e)))?;

        Ok(Self {
            keypair: Arc::new(keypair),
        })
    }

    /// Create from a keypair JSON file
    pub fn from_file(path: &str) -> Result<Self> {
        let contents = std::fs::read_to_string(path)
            .map_err(|e| Error::Wallet(format!("Failed to read keypair file: {}", e)))?;

        let bytes: Vec<u8> = serde_json::from_str(&contents)
            .map_err(|e| Error::Wallet(format!("Invalid keypair JSON: {}", e)))?;

        let keypair = Keypair::from_bytes(&bytes)
            .map_err(|e| Error::Wallet(format!("Invalid keypair bytes: {}", e)))?;

        Ok(Self {
            keypair: Arc::new(keypair),
        })
    }

    /// Get the public key
    pub fn pubkey(&self) -> Pubkey {
        self.keypair.pubkey()
    }

    /// Get a reference to the keypair for signing
    pub fn keypair(&self) -> &Keypair {
        &self.keypair
    }

    /// Sign a message
    pub fn sign(&self, message: &[u8]) -> solana_sdk::signature::Signature {
        self.keypair.sign_message(message)
    }

    /// Get the keypair as an Arc for sharing across threads
    pub fn keypair_arc(&self) -> Arc<Keypair> {
        Arc::clone(&self.keypair)
    }
}

impl Clone for WalletManager {
    fn clone(&self) -> Self {
        Self {
            keypair: Arc::clone(&self.keypair),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wallet_from_bytes() {
        // Generate a test keypair
        let keypair = Keypair::new();
        let bytes = keypair.to_bytes();
        let base58 = bs58::encode(&bytes).into_string();

        let wallet = WalletManager::from_base58(&base58).unwrap();
        assert_eq!(wallet.pubkey(), keypair.pubkey());
    }
}
