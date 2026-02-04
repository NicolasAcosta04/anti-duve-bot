//! Dump detection strategy
//!
//! Detects when tracked wallets are preparing to dump and triggers early exit.

use crate::analysis::{WalletActivity, WalletEvent, WalletTracker};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, info, warn};

/// Dump alert severity
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DumpSeverity {
    /// Low - tracked wallet has small position
    Low,
    /// Medium - tracked wallet has medium position
    Medium,
    /// High - tracked wallet has large position
    High,
    /// Critical - tracked wallet is actively selling
    Critical,
}

/// Dump alert
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DumpAlert {
    /// Token mint
    pub mint: Pubkey,
    /// Wallet that triggered the alert
    pub wallet: Pubkey,
    /// Alert severity
    pub severity: DumpSeverity,
    /// Wallet's estimated position (% of supply)
    pub position_pct: f64,
    /// Activity that triggered the alert
    pub trigger: DumpTrigger,
    /// Recommended action
    pub action: RecommendedAction,
    /// Timestamp
    pub timestamp: i64,
}

/// What triggered the dump alert
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DumpTrigger {
    /// Tracked wallet bought the token
    TrackedWalletBuy { amount_sol: f64 },
    /// Tracked wallet started selling
    TrackedWalletSell { amount_sol: f64 },
    /// Tracked wallet moved tokens (preparing to dump)
    TrackedWalletTransfer { to: Pubkey, amount: u64 },
    /// Multiple tracked wallets in same token
    MultipleTrackedWallets { count: usize },
    /// Tracked wallet reached threshold position
    ThresholdReached { position_pct: f64 },
}

/// Recommended action based on alert
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecommendedAction {
    /// Monitor but don't act yet
    Monitor,
    /// Prepare to exit (get ready)
    PrepareExit,
    /// Exit immediately
    ExitNow,
    /// Avoid this token
    Avoid,
}

/// Tracked token state
#[derive(Debug, Clone, Default)]
struct TrackedTokenState {
    /// Known tracked wallets in this token
    tracked_wallets: HashMap<Pubkey, TrackedWalletPosition>,
    /// Last activity timestamp
    last_activity: i64,
}

/// Tracked wallet position in a token
#[derive(Debug, Clone, Default)]
struct TrackedWalletPosition {
    /// Estimated token balance
    estimated_balance: u64,
    /// Estimated position percentage
    estimated_pct: f64,
    /// Last known activity
    last_activity: WalletActivityType,
    /// Activity count
    activity_count: u32,
}

#[derive(Debug, Clone, Default)]
enum WalletActivityType {
    #[default]
    Unknown,
    Buy,
    Sell,
    Transfer,
}

/// Dump detector that monitors for potential dumps
pub struct DumpDetector {
    /// Tracked wallet positions by token
    token_states: Arc<RwLock<HashMap<Pubkey, TrackedTokenState>>>,
    /// Alert history
    alerts: Arc<RwLock<Vec<DumpAlert>>>,
    /// Threshold for high position (%)
    high_position_threshold: f64,
    /// Threshold for critical position (%)
    critical_position_threshold: f64,
}

impl DumpDetector {
    /// Create a new dump detector
    pub fn new() -> Self {
        Self {
            token_states: Arc::new(RwLock::new(HashMap::new())),
            alerts: Arc::new(RwLock::new(Vec::new())),
            high_position_threshold: 10.0,    // 10%
            critical_position_threshold: 20.0, // 20%
        }
    }

    /// Configure thresholds
    pub fn with_thresholds(mut self, high_pct: f64, critical_pct: f64) -> Self {
        self.high_position_threshold = high_pct;
        self.critical_position_threshold = critical_pct;
        self
    }

    /// Process a wallet event and check for dump signals
    pub async fn process_event(&self, event: &WalletEvent) -> Option<DumpAlert> {
        let mint = match &event.activity {
            WalletActivity::Buy { mint, .. } => *mint,
            WalletActivity::Sell { mint, .. } => *mint,
            WalletActivity::CreateToken { mint } => *mint,
            WalletActivity::Transfer { mint, .. } => *mint,
        };

        // Update state
        self.update_state(&mint, event).await;

        // Generate alert if needed
        let alert = self.evaluate_alert(&mint, event).await;

        if let Some(ref alert) = alert {
            self.alerts.write().await.push(alert.clone());
        }

        alert
    }

    /// Update tracked state for a token
    async fn update_state(&self, mint: &Pubkey, event: &WalletEvent) {
        let mut states = self.token_states.write().await;
        let state = states.entry(*mint).or_default();

        let wallet_pos = state.tracked_wallets.entry(event.wallet).or_default();
        wallet_pos.activity_count += 1;
        wallet_pos.last_activity = match &event.activity {
            WalletActivity::Buy { token_amount, .. } => {
                wallet_pos.estimated_balance += token_amount;
                WalletActivityType::Buy
            }
            WalletActivity::Sell { token_amount, .. } => {
                wallet_pos.estimated_balance = wallet_pos.estimated_balance.saturating_sub(*token_amount);
                WalletActivityType::Sell
            }
            WalletActivity::Transfer { amount, .. } => {
                wallet_pos.estimated_balance = wallet_pos.estimated_balance.saturating_sub(*amount);
                WalletActivityType::Transfer
            }
            WalletActivity::CreateToken { .. } => WalletActivityType::Unknown,
        };

        state.last_activity = event.timestamp;
    }

    /// Evaluate if an alert should be generated
    async fn evaluate_alert(&self, mint: &Pubkey, event: &WalletEvent) -> Option<DumpAlert> {
        let states = self.token_states.read().await;
        let state = states.get(mint)?;

        // Count tracked wallets
        let tracked_count = state.tracked_wallets.len();

        // Get this wallet's position
        let wallet_pos = state.tracked_wallets.get(&event.wallet)?;

        // Determine severity and action based on activity
        let (severity, action, trigger) = match &event.activity {
            WalletActivity::Sell { amount_sol, .. } => {
                // Active selling - high priority
                (
                    DumpSeverity::Critical,
                    RecommendedAction::ExitNow,
                    DumpTrigger::TrackedWalletSell { amount_sol: *amount_sol },
                )
            }
            WalletActivity::Transfer { mint: _, to, amount } => {
                // Preparing to dump
                (
                    DumpSeverity::High,
                    RecommendedAction::PrepareExit,
                    DumpTrigger::TrackedWalletTransfer { to: *to, amount: *amount },
                )
            }
            WalletActivity::Buy { amount_sol, .. } => {
                // Buying - could be bundling
                let severity = if wallet_pos.estimated_pct > self.critical_position_threshold {
                    DumpSeverity::High
                } else if wallet_pos.estimated_pct > self.high_position_threshold {
                    DumpSeverity::Medium
                } else {
                    DumpSeverity::Low
                };

                let action = if tracked_count > 1 {
                    RecommendedAction::Avoid
                } else if severity == DumpSeverity::High {
                    RecommendedAction::PrepareExit
                } else {
                    RecommendedAction::Monitor
                };

                (
                    severity,
                    action,
                    DumpTrigger::TrackedWalletBuy { amount_sol: *amount_sol },
                )
            }
            _ => return None,
        };

        Some(DumpAlert {
            mint: *mint,
            wallet: event.wallet,
            severity,
            position_pct: wallet_pos.estimated_pct,
            trigger,
            action,
            timestamp: event.timestamp,
        })
    }

    /// Check if a token has any tracked wallet activity
    pub async fn has_tracked_activity(&self, mint: &Pubkey) -> bool {
        self.token_states.read().await.contains_key(mint)
    }

    /// Get all tracked wallets in a token
    pub async fn get_tracked_wallets(&self, mint: &Pubkey) -> Vec<Pubkey> {
        self.token_states
            .read()
            .await
            .get(mint)
            .map(|s| s.tracked_wallets.keys().copied().collect())
            .unwrap_or_default()
    }

    /// Get recent alerts for a token
    pub async fn get_alerts(&self, mint: &Pubkey, limit: usize) -> Vec<DumpAlert> {
        self.alerts
            .read()
            .await
            .iter()
            .filter(|a| &a.mint == mint)
            .rev()
            .take(limit)
            .cloned()
            .collect()
    }

    /// Get all critical alerts
    pub async fn get_critical_alerts(&self) -> Vec<DumpAlert> {
        self.alerts
            .read()
            .await
            .iter()
            .filter(|a| a.severity == DumpSeverity::Critical)
            .cloned()
            .collect()
    }

    /// Clear old alerts
    pub async fn clear_old_alerts(&self, max_age_secs: i64) {
        let cutoff = chrono::Utc::now().timestamp() - max_age_secs;
        self.alerts.write().await.retain(|a| a.timestamp > cutoff);
    }
}

impl Default for DumpDetector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dump_severity_ordering() {
        assert!(DumpSeverity::Critical as u8 > DumpSeverity::High as u8);
        assert!(DumpSeverity::High as u8 > DumpSeverity::Medium as u8);
        assert!(DumpSeverity::Medium as u8 > DumpSeverity::Low as u8);
    }

    #[test]
    fn test_recommended_action() {
        let action = RecommendedAction::ExitNow;
        assert_eq!(action, RecommendedAction::ExitNow);
    }
}
