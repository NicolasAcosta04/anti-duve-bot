//! Solana RPC client wrapper with retry logic and connection management

use crate::config::RpcSettings;
use crate::{Error, Result};
use backoff::ExponentialBackoff;
use solana_client::nonblocking::rpc_client::RpcClient;
use solana_client::rpc_config::{RpcAccountInfoConfig, RpcSendTransactionConfig};
use solana_sdk::account::Account;
use solana_sdk::commitment_config::{CommitmentConfig, CommitmentLevel};
use solana_sdk::hash::Hash;
use solana_sdk::pubkey::Pubkey;
use solana_sdk::signature::Signature;
use solana_sdk::transaction::Transaction;
use solana_transaction_status::UiTransactionEncoding;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, error, info, warn};

/// Wrapper around Solana RPC client with retry logic
pub struct SolanaRpcClient {
    client: Arc<RpcClient>,
    settings: RpcSettings,
}

impl SolanaRpcClient {
    /// Create a new RPC client from settings
    pub fn new(settings: &RpcSettings) -> Result<Self> {
        let commitment = CommitmentConfig {
            commitment: CommitmentLevel::from_str(&settings.commitment).unwrap_or(CommitmentLevel::Confirmed),
        };

        let client = RpcClient::new_with_timeout_and_commitment(
            settings.endpoint.clone(),
            Duration::from_secs(settings.timeout_secs),
            commitment,
        );

        Ok(Self {
            client: Arc::new(client),
            settings: settings.clone(),
        })
    }

    /// Get the underlying RPC client
    pub fn inner(&self) -> &RpcClient {
        &self.client
    }

    /// Get SOL balance for an account
    pub async fn get_sol_balance(&self, pubkey: &Pubkey) -> Result<f64> {
        let balance = self.with_retry(|| async {
            self.client.get_balance(pubkey).await
        }).await?;

        Ok(balance as f64 / 1_000_000_000.0)
    }

    /// Get SOL balance in lamports
    pub async fn get_balance_lamports(&self, pubkey: &Pubkey) -> Result<u64> {
        self.with_retry(|| async {
            self.client.get_balance(pubkey).await
        }).await
        .map_err(|e| Error::Rpc(e.to_string()))
    }

    /// Get account info
    pub async fn get_account(&self, pubkey: &Pubkey) -> Result<Option<Account>> {
        let config = RpcAccountInfoConfig {
            encoding: Some(solana_account_decoder::UiAccountEncoding::Base64),
            commitment: Some(self.client.commitment()),
            ..Default::default()
        };

        self.with_retry(|| async {
            self.client.get_account_with_config(pubkey, config.clone()).await
        })
        .await
        .map(|response| response.value)
        .map_err(|e| Error::Rpc(e.to_string()))
    }

    /// Get multiple accounts
    pub async fn get_multiple_accounts(&self, pubkeys: &[Pubkey]) -> Result<Vec<Option<Account>>> {
        self.with_retry(|| async {
            self.client.get_multiple_accounts(pubkeys).await
        })
        .await
        .map_err(|e| Error::Rpc(e.to_string()))
    }

    /// Get recent blockhash
    pub async fn get_latest_blockhash(&self) -> Result<Hash> {
        self.with_retry(|| async {
            self.client.get_latest_blockhash().await
        })
        .await
        .map_err(|e| Error::Rpc(e.to_string()))
    }

    /// Send a transaction
    pub async fn send_transaction(&self, transaction: &Transaction) -> Result<Signature> {
        let config = RpcSendTransactionConfig {
            skip_preflight: false,
            preflight_commitment: Some(CommitmentLevel::Confirmed),
            encoding: Some(UiTransactionEncoding::Base64),
            max_retries: Some(self.settings.max_retries as usize),
            ..Default::default()
        };

        self.with_retry(|| async {
            self.client
                .send_transaction_with_config(transaction, config.clone())
                .await
        })
        .await
        .map_err(|e| Error::Rpc(e.to_string()))
    }

    /// Send and confirm a transaction
    pub async fn send_and_confirm_transaction(
        &self,
        transaction: &Transaction,
    ) -> Result<Signature> {
        self.with_retry(|| async {
            self.client
                .send_and_confirm_transaction(transaction)
                .await
        })
        .await
        .map_err(|e| Error::Rpc(e.to_string()))
    }

    /// Confirm a transaction
    pub async fn confirm_transaction(&self, signature: &Signature) -> Result<bool> {
        self.with_retry(|| async {
            self.client.confirm_transaction(signature).await
        })
        .await
        .map_err(|e| Error::Rpc(e.to_string()))
    }

    /// Get token accounts by owner
    pub async fn get_token_accounts_by_owner(
        &self,
        owner: &Pubkey,
    ) -> Result<Vec<(Pubkey, Account)>> {
        use solana_client::rpc_request::TokenAccountsFilter;
        use solana_account_decoder::UiAccountData;
        
        self.with_retry(|| async {
            self.client
                .get_token_accounts_by_owner(owner, TokenAccountsFilter::ProgramId(spl_token::id()))
                .await
        })
        .await
        .map(|accounts| {
            accounts
                .into_iter()
                .filter_map(|account| {
                    let pubkey = Pubkey::from_str(&account.pubkey).ok()?;
                    let data = match &account.account.data {
                        UiAccountData::Binary(data, _) => {
                            base64::Engine::decode(
                                &base64::engine::general_purpose::STANDARD,
                                data,
                            ).ok()?
                        }
                        _ => return None,
                    };
                    Some((
                        pubkey,
                        Account {
                            lamports: account.account.lamports,
                            data,
                            owner: Pubkey::from_str(&account.account.owner).unwrap_or_default(),
                            executable: account.account.executable,
                            rent_epoch: account.account.rent_epoch,
                        },
                    ))
                })
                .collect()
        })
        .map_err(|e| Error::Rpc(e.to_string()))
    }

    /// Get token supply
    pub async fn get_token_supply(&self, mint: &Pubkey) -> Result<u64> {
        self.with_retry(|| async {
            self.client.get_token_supply(mint).await
        })
        .await
        .map(|supply| supply.ui_amount.map(|a| (a * 1e9) as u64).unwrap_or(0))
        .map_err(|e| Error::Rpc(e.to_string()))
    }

    /// Get token largest accounts (top holders)
    pub async fn get_token_largest_accounts(&self, mint: &Pubkey) -> Result<Vec<(Pubkey, u64)>> {
        self.with_retry(|| async {
            self.client.get_token_largest_accounts(mint).await
        })
        .await
        .map(|accounts| {
            accounts
                .into_iter()
                .filter_map(|account| {
                    let pubkey = Pubkey::from_str(&account.address).ok()?;
                    let amount: u64 = account.amount.ui_amount.map(|a| (a * 1e9) as u64).unwrap_or(0);
                    Some((pubkey, amount))
                })
                .collect()
        })
        .map_err(|e| Error::Rpc(e.to_string()))
    }

    /// Execute a function with exponential backoff retry
    async fn with_retry<F, Fut, T>(&self, f: F) -> std::result::Result<T, solana_client::client_error::ClientError>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = std::result::Result<T, solana_client::client_error::ClientError>>,
    {
        let max_retries = self.settings.max_retries;
        let mut delay = Duration::from_millis(500);
        let max_delay = Duration::from_secs(10);

        for attempt in 1..=max_retries {
            match f().await {
                Ok(result) => return Ok(result),
                Err(e) => {
                    if attempt >= max_retries {
                        error!("RPC request failed after {} attempts: {}", attempt, e);
                        return Err(e);
                    } else {
                        warn!("RPC request failed (attempt {}), retrying in {:?}: {}", attempt, delay, e);
                        tokio::time::sleep(delay).await;
                        delay = (delay * 2).min(max_delay);
                    }
                }
            }
        }
        
        // This shouldn't be reached, but satisfy the compiler
        f().await
    }
}

impl Clone for SolanaRpcClient {
    fn clone(&self) -> Self {
        Self {
            client: Arc::clone(&self.client),
            settings: self.settings.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_settings() -> RpcSettings {
        RpcSettings {
            endpoint: "https://api.mainnet-beta.solana.com".to_string(),
            ws_endpoint: None,
            timeout_secs: 30,
            max_retries: 3,
            commitment: "confirmed".to_string(),
        }
    }

    #[test]
    fn test_client_creation() {
        let settings = test_settings();
        let client = SolanaRpcClient::new(&settings);
        assert!(client.is_ok());
    }
}
