//! Pump.fun trading implementation
//!
//! Handles buying and selling tokens on the Pump.fun bonding curve.
//!
//! References:
//! - Program ID: 6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P
//! - IDL: https://github.com/s6nqou/pump-anchor

use crate::programs::pumpfun_program_id;
use crate::rpc::SolanaRpcClient;
use crate::wallet::WalletManager;
use crate::{Error, Result};
use borsh::{BorshDeserialize, BorshSerialize};
use serde::{Deserialize, Serialize};
use solana_sdk::instruction::{AccountMeta, Instruction};
use solana_sdk::pubkey::Pubkey;
use solana_sdk::signature::Signature;
use solana_sdk::system_program;
use solana_sdk::transaction::Transaction;
use std::str::FromStr;

/// Pump.fun program ID
pub const PUMP_FUN_PROGRAM_ID: &str = "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P";

/// Fee recipient for Pump.fun
pub const PUMP_FUN_FEE_RECIPIENT: &str = "CebN5WGQ4jvEPvsVU4EoHEpgzq1VV7AbicfhtW4xC9iM";

/// Bonding curve account data
#[derive(Debug, Clone, BorshSerialize, BorshDeserialize)]
pub struct BondingCurveAccount {
    /// Virtual token reserves
    pub virtual_token_reserves: u64,
    /// Virtual SOL reserves
    pub virtual_sol_reserves: u64,
    /// Real token reserves
    pub real_token_reserves: u64,
    /// Real SOL reserves
    pub real_sol_reserves: u64,
    /// Token total supply
    pub token_total_supply: u64,
    /// Whether the bonding curve is complete
    pub complete: bool,
}

impl BondingCurveAccount {
    /// Parse from account data
    pub fn from_bytes(data: &[u8]) -> Result<Self> {
        // Skip 8-byte discriminator
        if data.len() < 8 {
            return Err(Error::Parse("Data too short for bonding curve".to_string()));
        }
        Self::try_from_slice(&data[8..])
            .map_err(|e| Error::Parse(format!("Failed to parse bonding curve: {}", e)))
    }

    /// Calculate the price in SOL for buying a given amount of tokens
    pub fn calculate_buy_price(&self, token_amount: u64) -> u64 {
        if self.virtual_token_reserves == 0 {
            return 0;
        }

        // Constant product formula: x * y = k
        // When buying tokens, we're reducing token reserves and increasing SOL reserves
        let new_token_reserves = self.virtual_token_reserves.saturating_sub(token_amount);
        let k = self.virtual_token_reserves as u128 * self.virtual_sol_reserves as u128;
        let new_sol_reserves = k / new_token_reserves as u128;
        
        (new_sol_reserves as u64).saturating_sub(self.virtual_sol_reserves)
    }

    /// Calculate tokens received for a given SOL amount
    pub fn calculate_tokens_for_sol(&self, sol_amount: u64) -> u64 {
        if self.virtual_sol_reserves == 0 {
            return 0;
        }

        let k = self.virtual_token_reserves as u128 * self.virtual_sol_reserves as u128;
        let new_sol_reserves = self.virtual_sol_reserves as u128 + sol_amount as u128;
        let new_token_reserves = k / new_sol_reserves;
        
        self.virtual_token_reserves.saturating_sub(new_token_reserves as u64)
    }

    /// Calculate SOL received for selling tokens
    pub fn calculate_sell_price(&self, token_amount: u64) -> u64 {
        if self.virtual_token_reserves == 0 {
            return 0;
        }

        let k = self.virtual_token_reserves as u128 * self.virtual_sol_reserves as u128;
        let new_token_reserves = self.virtual_token_reserves as u128 + token_amount as u128;
        let new_sol_reserves = k / new_token_reserves;
        
        self.virtual_sol_reserves.saturating_sub(new_sol_reserves as u64)
    }

    /// Get the current price per token in SOL (lamports)
    pub fn current_price_lamports(&self) -> u64 {
        if self.virtual_token_reserves == 0 {
            return 0;
        }
        // Price = SOL reserves / token reserves
        (self.virtual_sol_reserves as u128 * 1_000_000_000 / self.virtual_token_reserves as u128) as u64
    }

    /// Get bonding curve progress (0-100%)
    pub fn progress_percentage(&self) -> f64 {
        let initial_token_reserves = self.token_total_supply;
        if initial_token_reserves == 0 {
            return 0.0;
        }
        let sold = initial_token_reserves.saturating_sub(self.real_token_reserves);
        (sold as f64 / initial_token_reserves as f64) * 100.0
    }
}

/// Pump.fun instruction discriminators
#[derive(Debug, Clone, Copy)]
pub enum PumpInstruction {
    /// Buy tokens from bonding curve
    Buy = 0x66063d1201daebea,
    /// Sell tokens to bonding curve
    Sell = 0x33e685a4017f83ad,
}

/// Buy instruction data
#[derive(Debug, Clone, BorshSerialize, BorshDeserialize)]
pub struct BuyInstructionData {
    /// Instruction discriminator
    pub discriminator: [u8; 8],
    /// Amount of tokens to buy
    pub amount: u64,
    /// Maximum SOL to spend
    pub max_sol_cost: u64,
}

/// Sell instruction data
#[derive(Debug, Clone, BorshSerialize, BorshDeserialize)]
pub struct SellInstructionData {
    /// Instruction discriminator
    pub discriminator: [u8; 8],
    /// Amount of tokens to sell
    pub amount: u64,
    /// Minimum SOL to receive
    pub min_sol_output: u64,
}

/// Result of a Pump.fun trade
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeResult {
    /// Transaction signature
    pub signature: String,
    /// Token mint
    pub mint: Pubkey,
    /// Trade direction
    pub direction: TradeDirection,
    /// Amount of tokens traded
    pub token_amount: u64,
    /// Amount of SOL traded
    pub sol_amount: u64,
    /// Whether the trade was successful
    pub success: bool,
    /// Error message if failed
    pub error: Option<String>,
}

/// Trade direction
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum TradeDirection {
    Buy,
    Sell,
}

/// Pump.fun trader
pub struct PumpfunTrader {
    rpc_client: SolanaRpcClient,
    wallet: WalletManager,
    /// Default slippage in basis points (100 = 1%)
    slippage_bps: u16,
    /// Priority fee in lamports
    priority_fee: u64,
}

impl PumpfunTrader {
    /// Create a new Pump.fun trader
    pub fn new(
        rpc_client: SolanaRpcClient,
        wallet: WalletManager,
        slippage_bps: u16,
        priority_fee: u64,
    ) -> Self {
        Self {
            rpc_client,
            wallet,
            slippage_bps,
            priority_fee,
        }
    }

    /// Get the bonding curve PDA for a token
    pub fn get_bonding_curve_pda(mint: &Pubkey) -> (Pubkey, u8) {
        Pubkey::find_program_address(
            &[b"bonding-curve", mint.as_ref()],
            &pumpfun_program_id(),
        )
    }

    /// Get the associated bonding curve token account
    pub fn get_bonding_curve_token_account(bonding_curve: &Pubkey, mint: &Pubkey) -> Pubkey {
        spl_associated_token_account::get_associated_token_address(bonding_curve, mint)
    }

    /// Fetch bonding curve data for a token
    pub async fn get_bonding_curve(&self, mint: &Pubkey) -> Result<BondingCurveAccount> {
        let (bonding_curve_pda, _) = Self::get_bonding_curve_pda(mint);
        
        let account = self
            .rpc_client
            .get_account(&bonding_curve_pda)
            .await?
            .ok_or_else(|| Error::Trading("Bonding curve not found".to_string()))?;

        BondingCurveAccount::from_bytes(&account.data)
    }

    /// Build a buy instruction
    pub fn build_buy_instruction(
        &self,
        mint: &Pubkey,
        token_amount: u64,
        max_sol_cost: u64,
    ) -> Result<Instruction> {
        let (bonding_curve, _) = Self::get_bonding_curve_pda(mint);
        let bonding_curve_token = Self::get_bonding_curve_token_account(&bonding_curve, mint);
        let user_token_account = spl_associated_token_account::get_associated_token_address(
            &self.wallet.pubkey(),
            mint,
        );

        let fee_recipient = Pubkey::from_str(PUMP_FUN_FEE_RECIPIENT)
            .map_err(|e| Error::Parse(format!("Invalid fee recipient: {}", e)))?;

        // Build instruction data
        let data = BuyInstructionData {
            discriminator: 0x66063d1201daebea_u64.to_le_bytes(),
            amount: token_amount,
            max_sol_cost,
        };

        let accounts = vec![
            AccountMeta::new_readonly(pumpfun_program_id(), false), // Global
            AccountMeta::new(fee_recipient, false),                 // Fee recipient
            AccountMeta::new_readonly(*mint, false),                // Mint
            AccountMeta::new(bonding_curve, false),                 // Bonding curve
            AccountMeta::new(bonding_curve_token, false),           // Bonding curve token account
            AccountMeta::new(user_token_account, false),            // User token account
            AccountMeta::new(self.wallet.pubkey(), true),           // User (signer)
            AccountMeta::new_readonly(system_program::id(), false), // System program
            AccountMeta::new_readonly(spl_token::id(), false),      // Token program
            AccountMeta::new_readonly(solana_sdk::sysvar::rent::id(), false), // Rent
            AccountMeta::new_readonly(pumpfun_program_id(), false), // Event authority
            AccountMeta::new_readonly(pumpfun_program_id(), false), // Program
        ];

        Ok(Instruction {
            program_id: pumpfun_program_id(),
            accounts,
            data: borsh::to_vec(&data).map_err(|e| Error::Parse(e.to_string()))?,
        })
    }

    /// Build a sell instruction
    pub fn build_sell_instruction(
        &self,
        mint: &Pubkey,
        token_amount: u64,
        min_sol_output: u64,
    ) -> Result<Instruction> {
        let (bonding_curve, _) = Self::get_bonding_curve_pda(mint);
        let bonding_curve_token = Self::get_bonding_curve_token_account(&bonding_curve, mint);
        let user_token_account = spl_associated_token_account::get_associated_token_address(
            &self.wallet.pubkey(),
            mint,
        );

        let fee_recipient = Pubkey::from_str(PUMP_FUN_FEE_RECIPIENT)
            .map_err(|e| Error::Parse(format!("Invalid fee recipient: {}", e)))?;

        let data = SellInstructionData {
            discriminator: 0x33e685a4017f83ad_u64.to_le_bytes(),
            amount: token_amount,
            min_sol_output,
        };

        let accounts = vec![
            AccountMeta::new_readonly(pumpfun_program_id(), false), // Global
            AccountMeta::new(fee_recipient, false),                 // Fee recipient
            AccountMeta::new_readonly(*mint, false),                // Mint
            AccountMeta::new(bonding_curve, false),                 // Bonding curve
            AccountMeta::new(bonding_curve_token, false),           // Bonding curve token account
            AccountMeta::new(user_token_account, false),            // User token account
            AccountMeta::new(self.wallet.pubkey(), true),           // User (signer)
            AccountMeta::new_readonly(system_program::id(), false), // System program
            AccountMeta::new_readonly(spl_associated_token_account::id(), false), // ATA program
            AccountMeta::new_readonly(spl_token::id(), false),      // Token program
            AccountMeta::new_readonly(pumpfun_program_id(), false), // Event authority
            AccountMeta::new_readonly(pumpfun_program_id(), false), // Program
        ];

        Ok(Instruction {
            program_id: pumpfun_program_id(),
            accounts,
            data: borsh::to_vec(&data).map_err(|e| Error::Parse(e.to_string()))?,
        })
    }

    /// Buy tokens with SOL
    pub async fn buy(&self, mint: &Pubkey, sol_amount: u64) -> Result<TradeResult> {
        // Get bonding curve to calculate tokens
        let bonding_curve = self.get_bonding_curve(mint).await?;
        let token_amount = bonding_curve.calculate_tokens_for_sol(sol_amount);

        // Apply slippage
        let max_sol_cost = sol_amount + (sol_amount * self.slippage_bps as u64 / 10000);

        // Build instruction
        let buy_ix = self.build_buy_instruction(mint, token_amount, max_sol_cost)?;

        // Get blockhash and build transaction
        let blockhash = self.rpc_client.get_latest_blockhash().await?;
        let mut tx = Transaction::new_with_payer(&[buy_ix], Some(&self.wallet.pubkey()));
        tx.sign(&[self.wallet.keypair()], blockhash);

        // Send transaction
        match self.rpc_client.send_and_confirm_transaction(&tx).await {
            Ok(signature) => Ok(TradeResult {
                signature: signature.to_string(),
                mint: *mint,
                direction: TradeDirection::Buy,
                token_amount,
                sol_amount,
                success: true,
                error: None,
            }),
            Err(e) => Ok(TradeResult {
                signature: String::new(),
                mint: *mint,
                direction: TradeDirection::Buy,
                token_amount,
                sol_amount,
                success: false,
                error: Some(e.to_string()),
            }),
        }
    }

    /// Sell tokens for SOL
    pub async fn sell(&self, mint: &Pubkey, token_amount: u64) -> Result<TradeResult> {
        // Get bonding curve to calculate SOL output
        let bonding_curve = self.get_bonding_curve(mint).await?;
        let sol_output = bonding_curve.calculate_sell_price(token_amount);

        // Apply slippage
        let min_sol_output = sol_output - (sol_output * self.slippage_bps as u64 / 10000);

        // Build instruction
        let sell_ix = self.build_sell_instruction(mint, token_amount, min_sol_output)?;

        // Get blockhash and build transaction
        let blockhash = self.rpc_client.get_latest_blockhash().await?;
        let mut tx = Transaction::new_with_payer(&[sell_ix], Some(&self.wallet.pubkey()));
        tx.sign(&[self.wallet.keypair()], blockhash);

        // Send transaction
        match self.rpc_client.send_and_confirm_transaction(&tx).await {
            Ok(signature) => Ok(TradeResult {
                signature: signature.to_string(),
                mint: *mint,
                direction: TradeDirection::Sell,
                token_amount,
                sol_amount: sol_output,
                success: true,
                error: None,
            }),
            Err(e) => Ok(TradeResult {
                signature: String::new(),
                mint: *mint,
                direction: TradeDirection::Sell,
                token_amount,
                sol_amount: sol_output,
                success: false,
                error: Some(e.to_string()),
            }),
        }
    }

    /// Sell all tokens
    pub async fn sell_all(&self, mint: &Pubkey, token_balance: u64) -> Result<TradeResult> {
        self.sell(mint, token_balance).await
    }

    /// Build transaction for Jito bundle (returns unsigned)
    pub async fn build_buy_transaction(
        &self,
        mint: &Pubkey,
        sol_amount: u64,
    ) -> Result<Transaction> {
        let bonding_curve = self.get_bonding_curve(mint).await?;
        let token_amount = bonding_curve.calculate_tokens_for_sol(sol_amount);
        let max_sol_cost = sol_amount + (sol_amount * self.slippage_bps as u64 / 10000);

        let buy_ix = self.build_buy_instruction(mint, token_amount, max_sol_cost)?;
        let blockhash = self.rpc_client.get_latest_blockhash().await?;

        Ok(Transaction::new_with_payer(&[buy_ix], Some(&self.wallet.pubkey())))
    }

    /// Build sell transaction for Jito bundle
    pub async fn build_sell_transaction(
        &self,
        mint: &Pubkey,
        token_amount: u64,
    ) -> Result<Transaction> {
        let bonding_curve = self.get_bonding_curve(mint).await?;
        let sol_output = bonding_curve.calculate_sell_price(token_amount);
        let min_sol_output = sol_output - (sol_output * self.slippage_bps as u64 / 10000);

        let sell_ix = self.build_sell_instruction(mint, token_amount, min_sol_output)?;

        Ok(Transaction::new_with_payer(&[sell_ix], Some(&self.wallet.pubkey())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bonding_curve_calculations() {
        let curve = BondingCurveAccount {
            virtual_token_reserves: 1_000_000_000_000, // 1T tokens
            virtual_sol_reserves: 30_000_000_000,      // 30 SOL
            real_token_reserves: 800_000_000_000,
            real_sol_reserves: 20_000_000_000,
            token_total_supply: 1_000_000_000_000,
            complete: false,
        };

        // Test price calculation
        let tokens_for_1_sol = curve.calculate_tokens_for_sol(1_000_000_000);
        assert!(tokens_for_1_sol > 0);

        // Test progress
        let progress = curve.progress_percentage();
        assert!(progress >= 0.0 && progress <= 100.0);
    }

    #[test]
    fn test_bonding_curve_pda() {
        let mint = Pubkey::new_unique();
        let (pda, bump) = PumpfunTrader::get_bonding_curve_pda(&mint);
        assert!(bump <= 255);
    }
}
