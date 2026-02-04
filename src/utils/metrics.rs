//! Metrics collection for monitoring bot performance
//!
//! This module provides basic metrics tracking. Can be extended with Prometheus
//! integration if needed.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Metrics collector for the bot
#[derive(Debug, Default)]
pub struct Metrics {
    /// Total tokens analyzed
    pub tokens_analyzed: AtomicU64,
    /// Total trades executed
    pub trades_executed: AtomicU64,
    /// Total trades succeeded
    pub trades_succeeded: AtomicU64,
    /// Total trades failed
    pub trades_failed: AtomicU64,
    /// Total SOL spent
    pub sol_spent_lamports: AtomicU64,
    /// Total SOL earned
    pub sol_earned_lamports: AtomicU64,
    /// Tokens skipped due to tracked wallets
    pub tokens_skipped_tracked_wallet: AtomicU64,
    /// Tokens skipped due to poor score
    pub tokens_skipped_poor_score: AtomicU64,
}

impl Metrics {
    /// Create a new metrics collector
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Increment tokens analyzed counter
    pub fn inc_tokens_analyzed(&self) {
        self.tokens_analyzed.fetch_add(1, Ordering::Relaxed);
    }

    /// Increment trades executed counter
    pub fn inc_trades_executed(&self) {
        self.trades_executed.fetch_add(1, Ordering::Relaxed);
    }

    /// Record a successful trade
    pub fn record_trade_success(&self, profit_lamports: u64) {
        self.trades_succeeded.fetch_add(1, Ordering::Relaxed);
        self.sol_earned_lamports
            .fetch_add(profit_lamports, Ordering::Relaxed);
    }

    /// Record a failed trade
    pub fn record_trade_failure(&self) {
        self.trades_failed.fetch_add(1, Ordering::Relaxed);
    }

    /// Record SOL spent on a trade
    pub fn record_sol_spent(&self, lamports: u64) {
        self.sol_spent_lamports.fetch_add(lamports, Ordering::Relaxed);
    }

    /// Record a token skipped due to tracked wallet
    pub fn inc_skipped_tracked_wallet(&self) {
        self.tokens_skipped_tracked_wallet
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Record a token skipped due to poor score
    pub fn inc_skipped_poor_score(&self) {
        self.tokens_skipped_poor_score
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Get a snapshot of current metrics
    pub fn snapshot(&self) -> MetricsSnapshot {
        MetricsSnapshot {
            tokens_analyzed: self.tokens_analyzed.load(Ordering::Relaxed),
            trades_executed: self.trades_executed.load(Ordering::Relaxed),
            trades_succeeded: self.trades_succeeded.load(Ordering::Relaxed),
            trades_failed: self.trades_failed.load(Ordering::Relaxed),
            sol_spent_lamports: self.sol_spent_lamports.load(Ordering::Relaxed),
            sol_earned_lamports: self.sol_earned_lamports.load(Ordering::Relaxed),
            tokens_skipped_tracked_wallet: self
                .tokens_skipped_tracked_wallet
                .load(Ordering::Relaxed),
            tokens_skipped_poor_score: self.tokens_skipped_poor_score.load(Ordering::Relaxed),
        }
    }
}

/// A point-in-time snapshot of metrics
#[derive(Debug, Clone)]
pub struct MetricsSnapshot {
    pub tokens_analyzed: u64,
    pub trades_executed: u64,
    pub trades_succeeded: u64,
    pub trades_failed: u64,
    pub sol_spent_lamports: u64,
    pub sol_earned_lamports: u64,
    pub tokens_skipped_tracked_wallet: u64,
    pub tokens_skipped_poor_score: u64,
}

impl MetricsSnapshot {
    /// Calculate profit/loss in lamports
    pub fn pnl_lamports(&self) -> i64 {
        self.sol_earned_lamports as i64 - self.sol_spent_lamports as i64
    }

    /// Calculate profit/loss in SOL
    pub fn pnl_sol(&self) -> f64 {
        self.pnl_lamports() as f64 / 1_000_000_000.0
    }

    /// Calculate win rate
    pub fn win_rate(&self) -> f64 {
        if self.trades_executed == 0 {
            0.0
        } else {
            self.trades_succeeded as f64 / self.trades_executed as f64 * 100.0
        }
    }
}
