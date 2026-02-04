//! Jito bundle submission for MEV protection
//!
//! Bundles transactions to ensure atomic execution and prevent front-running.
//!
//! References:
//! - Docs: https://jito-labs.gitbook.io/mev/searcher-resources/bundles
//! - SDK: https://github.com/jito-labs/jito-rust-rpc

use crate::wallet::WalletManager;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use solana_sdk::hash::Hash;
use solana_sdk::instruction::Instruction;
use solana_sdk::pubkey::Pubkey;
use solana_sdk::signature::Signature;
use solana_sdk::system_instruction;
use solana_sdk::transaction::Transaction;
use std::str::FromStr;
use tracing::{debug, error, info, warn};

/// Jito tip accounts (rotate between these)
/// Source: https://jito-labs.gitbook.io/mev/searcher-resources/bundles
pub const JITO_TIP_ACCOUNTS: [&str; 8] = [
    "96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5",
    "HFqU5x63VTqvQss8hp11i4wVV8bD44PvwucfZ2bU7gRe",
    "Cw8CFyM9FkoMi7K7Crf6HNQqf4uEMzpKw6QNghXLvLkY",
    "ADaUMid9yfUytqMBgopwjb2DTLSokTSzL1zt6iGPaS49",
    "DfXygSm4jCyNCybVYYK6DwvWqjKee8pbDmJGcLWNDXjh",
    "ADuUkR4vqLUMWXxW9gh6D6L8pMSawimctcNZ5pGwDcEt",
    "DttWaMuVvTiduZRnguLF7jNxTgiMBZ1hyAumKUiL2KRL",
    "3AVi9Tg9Uo68tJfuvoKvqKNWKkC5wPdSSdeBnizKZ6jT",
];

/// Minimum tip amount in lamports (1000)
pub const MIN_TIP_LAMPORTS: u64 = 1_000;

/// Jito bundle status
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BundleStatus {
    /// Bundle is being processed
    Pending,
    /// Bundle landed on chain
    Landed,
    /// Bundle failed
    Failed(String),
    /// Bundle dropped (not included)
    Dropped,
}

/// Result of bundle submission
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleResult {
    /// Bundle ID
    pub bundle_id: String,
    /// Status
    pub status: BundleStatus,
    /// Transaction signatures (if landed)
    pub signatures: Vec<String>,
    /// Slot where bundle landed (if applicable)
    pub landed_slot: Option<u64>,
}

/// Jito bundle configuration
#[derive(Debug, Clone)]
pub struct BundleConfig {
    /// Tip amount in lamports
    pub tip_lamports: u64,
    /// Block engine endpoint
    pub block_engine_url: String,
    /// API key (optional)
    pub api_key: Option<String>,
}

impl Default for BundleConfig {
    fn default() -> Self {
        Self {
            tip_lamports: 10_000, // 0.00001 SOL
            block_engine_url: "https://mainnet.block-engine.jito.wtf".to_string(),
            api_key: None,
        }
    }
}

/// Jito bundle submitter
pub struct JitoBundler {
    config: BundleConfig,
    wallet: WalletManager,
    http_client: reqwest::Client,
    /// Current tip account index (for rotation)
    tip_account_index: usize,
}

impl JitoBundler {
    /// Create a new Jito bundler
    pub fn new(wallet: WalletManager, config: BundleConfig) -> Self {
        Self {
            config,
            wallet,
            http_client: reqwest::Client::new(),
            tip_account_index: 0,
        }
    }

    /// Create with default config
    pub fn with_defaults(wallet: WalletManager, tip_lamports: u64) -> Self {
        let mut config = BundleConfig::default();
        config.tip_lamports = tip_lamports.max(MIN_TIP_LAMPORTS);
        Self::new(wallet, config)
    }

    /// Get the next tip account (rotates through available accounts)
    pub fn get_tip_account(&mut self) -> Pubkey {
        let account = JITO_TIP_ACCOUNTS[self.tip_account_index];
        self.tip_account_index = (self.tip_account_index + 1) % JITO_TIP_ACCOUNTS.len();
        Pubkey::from_str(account).expect("Invalid tip account")
    }

    /// Create a tip instruction
    pub fn create_tip_instruction(&mut self) -> Instruction {
        let tip_account = self.get_tip_account();
        system_instruction::transfer(&self.wallet.pubkey(), &tip_account, self.config.tip_lamports)
    }

    /// Build a bundle with tip
    ///
    /// IMPORTANT: The tip instruction should be in the LAST transaction of the bundle
    /// to prevent it from being stolen on network forks.
    pub fn build_bundle(
        &mut self,
        transactions: Vec<Transaction>,
        blockhash: Hash,
    ) -> Result<Vec<Transaction>> {
        if transactions.is_empty() {
            return Err(Error::Trading("Cannot create empty bundle".to_string()));
        }

        if transactions.len() > 5 {
            return Err(Error::Trading("Jito bundles limited to 5 transactions".to_string()));
        }

        let mut bundle = transactions;

        // Add tip to the last transaction
        let last_idx = bundle.len() - 1;
        let tip_ix = self.create_tip_instruction();

        // Get the last transaction's instructions and add tip
        let last_tx = &bundle[last_idx];
        let mut instructions: Vec<Instruction> = last_tx
            .message
            .instructions
            .iter()
            .filter_map(|ix| {
                let program_id = last_tx.message.account_keys[ix.program_id_index as usize];
                let accounts: Vec<_> = ix
                    .accounts
                    .iter()
                    .map(|&idx| {
                        let pubkey = last_tx.message.account_keys[idx as usize];
                        let is_signer = idx < last_tx.message.header.num_required_signatures;
                        let is_writable = idx < last_tx.message.header.num_required_signatures
                            - last_tx.message.header.num_readonly_signed_accounts
                            || (idx >= last_tx.message.header.num_required_signatures
                                && idx
                                    < last_tx.message.account_keys.len() as u8
                                        - last_tx.message.header.num_readonly_unsigned_accounts);
                        solana_sdk::instruction::AccountMeta {
                            pubkey,
                            is_signer,
                            is_writable,
                        }
                    })
                    .collect();
                Some(Instruction {
                    program_id,
                    accounts,
                    data: ix.data.clone(),
                })
            })
            .collect();

        instructions.push(tip_ix);

        // Rebuild last transaction with tip
        let new_last_tx =
            Transaction::new_with_payer(&instructions, Some(&self.wallet.pubkey()));
        bundle[last_idx] = new_last_tx;

        // Sign all transactions
        for tx in &mut bundle {
            tx.sign(&[self.wallet.keypair()], blockhash);
        }

        Ok(bundle)
    }

    /// Submit a bundle to Jito block engine
    pub async fn submit_bundle(&self, bundle: Vec<Transaction>) -> Result<BundleResult> {
        // Serialize transactions to base58
        let encoded_txs: Vec<String> = bundle
            .iter()
            .map(|tx| bs58::encode(bincode::serialize(tx).unwrap()).into_string())
            .collect();

        // Build JSON-RPC request
        let request = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "sendBundle",
            "params": [encoded_txs]
        });

        // Send to block engine
        let url = format!("{}/api/v1/bundles", self.config.block_engine_url);
        
        let mut request_builder = self.http_client.post(&url).json(&request);
        
        if let Some(ref api_key) = self.config.api_key {
            request_builder = request_builder.header("x-api-key", api_key);
        }

        let response = request_builder
            .send()
            .await
            .map_err(|e| Error::Trading(format!("Failed to submit bundle: {}", e)))?;

        let response_json: serde_json::Value = response
            .json()
            .await
            .map_err(|e| Error::Trading(format!("Failed to parse response: {}", e)))?;

        // Extract bundle ID from response
        if let Some(result) = response_json.get("result") {
            let bundle_id = result.as_str().unwrap_or("unknown").to_string();
            info!("Bundle submitted: {}", bundle_id);

            Ok(BundleResult {
                bundle_id,
                status: BundleStatus::Pending,
                signatures: bundle
                    .iter()
                    .map(|tx| tx.signatures[0].to_string())
                    .collect(),
                landed_slot: None,
            })
        } else if let Some(error) = response_json.get("error") {
            let error_msg = error.to_string();
            error!("Bundle submission failed: {}", error_msg);
            
            Ok(BundleResult {
                bundle_id: String::new(),
                status: BundleStatus::Failed(error_msg),
                signatures: vec![],
                landed_slot: None,
            })
        } else {
            Err(Error::Trading("Unexpected response from block engine".to_string()))
        }
    }

    /// Check bundle status
    pub async fn get_bundle_status(&self, bundle_id: &str) -> Result<BundleStatus> {
        let request = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "getBundleStatuses",
            "params": [[bundle_id]]
        });

        let url = format!("{}/api/v1/bundles", self.config.block_engine_url);
        
        let response = self
            .http_client
            .post(&url)
            .json(&request)
            .send()
            .await
            .map_err(|e| Error::Trading(format!("Failed to get bundle status: {}", e)))?;

        let response_json: serde_json::Value = response
            .json()
            .await
            .map_err(|e| Error::Trading(format!("Failed to parse response: {}", e)))?;

        if let Some(result) = response_json.get("result") {
            if let Some(statuses) = result.get("value").and_then(|v| v.as_array()) {
                if let Some(status) = statuses.first() {
                    let confirmation_status = status
                        .get("confirmation_status")
                        .and_then(|s| s.as_str())
                        .unwrap_or("unknown");

                    return Ok(match confirmation_status {
                        "confirmed" | "finalized" => BundleStatus::Landed,
                        "processed" => BundleStatus::Pending,
                        _ => BundleStatus::Dropped,
                    });
                }
            }
        }

        Ok(BundleStatus::Pending)
    }

    /// Submit and wait for bundle to land
    pub async fn submit_and_confirm(
        &self,
        bundle: Vec<Transaction>,
        timeout_secs: u64,
    ) -> Result<BundleResult> {
        let mut result = self.submit_bundle(bundle).await?;

        if matches!(result.status, BundleStatus::Failed(_)) {
            return Ok(result);
        }

        let start = std::time::Instant::now();
        let timeout = std::time::Duration::from_secs(timeout_secs);

        while start.elapsed() < timeout {
            tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

            let status = self.get_bundle_status(&result.bundle_id).await?;
            result.status = status.clone();

            match status {
                BundleStatus::Landed => {
                    info!("Bundle landed: {}", result.bundle_id);
                    return Ok(result);
                }
                BundleStatus::Failed(ref msg) => {
                    warn!("Bundle failed: {}", msg);
                    return Ok(result);
                }
                BundleStatus::Dropped => {
                    warn!("Bundle dropped: {}", result.bundle_id);
                    return Ok(result);
                }
                BundleStatus::Pending => {
                    debug!("Bundle pending: {}", result.bundle_id);
                }
            }
        }

        result.status = BundleStatus::Dropped;
        Ok(result)
    }

    /// Get current tip amount
    pub fn tip_amount(&self) -> u64 {
        self.config.tip_lamports
    }

    /// Set tip amount
    pub fn set_tip_amount(&mut self, lamports: u64) {
        self.config.tip_lamports = lamports.max(MIN_TIP_LAMPORTS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tip_accounts_valid() {
        for account in JITO_TIP_ACCOUNTS {
            let result = Pubkey::from_str(account);
            assert!(result.is_ok(), "Invalid tip account: {}", account);
        }
    }

    #[test]
    fn test_min_tip() {
        assert_eq!(MIN_TIP_LAMPORTS, 1_000);
    }
}
