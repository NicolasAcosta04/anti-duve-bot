//! Snipe strategy for early entry on good tokens
//!
//! This strategy monitors new token launches and enters positions
//! based on token quality scoring.

use crate::analysis::{HolderAnalysis, TokenScore, TokenScorer, WalletTracker};
use crate::config::StrategySettings;
use crate::trading::{PumpfunTrader, TradeResult};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, info, warn};

/// Snipe opportunity detected
#[derive(Debug, Clone)]
pub struct SnipeOpportunity {
    /// Token mint
    pub mint: Pubkey,
    /// Token score
    pub score: TokenScore,
    /// Holder analysis
    pub holder_analysis: HolderAnalysis,
    /// Recommended buy amount in SOL
    pub recommended_buy_sol: f64,
    /// Time detected
    pub detected_at: i64,
    /// Whether to skip this opportunity
    pub skip: bool,
    /// Skip reason if applicable
    pub skip_reason: Option<String>,
}

/// Active position
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    /// Token mint
    pub mint: Pubkey,
    /// Entry price (SOL per token)
    pub entry_price: f64,
    /// Amount of SOL spent
    pub sol_spent: u64,
    /// Token amount held
    pub token_amount: u64,
    /// Entry timestamp
    pub entry_time: i64,
    /// Entry transaction signature
    pub entry_signature: String,
    /// Token score at entry
    pub entry_score: u32,
    /// Current unrealized PnL
    pub unrealized_pnl: f64,
    /// Take profit target (SOL)
    pub take_profit_sol: u64,
    /// Stop loss (SOL)
    pub stop_loss_sol: u64,
}

impl Position {
    /// Calculate current PnL percentage
    pub fn pnl_percentage(&self, current_value_sol: u64) -> f64 {
        if self.sol_spent == 0 {
            return 0.0;
        }
        ((current_value_sol as f64 - self.sol_spent as f64) / self.sol_spent as f64) * 100.0
    }

    /// Check if take profit is hit
    pub fn should_take_profit(&self, current_value_sol: u64) -> bool {
        current_value_sol >= self.take_profit_sol
    }

    /// Check if stop loss is hit
    pub fn should_stop_loss(&self, current_value_sol: u64) -> bool {
        current_value_sol <= self.stop_loss_sol
    }
}

/// Snipe strategy engine
pub struct SnipeStrategy {
    /// Strategy settings
    settings: StrategySettings,
    /// Token scorer
    scorer: TokenScorer,
    /// Active positions
    positions: Arc<RwLock<HashMap<Pubkey, Position>>>,
    /// Maximum positions
    max_positions: u32,
    /// Maximum SOL per trade
    max_buy_sol: f64,
}

impl SnipeStrategy {
    /// Create a new snipe strategy
    pub fn new(settings: StrategySettings, max_positions: u32, max_buy_sol: f64) -> Self {
        let scorer = TokenScorer::new(
            settings.min_score,
            settings.max_bundled_pct,
            settings.max_top_holder_pct,
        );

        Self {
            settings,
            scorer,
            positions: Arc::new(RwLock::new(HashMap::new())),
            max_positions,
            max_buy_sol,
        }
    }

    /// Evaluate a token for sniping
    pub fn evaluate(&self, score: &TokenScore, holder_analysis: &HolderAnalysis) -> SnipeOpportunity {
        let mut skip = false;
        let mut skip_reason = None;

        // Check if token passes criteria
        if !score.passes_criteria {
            skip = true;
            skip_reason = Some("Score below minimum threshold".to_string());
        }

        // Check for tracked wallets
        if !holder_analysis.tracked_wallets_found.is_empty() && self.settings.skip_tracked_wallets {
            skip = true;
            skip_reason = Some(format!(
                "Tracked wallet(s) detected: {:?}",
                holder_analysis.tracked_wallets_found
            ));
        }

        // Check bundled percentage
        if holder_analysis.bundled_percentage > self.settings.max_bundled_pct {
            skip = true;
            skip_reason = Some(format!(
                "Bundled percentage {:.1}% exceeds max {:.1}%",
                holder_analysis.bundled_percentage, self.settings.max_bundled_pct
            ));
        }

        // Check top holder
        if holder_analysis.top1_percentage > self.settings.max_top_holder_pct {
            skip = true;
            skip_reason = Some(format!(
                "Top holder {:.1}% exceeds max {:.1}%",
                holder_analysis.top1_percentage, self.settings.max_top_holder_pct
            ));
        }

        // Calculate recommended buy amount based on score
        let score_factor = score.total as f64 / 100.0;
        let recommended_buy_sol = self.max_buy_sol * score_factor;

        SnipeOpportunity {
            mint: score.mint,
            score: score.clone(),
            holder_analysis: holder_analysis.clone(),
            recommended_buy_sol,
            detected_at: chrono::Utc::now().timestamp(),
            skip,
            skip_reason,
        }
    }

    /// Check if we can open a new position
    pub async fn can_open_position(&self) -> bool {
        let positions = self.positions.read().await;
        (positions.len() as u32) < self.max_positions
    }

    /// Record a new position
    pub async fn record_position(
        &self,
        mint: Pubkey,
        sol_spent: u64,
        token_amount: u64,
        entry_score: u32,
        signature: &str,
    ) -> Result<Position> {
        if !self.can_open_position().await {
            return Err(Error::Trading("Maximum positions reached".to_string()));
        }

        let entry_price = if token_amount > 0 {
            sol_spent as f64 / token_amount as f64
        } else {
            0.0
        };

        // Calculate TP/SL based on settings
        let take_profit_sol =
            sol_spent + (sol_spent as f64 * self.settings.take_profit_pct / 100.0) as u64;
        let stop_loss_sol =
            sol_spent - (sol_spent as f64 * self.settings.stop_loss_pct / 100.0) as u64;

        let position = Position {
            mint,
            entry_price,
            sol_spent,
            token_amount,
            entry_time: chrono::Utc::now().timestamp(),
            entry_signature: signature.to_string(),
            entry_score,
            unrealized_pnl: 0.0,
            take_profit_sol,
            stop_loss_sol,
        };

        self.positions.write().await.insert(mint, position.clone());
        info!("Opened position for {}: {} SOL", mint, sol_spent as f64 / 1e9);

        Ok(position)
    }

    /// Close a position
    pub async fn close_position(&self, mint: &Pubkey) -> Option<Position> {
        self.positions.write().await.remove(mint)
    }

    /// Get a position
    pub async fn get_position(&self, mint: &Pubkey) -> Option<Position> {
        self.positions.read().await.get(mint).cloned()
    }

    /// Get all positions
    pub async fn get_all_positions(&self) -> Vec<Position> {
        self.positions.read().await.values().cloned().collect()
    }

    /// Get position count
    pub async fn position_count(&self) -> usize {
        self.positions.read().await.len()
    }

    /// Update position PnL
    pub async fn update_position_pnl(&self, mint: &Pubkey, current_value_sol: u64) {
        if let Some(position) = self.positions.write().await.get_mut(mint) {
            position.unrealized_pnl = position.pnl_percentage(current_value_sol);
        }
    }

    /// Check if any position needs exit
    pub async fn check_exits(&self, price_checker: impl Fn(&Pubkey) -> Option<u64>) -> Vec<(Pubkey, ExitReason)> {
        let positions = self.positions.read().await;
        let mut exits = Vec::new();

        for (mint, position) in positions.iter() {
            if let Some(current_value) = price_checker(mint) {
                // Check take profit
                if position.should_take_profit(current_value) {
                    exits.push((*mint, ExitReason::TakeProfit));
                    continue;
                }

                // Check stop loss
                if position.should_stop_loss(current_value) {
                    exits.push((*mint, ExitReason::StopLoss));
                    continue;
                }

                // Check max hold time
                if self.settings.max_hold_time_secs > 0 {
                    let held_for =
                        chrono::Utc::now().timestamp() - position.entry_time;
                    if held_for > self.settings.max_hold_time_secs as i64 {
                        exits.push((*mint, ExitReason::MaxHoldTime));
                    }
                }
            }
        }

        exits
    }
}

/// Reason for exiting a position
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitReason {
    /// Take profit target hit
    TakeProfit,
    /// Stop loss triggered
    StopLoss,
    /// Maximum hold time exceeded
    MaxHoldTime,
    /// Tracked wallet activity detected
    TrackedWalletActivity,
    /// Manual exit
    Manual,
}

impl std::fmt::Display for ExitReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExitReason::TakeProfit => write!(f, "Take Profit"),
            ExitReason::StopLoss => write!(f, "Stop Loss"),
            ExitReason::MaxHoldTime => write!(f, "Max Hold Time"),
            ExitReason::TrackedWalletActivity => write!(f, "Tracked Wallet Activity"),
            ExitReason::Manual => write!(f, "Manual"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_settings() -> StrategySettings {
        StrategySettings {
            min_score: 60,
            max_bundled_pct: 25.0,
            max_top_holder_pct: 20.0,
            take_profit_pct: 100.0,
            stop_loss_pct: 50.0,
            max_hold_time_secs: 0,
            skip_tracked_wallets: true,
        }
    }

    #[test]
    fn test_position_pnl() {
        let position = Position {
            mint: Pubkey::new_unique(),
            entry_price: 0.001,
            sol_spent: 1_000_000_000, // 1 SOL
            token_amount: 1000,
            entry_time: 0,
            entry_signature: String::new(),
            entry_score: 70,
            unrealized_pnl: 0.0,
            take_profit_sol: 2_000_000_000,
            stop_loss_sol: 500_000_000,
        };

        // 50% profit
        let pnl = position.pnl_percentage(1_500_000_000);
        assert!((pnl - 50.0).abs() < 0.001);

        // Check TP/SL
        assert!(position.should_take_profit(2_000_000_000));
        assert!(!position.should_take_profit(1_500_000_000));
        assert!(position.should_stop_loss(400_000_000));
        assert!(!position.should_stop_loss(600_000_000));
    }
}
