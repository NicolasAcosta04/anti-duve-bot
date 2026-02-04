//! Exit strategy implementation
//!
//! Handles position exits based on various triggers.

use crate::trading::{PumpfunTrader, TradeDirection, TradeResult};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;
use std::collections::HashMap;
use tracing::{debug, info, warn};

use super::{DumpAlert, DumpSeverity, ExitReason, Position, RecommendedAction};

/// Exit configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExitConfig {
    /// Take profit percentage (e.g., 100 = 2x)
    pub take_profit_pct: f64,
    /// Stop loss percentage (e.g., 50 = -50%)
    pub stop_loss_pct: f64,
    /// Trailing stop percentage (0 to disable)
    pub trailing_stop_pct: f64,
    /// Maximum hold time in seconds (0 to disable)
    pub max_hold_time_secs: u64,
    /// Auto-exit on tracked wallet activity
    pub exit_on_tracked_wallet: bool,
    /// Partial exit percentage on warnings
    pub partial_exit_pct: f64,
}

impl Default for ExitConfig {
    fn default() -> Self {
        Self {
            take_profit_pct: 100.0,
            stop_loss_pct: 50.0,
            trailing_stop_pct: 0.0,
            max_hold_time_secs: 0,
            exit_on_tracked_wallet: true,
            partial_exit_pct: 50.0,
        }
    }
}

/// Trailing stop state
#[derive(Debug, Clone, Default)]
struct TrailingStopState {
    /// Highest value seen
    high_water_mark: u64,
    /// Current trailing stop level
    stop_level: u64,
    /// Whether trailing stop is active
    active: bool,
}

/// Exit manager handles all exit logic
pub struct ExitManager {
    config: ExitConfig,
    /// Trailing stop states by token
    trailing_stops: HashMap<Pubkey, TrailingStopState>,
}

impl ExitManager {
    /// Create a new exit manager
    pub fn new(config: ExitConfig) -> Self {
        Self {
            config,
            trailing_stops: HashMap::new(),
        }
    }

    /// Check if position should exit
    pub fn should_exit(
        &mut self,
        position: &Position,
        current_value_sol: u64,
        dump_alert: Option<&DumpAlert>,
    ) -> Option<ExitReason> {
        // Check dump alert first (highest priority)
        if let Some(alert) = dump_alert {
            if self.config.exit_on_tracked_wallet {
                match alert.action {
                    RecommendedAction::ExitNow => {
                        return Some(ExitReason::TrackedWalletActivity);
                    }
                    RecommendedAction::PrepareExit if alert.severity == DumpSeverity::Critical => {
                        return Some(ExitReason::TrackedWalletActivity);
                    }
                    _ => {}
                }
            }
        }

        // Check take profit
        if position.should_take_profit(current_value_sol) {
            return Some(ExitReason::TakeProfit);
        }

        // Check stop loss
        if position.should_stop_loss(current_value_sol) {
            return Some(ExitReason::StopLoss);
        }

        // Check trailing stop
        if self.config.trailing_stop_pct > 0.0 {
            if self.check_trailing_stop(&position.mint, current_value_sol, position.sol_spent) {
                return Some(ExitReason::StopLoss);
            }
        }

        // Check max hold time
        if self.config.max_hold_time_secs > 0 {
            let held_for = chrono::Utc::now().timestamp() - position.entry_time;
            if held_for > self.config.max_hold_time_secs as i64 {
                return Some(ExitReason::MaxHoldTime);
            }
        }

        None
    }

    /// Update trailing stop state
    fn check_trailing_stop(
        &mut self,
        mint: &Pubkey,
        current_value: u64,
        entry_value: u64,
    ) -> bool {
        let state = self.trailing_stops.entry(*mint).or_default();

        // Update high water mark
        if current_value > state.high_water_mark {
            state.high_water_mark = current_value;

            // Calculate trailing stop level
            let stop_distance = (state.high_water_mark as f64 * self.config.trailing_stop_pct / 100.0) as u64;
            state.stop_level = state.high_water_mark.saturating_sub(stop_distance);

            // Activate trailing stop only if we're in profit
            if state.stop_level > entry_value {
                state.active = true;
            }
        }

        // Check if trailing stop is hit
        if state.active && current_value <= state.stop_level {
            return true;
        }

        false
    }

    /// Calculate exit amount
    pub fn calculate_exit_amount(
        &self,
        position: &Position,
        reason: &ExitReason,
    ) -> u64 {
        match reason {
            // Full exit for most reasons
            ExitReason::TakeProfit
            | ExitReason::StopLoss
            | ExitReason::MaxHoldTime
            | ExitReason::Manual => position.token_amount,

            // Partial exit for tracked wallet warnings
            ExitReason::TrackedWalletActivity => {
                if self.config.partial_exit_pct >= 100.0 {
                    position.token_amount
                } else {
                    (position.token_amount as f64 * self.config.partial_exit_pct / 100.0) as u64
                }
            }
        }
    }

    /// Calculate expected PnL for an exit
    pub fn calculate_pnl(
        &self,
        position: &Position,
        current_value_sol: u64,
    ) -> ExitPnL {
        let pnl_lamports = current_value_sol as i64 - position.sol_spent as i64;
        let pnl_sol = pnl_lamports as f64 / 1_000_000_000.0;
        let pnl_percentage = position.pnl_percentage(current_value_sol);

        ExitPnL {
            pnl_lamports,
            pnl_sol,
            pnl_percentage,
            is_profit: pnl_lamports > 0,
        }
    }

    /// Clear trailing stop state for a token
    pub fn clear_state(&mut self, mint: &Pubkey) {
        self.trailing_stops.remove(mint);
    }
}

/// PnL calculation result
#[derive(Debug, Clone)]
pub struct ExitPnL {
    /// PnL in lamports
    pub pnl_lamports: i64,
    /// PnL in SOL
    pub pnl_sol: f64,
    /// PnL percentage
    pub pnl_percentage: f64,
    /// Whether the exit is profitable
    pub is_profit: bool,
}

/// Complete exit result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExitResult {
    /// Token mint
    pub mint: Pubkey,
    /// Exit reason
    pub reason: String,
    /// Trade result
    pub trade: Option<TradeResult>,
    /// PnL in SOL
    pub pnl_sol: f64,
    /// PnL percentage
    pub pnl_percentage: f64,
    /// Success
    pub success: bool,
    /// Error if failed
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_exit_config_defaults() {
        let config = ExitConfig::default();
        assert_eq!(config.take_profit_pct, 100.0);
        assert_eq!(config.stop_loss_pct, 50.0);
        assert!(config.exit_on_tracked_wallet);
    }

    #[test]
    fn test_pnl_calculation() {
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

        let config = ExitConfig::default();
        let manager = ExitManager::new(config);

        // 50% profit
        let pnl = manager.calculate_pnl(&position, 1_500_000_000);
        assert!(pnl.is_profit);
        assert!((pnl.pnl_percentage - 50.0).abs() < 0.001);

        // 50% loss
        let pnl = manager.calculate_pnl(&position, 500_000_000);
        assert!(!pnl.is_profit);
        assert!((pnl.pnl_percentage - (-50.0)).abs() < 0.001);
    }
}
