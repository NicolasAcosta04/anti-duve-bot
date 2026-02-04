//! Holder distribution analysis
//!
//! Analyzes token holder distribution to detect:
//! - Bundled wallets (multiple wallets controlled by same entity)
//! - Top holder concentration
//! - Sniper wallets
//! - Potential insiders

use crate::rpc::SolanaRpcClient;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;
use std::collections::{HashMap, HashSet};

/// Holder information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Holder {
    /// Holder wallet address
    pub address: Pubkey,
    /// Token balance
    pub balance: u64,
    /// Percentage of total supply
    pub percentage: f64,
    /// Whether this appears to be a bundled wallet
    pub is_bundled: bool,
    /// Whether this is a known tracked wallet
    pub is_tracked: bool,
    /// Whether this appears to be a sniper
    pub is_sniper: bool,
}

/// Complete holder analysis for a token
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HolderAnalysis {
    /// Token mint address
    pub mint: Pubkey,
    /// Total supply
    pub total_supply: u64,
    /// Number of unique holders
    pub holder_count: usize,
    /// Top holders (sorted by balance)
    pub top_holders: Vec<Holder>,
    /// Percentage held by top 10 holders
    pub top10_percentage: f64,
    /// Percentage held by largest holder
    pub top1_percentage: f64,
    /// Estimated bundled percentage
    pub bundled_percentage: f64,
    /// Number of suspected bundled wallets
    pub bundled_wallet_count: usize,
    /// Tracked wallets found
    pub tracked_wallets_found: Vec<Pubkey>,
    /// Sniper wallets found
    pub sniper_wallets: Vec<Pubkey>,
    /// Overall distribution score (0-100)
    pub distribution_score: u32,
}

/// Holder analyzer
pub struct HolderAnalyzer {
    /// RPC client for fetching holder data
    rpc_client: SolanaRpcClient,
    /// Set of tracked wallets to flag
    tracked_wallets: HashSet<Pubkey>,
    /// Known sniper patterns (wallets that frequently snipe)
    known_snipers: HashSet<Pubkey>,
}

impl HolderAnalyzer {
    /// Create a new holder analyzer
    pub fn new(rpc_client: SolanaRpcClient, tracked_wallets: Vec<Pubkey>) -> Self {
        Self {
            rpc_client,
            tracked_wallets: tracked_wallets.into_iter().collect(),
            known_snipers: HashSet::new(),
        }
    }

    /// Add tracked wallets
    pub fn add_tracked_wallets(&mut self, wallets: impl IntoIterator<Item = Pubkey>) {
        self.tracked_wallets.extend(wallets);
    }

    /// Add known sniper wallets
    pub fn add_known_snipers(&mut self, wallets: impl IntoIterator<Item = Pubkey>) {
        self.known_snipers.extend(wallets);
    }

    /// Analyze holder distribution for a token
    pub async fn analyze(&self, mint: &Pubkey) -> Result<HolderAnalysis> {
        // Get total supply
        let total_supply = self.rpc_client.get_token_supply(mint).await?;

        if total_supply == 0 {
            return Err(Error::Analysis("Token has zero supply".to_string()));
        }

        // Get largest token accounts
        let largest_accounts = self.rpc_client.get_token_largest_accounts(mint).await?;

        // Convert to holders with percentages
        let mut holders: Vec<Holder> = largest_accounts
            .into_iter()
            .map(|(address, balance)| {
                let percentage = (balance as f64 / total_supply as f64) * 100.0;
                Holder {
                    address,
                    balance,
                    percentage,
                    is_bundled: false,
                    is_tracked: self.tracked_wallets.contains(&address),
                    is_sniper: self.known_snipers.contains(&address),
                }
            })
            .collect();

        // Sort by balance descending
        holders.sort_by(|a, b| b.balance.cmp(&a.balance));

        // Detect bundled wallets
        let bundled_detection = self.detect_bundled_wallets(&holders).await;

        // Mark bundled wallets
        for holder in &mut holders {
            if bundled_detection.bundled_wallets.contains(&holder.address) {
                holder.is_bundled = true;
            }
        }

        // Calculate metrics
        let top10_percentage: f64 = holders.iter().take(10).map(|h| h.percentage).sum();
        let top1_percentage = holders.first().map(|h| h.percentage).unwrap_or(0.0);

        let tracked_wallets_found: Vec<Pubkey> = holders
            .iter()
            .filter(|h| h.is_tracked)
            .map(|h| h.address)
            .collect();

        let sniper_wallets: Vec<Pubkey> = holders
            .iter()
            .filter(|h| h.is_sniper)
            .map(|h| h.address)
            .collect();

        // Calculate distribution score
        let distribution_score = self.calculate_distribution_score(
            top1_percentage,
            top10_percentage,
            bundled_detection.bundled_percentage,
            holders.len(),
            !tracked_wallets_found.is_empty(),
        );

        Ok(HolderAnalysis {
            mint: *mint,
            total_supply,
            holder_count: holders.len(),
            top_holders: holders,
            top10_percentage,
            top1_percentage,
            bundled_percentage: bundled_detection.bundled_percentage,
            bundled_wallet_count: bundled_detection.bundled_wallets.len(),
            tracked_wallets_found,
            sniper_wallets,
            distribution_score,
        })
    }

    /// Detect bundled wallets (wallets that appear to be controlled by the same entity)
    async fn detect_bundled_wallets(&self, holders: &[Holder]) -> BundledDetection {
        let mut bundled_wallets = HashSet::new();
        let mut bundled_percentage = 0.0;

        // Heuristics for detecting bundled wallets:
        // 1. Similar balance amounts (within small variance)
        // 2. Wallets that received tokens in the same transaction
        // 3. Wallets with similar SOL balances
        // 4. Wallets that transact together frequently

        // Simple heuristic: wallets with very similar percentages (within 0.5%)
        // that together would make up a large position
        let mut similar_groups: Vec<Vec<usize>> = Vec::new();

        for i in 0..holders.len() {
            let mut group = vec![i];
            for j in (i + 1)..holders.len() {
                let diff = (holders[i].percentage - holders[j].percentage).abs();
                // If percentages are very similar and both are significant
                if diff < 0.5 && holders[i].percentage > 1.0 && holders[j].percentage > 1.0 {
                    group.push(j);
                }
            }
            if group.len() > 1 {
                similar_groups.push(group);
            }
        }

        // Check if any group would constitute a large position together
        for group in similar_groups {
            let total_pct: f64 = group.iter().map(|&i| holders[i].percentage).sum();
            // If group holds more than 10% together, likely bundled
            if total_pct > 10.0 && group.len() >= 3 {
                for &i in &group {
                    bundled_wallets.insert(holders[i].address);
                    bundled_percentage += holders[i].percentage;
                }
            }
        }

        // Also check for wallets with suspiciously round percentages
        // (e.g., exactly 5%, 2.5%, etc.) which might indicate intentional splitting
        for holder in holders {
            let pct = holder.percentage;
            // Check if percentage is suspiciously round
            if (pct * 2.0).fract() < 0.01 && pct > 2.0 {
                // Could be bundled, but not definitive
                // Would need more analysis
            }
        }

        BundledDetection {
            bundled_wallets,
            bundled_percentage,
        }
    }

    /// Calculate distribution score (0-100, higher is better)
    fn calculate_distribution_score(
        &self,
        top1_pct: f64,
        top10_pct: f64,
        bundled_pct: f64,
        holder_count: usize,
        has_tracked_wallets: bool,
    ) -> u32 {
        let mut score = 100i32;

        // Penalize high top holder concentration
        if top1_pct > 30.0 {
            score -= 40;
        } else if top1_pct > 20.0 {
            score -= 25;
        } else if top1_pct > 10.0 {
            score -= 10;
        }

        // Penalize high top 10 concentration
        if top10_pct > 80.0 {
            score -= 30;
        } else if top10_pct > 60.0 {
            score -= 15;
        } else if top10_pct > 40.0 {
            score -= 5;
        }

        // Heavily penalize bundled percentage
        if bundled_pct > 25.0 {
            score -= 50;
        } else if bundled_pct > 15.0 {
            score -= 30;
        } else if bundled_pct > 5.0 {
            score -= 15;
        }

        // Penalize low holder count
        if holder_count < 10 {
            score -= 20;
        } else if holder_count < 50 {
            score -= 10;
        }

        // Major penalty for tracked wallets
        if has_tracked_wallets {
            score -= 40;
        }

        score.clamp(0, 100) as u32
    }

    /// Quick check if token should be skipped based on holder analysis
    pub async fn quick_check(
        &self,
        mint: &Pubkey,
        max_bundled_pct: f64,
        max_top_holder_pct: f64,
    ) -> Result<QuickCheckResult> {
        let analysis = self.analyze(mint).await?;

        let mut skip = false;
        let mut reasons = Vec::new();

        if analysis.bundled_percentage > max_bundled_pct {
            skip = true;
            reasons.push(format!(
                "Bundled percentage {:.1}% exceeds max {:.1}%",
                analysis.bundled_percentage, max_bundled_pct
            ));
        }

        if analysis.top1_percentage > max_top_holder_pct {
            skip = true;
            reasons.push(format!(
                "Top holder {:.1}% exceeds max {:.1}%",
                analysis.top1_percentage, max_top_holder_pct
            ));
        }

        if !analysis.tracked_wallets_found.is_empty() {
            skip = true;
            reasons.push(format!(
                "Found {} tracked wallet(s)",
                analysis.tracked_wallets_found.len()
            ));
        }

        Ok(QuickCheckResult {
            skip,
            reasons,
            analysis,
        })
    }
}

/// Result of bundled wallet detection
struct BundledDetection {
    bundled_wallets: HashSet<Pubkey>,
    bundled_percentage: f64,
}

/// Result of quick holder check
#[derive(Debug)]
pub struct QuickCheckResult {
    /// Whether to skip this token
    pub skip: bool,
    /// Reasons for skipping
    pub reasons: Vec<String>,
    /// Full analysis
    pub analysis: HolderAnalysis,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_holder_percentage() {
        let total_supply = 1_000_000_000u64;
        let balance = 100_000_000u64;
        let percentage = (balance as f64 / total_supply as f64) * 100.0;
        assert!((percentage - 10.0).abs() < 0.001);
    }
}
