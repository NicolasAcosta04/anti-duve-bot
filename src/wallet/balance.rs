//! Balance tracking for wallet and token accounts

use crate::rpc::SolanaRpcClient;
use crate::Result;
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;
use std::collections::HashMap;

/// Token balance information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenBalance {
    /// Token mint address
    pub mint: Pubkey,
    /// Token account address
    pub token_account: Pubkey,
    /// Token balance (in smallest units)
    pub amount: u64,
    /// Token decimals
    pub decimals: u8,
    /// UI amount (human readable)
    pub ui_amount: f64,
}

/// Complete wallet balance information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletBalance {
    /// Wallet address
    pub address: Pubkey,
    /// SOL balance in lamports
    pub sol_lamports: u64,
    /// SOL balance in SOL
    pub sol_balance: f64,
    /// Token balances
    pub tokens: Vec<TokenBalance>,
}

impl WalletBalance {
    /// Get balance for a specific token
    pub fn get_token(&self, mint: &Pubkey) -> Option<&TokenBalance> {
        self.tokens.iter().find(|t| &t.mint == mint)
    }

    /// Check if wallet has any of a specific token
    pub fn has_token(&self, mint: &Pubkey) -> bool {
        self.tokens.iter().any(|t| &t.mint == mint && t.amount > 0)
    }

    /// Get total estimated value in SOL (requires price data)
    pub fn total_value_sol(&self, prices: &HashMap<Pubkey, f64>) -> f64 {
        let token_value: f64 = self
            .tokens
            .iter()
            .filter_map(|t| prices.get(&t.mint).map(|p| t.ui_amount * p))
            .sum();

        self.sol_balance + token_value
    }
}

/// Balance tracker that monitors wallet balances
pub struct BalanceTracker {
    rpc_client: SolanaRpcClient,
    /// Cached balances
    cache: HashMap<Pubkey, WalletBalance>,
}

impl BalanceTracker {
    /// Create a new balance tracker
    pub fn new(rpc_client: SolanaRpcClient) -> Self {
        Self {
            rpc_client,
            cache: HashMap::new(),
        }
    }

    /// Get SOL balance for a wallet
    pub async fn get_sol_balance(&self, wallet: &Pubkey) -> Result<f64> {
        self.rpc_client.get_sol_balance(wallet).await
    }

    /// Get full balance information for a wallet
    pub async fn get_wallet_balance(&mut self, wallet: &Pubkey) -> Result<WalletBalance> {
        // Get SOL balance
        let sol_lamports = self.rpc_client.get_balance_lamports(wallet).await?;
        let sol_balance = sol_lamports as f64 / 1_000_000_000.0;

        // Get token accounts
        let token_accounts = self.rpc_client.get_token_accounts_by_owner(wallet).await?;

        let mut tokens = Vec::new();
        for (token_account, account) in token_accounts {
            // Parse SPL token account data
            if account.data.len() >= 72 {
                // SPL Token account layout:
                // 0-32: mint
                // 32-64: owner
                // 64-72: amount (u64 LE)
                let mint = Pubkey::try_from(&account.data[0..32]).unwrap_or_default();
                let amount = u64::from_le_bytes(
                    account.data[64..72]
                        .try_into()
                        .unwrap_or([0u8; 8]),
                );

                // Default decimals (would need to fetch from mint for accuracy)
                let decimals = 9u8;
                let ui_amount = amount as f64 / 10f64.powi(decimals as i32);

                if amount > 0 {
                    tokens.push(TokenBalance {
                        mint,
                        token_account,
                        amount,
                        decimals,
                        ui_amount,
                    });
                }
            }
        }

        let balance = WalletBalance {
            address: *wallet,
            sol_lamports,
            sol_balance,
            tokens,
        };

        // Update cache
        self.cache.insert(*wallet, balance.clone());

        Ok(balance)
    }

    /// Get cached balance (if available)
    pub fn get_cached(&self, wallet: &Pubkey) -> Option<&WalletBalance> {
        self.cache.get(wallet)
    }

    /// Check if wallet has enough SOL for a transaction
    pub async fn has_enough_sol(&self, wallet: &Pubkey, amount_sol: f64) -> Result<bool> {
        let balance = self.get_sol_balance(wallet).await?;
        // Leave some for fees
        Ok(balance > amount_sol + 0.01)
    }

    /// Get token balance for a specific mint
    pub async fn get_token_balance(&mut self, wallet: &Pubkey, mint: &Pubkey) -> Result<u64> {
        let balance = self.get_wallet_balance(wallet).await?;
        Ok(balance
            .get_token(mint)
            .map(|t| t.amount)
            .unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wallet_balance_has_token() {
        let mint = Pubkey::new_unique();
        let balance = WalletBalance {
            address: Pubkey::new_unique(),
            sol_lamports: 1_000_000_000,
            sol_balance: 1.0,
            tokens: vec![TokenBalance {
                mint,
                token_account: Pubkey::new_unique(),
                amount: 1000,
                decimals: 9,
                ui_amount: 0.000001,
            }],
        };

        assert!(balance.has_token(&mint));
        assert!(!balance.has_token(&Pubkey::new_unique()));
    }
}
