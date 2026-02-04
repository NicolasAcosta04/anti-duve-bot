//! Wallet tracker for monitoring known "duve" wallets
//!
//! Tracks wallets that are known to bundle tokens and dump,
//! and provides alerts when they interact with tokens.

use crate::rpc::SolanaRpcClient;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock};
use tracing::{debug, info, warn};

/// Wallet activity type
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum WalletActivity {
    /// Wallet bought a token
    Buy {
        mint: Pubkey,
        amount_sol: f64,
        token_amount: u64,
    },
    /// Wallet sold a token
    Sell {
        mint: Pubkey,
        amount_sol: f64,
        token_amount: u64,
    },
    /// Wallet created a token
    CreateToken { mint: Pubkey },
    /// Wallet transferred tokens
    Transfer {
        mint: Pubkey,
        to: Pubkey,
        amount: u64,
    },
}

/// Event from wallet tracker
#[derive(Debug, Clone)]
pub struct WalletEvent {
    /// Wallet that triggered the event
    pub wallet: Pubkey,
    /// Activity type
    pub activity: WalletActivity,
    /// Transaction signature
    pub signature: String,
    /// Timestamp
    pub timestamp: i64,
    /// Wallet category/tag
    pub category: Option<String>,
}

/// Tracked wallet information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackedWallet {
    /// Wallet address
    pub address: Pubkey,
    /// Human-readable label
    pub label: Option<String>,
    /// Category (e.g., "bundler", "sniper", "whale")
    pub category: String,
    /// Notes about this wallet
    pub notes: Option<String>,
    /// When this wallet was added
    pub added_at: i64,
    /// Number of tokens this wallet has rugged
    pub rug_count: u32,
    /// Alert on any activity
    pub alert_all: bool,
}

impl TrackedWallet {
    /// Create a new tracked wallet
    pub fn new(address: Pubkey, category: impl Into<String>) -> Self {
        Self {
            address,
            label: None,
            category: category.into(),
            notes: None,
            added_at: chrono::Utc::now().timestamp(),
            rug_count: 0,
            alert_all: true,
        }
    }

    /// Create a duve bundler wallet
    pub fn duve_bundler(address: Pubkey) -> Self {
        Self::new(address, "duve_bundler")
    }
}

/// Wallet tracker that monitors tracked wallets for activity
pub struct WalletTracker {
    /// Tracked wallets
    wallets: Arc<RwLock<HashMap<Pubkey, TrackedWallet>>>,
    /// Set of tracked addresses for quick lookup
    tracked_set: Arc<RwLock<HashSet<Pubkey>>>,
    /// RPC client
    rpc_client: SolanaRpcClient,
    /// Event sender
    event_tx: Option<mpsc::Sender<WalletEvent>>,
}

impl WalletTracker {
    /// Create a new wallet tracker
    pub fn new(rpc_client: SolanaRpcClient) -> Self {
        Self {
            wallets: Arc::new(RwLock::new(HashMap::new())),
            tracked_set: Arc::new(RwLock::new(HashSet::new())),
            rpc_client,
            event_tx: None,
        }
    }

    /// Set the event channel for receiving wallet activity events
    pub fn set_event_channel(&mut self, tx: mpsc::Sender<WalletEvent>) {
        self.event_tx = Some(tx);
    }

    /// Add a wallet to track
    pub async fn add_wallet(&self, wallet: TrackedWallet) {
        let address = wallet.address;
        self.wallets.write().await.insert(address, wallet);
        self.tracked_set.write().await.insert(address);
        info!("Added tracked wallet: {}", address);
    }

    /// Add multiple wallets from address strings
    pub async fn add_wallets_from_strings(&self, addresses: &[String], category: &str) {
        for addr in addresses {
            if let Ok(pubkey) = addr.parse::<Pubkey>() {
                let wallet = TrackedWallet::new(pubkey, category);
                self.add_wallet(wallet).await;
            } else {
                warn!("Invalid wallet address: {}", addr);
            }
        }
    }

    /// Remove a tracked wallet
    pub async fn remove_wallet(&self, address: &Pubkey) {
        self.wallets.write().await.remove(address);
        self.tracked_set.write().await.remove(address);
        info!("Removed tracked wallet: {}", address);
    }

    /// Check if an address is tracked
    pub async fn is_tracked(&self, address: &Pubkey) -> bool {
        self.tracked_set.read().await.contains(address)
    }

    /// Check multiple addresses and return which ones are tracked
    pub async fn find_tracked(&self, addresses: &[Pubkey]) -> Vec<Pubkey> {
        let set = self.tracked_set.read().await;
        addresses
            .iter()
            .filter(|a| set.contains(a))
            .copied()
            .collect()
    }

    /// Get all tracked wallets
    pub async fn get_all_wallets(&self) -> Vec<TrackedWallet> {
        self.wallets.read().await.values().cloned().collect()
    }

    /// Get tracked wallet info
    pub async fn get_wallet(&self, address: &Pubkey) -> Option<TrackedWallet> {
        self.wallets.read().await.get(address).cloned()
    }

    /// Get count of tracked wallets
    pub async fn count(&self) -> usize {
        self.tracked_set.read().await.len()
    }

    /// Process a transaction to detect tracked wallet activity
    pub async fn process_transaction(
        &self,
        signature: &str,
        accounts: &[Pubkey],
        logs: &[String],
    ) -> Vec<WalletEvent> {
        let mut events = Vec::new();
        let tracked = self.find_tracked(accounts).await;

        if tracked.is_empty() {
            return events;
        }

        // Parse logs to determine activity type
        let activity = self.parse_activity_from_logs(logs, accounts);

        for wallet in tracked {
            if let Some(activity) = activity.clone() {
                let wallet_info = self.get_wallet(&wallet).await;
                let event = WalletEvent {
                    wallet,
                    activity,
                    signature: signature.to_string(),
                    timestamp: chrono::Utc::now().timestamp(),
                    category: wallet_info.map(|w| w.category),
                };

                // Send event if channel is configured
                if let Some(tx) = &self.event_tx {
                    let _ = tx.send(event.clone()).await;
                }

                events.push(event);
            }
        }

        events
    }

    /// Parse activity type from transaction logs
    fn parse_activity_from_logs(
        &self,
        logs: &[String],
        accounts: &[Pubkey],
    ) -> Option<WalletActivity> {
        // Look for Pump.fun specific log patterns
        for log in logs {
            let log_lower = log.to_lowercase();

            // Pump.fun buy instruction
            if log_lower.contains("buy") && log_lower.contains("pump") {
                // Would need to parse actual amounts from instruction data
                return Some(WalletActivity::Buy {
                    mint: accounts.get(1).copied().unwrap_or_default(),
                    amount_sol: 0.0, // Would parse from instruction
                    token_amount: 0,
                });
            }

            // Pump.fun sell instruction
            if log_lower.contains("sell") && log_lower.contains("pump") {
                return Some(WalletActivity::Sell {
                    mint: accounts.get(1).copied().unwrap_or_default(),
                    amount_sol: 0.0,
                    token_amount: 0,
                });
            }

            // Token creation
            if log_lower.contains("create") && log_lower.contains("initialize") {
                return Some(WalletActivity::CreateToken {
                    mint: accounts.get(0).copied().unwrap_or_default(),
                });
            }
        }

        None
    }

    /// Check if any tracked wallets hold a specific token
    pub async fn check_token_holders(&self, mint: &Pubkey) -> Result<Vec<(Pubkey, u64)>> {
        let largest_accounts = self.rpc_client.get_token_largest_accounts(mint).await?;
        let tracked = self.tracked_set.read().await;

        let mut tracked_holders = Vec::new();
        for (account, balance) in largest_accounts {
            // Note: account here is the token account, not the owner
            // Would need to resolve owner from token account
            if tracked.contains(&account) {
                tracked_holders.push((account, balance));
            }
        }

        Ok(tracked_holders)
    }

    /// Export tracked wallets to JSON
    pub async fn export_json(&self) -> Result<String> {
        let wallets = self.get_all_wallets().await;
        serde_json::to_string_pretty(&wallets).map_err(|e| Error::Serialization(e))
    }

    /// Import tracked wallets from JSON
    pub async fn import_json(&self, json: &str) -> Result<usize> {
        let wallets: Vec<TrackedWallet> =
            serde_json::from_str(json).map_err(|e| Error::Serialization(e))?;

        let count = wallets.len();
        for wallet in wallets {
            self.add_wallet(wallet).await;
        }

        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tracked_wallet_creation() {
        let pubkey = Pubkey::new_unique();
        let wallet = TrackedWallet::duve_bundler(pubkey);
        assert_eq!(wallet.address, pubkey);
        assert_eq!(wallet.category, "duve_bundler");
    }
}
