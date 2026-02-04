//! Token scoring algorithm
//!
//! Combines metadata, holder analysis, and other factors into a single score.

use super::{HolderAnalysis, MetadataScore, TokenMetadata};
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;

/// Weight configuration for scoring
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoringWeights {
    /// Weight for metadata score (ticker, name, image)
    pub metadata: f64,
    /// Weight for holder distribution score
    pub distribution: f64,
    /// Weight for social presence
    pub socials: f64,
    /// Weight for token age/activity
    pub activity: f64,
}

impl Default for ScoringWeights {
    fn default() -> Self {
        Self {
            metadata: 0.30,
            distribution: 0.40,
            socials: 0.15,
            activity: 0.15,
        }
    }
}

/// Complete token score with all components
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenScore {
    /// Token mint address
    pub mint: Pubkey,
    /// Overall score (0-100)
    pub total: u32,
    /// Metadata component score
    pub metadata_score: u32,
    /// Distribution component score
    pub distribution_score: u32,
    /// Social presence score
    pub social_score: u32,
    /// Activity/age score
    pub activity_score: u32,
    /// Red flags detected
    pub red_flags: Vec<RedFlag>,
    /// Whether this token passes minimum criteria
    pub passes_criteria: bool,
    /// Detailed breakdown
    pub breakdown: ScoreBreakdown,
}

/// Detailed score breakdown
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreBreakdown {
    pub ticker_score: u32,
    pub name_score: u32,
    pub image_score: u32,
    pub top_holder_pct: f64,
    pub bundled_pct: f64,
    pub holder_count: usize,
    pub has_socials: bool,
    pub tracked_wallet_count: usize,
}

/// Red flags that reduce score or cause automatic rejection
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RedFlag {
    /// Tracked wallet detected
    TrackedWallet(Pubkey),
    /// High bundled percentage
    HighBundled(f64),
    /// Very high top holder
    HighTopHolder(f64),
    /// Low holder count
    LowHolderCount(usize),
    /// Spam ticker detected
    SpamTicker(String),
    /// No image
    NoImage,
    /// Suspicious name
    SuspiciousName(String),
}

impl RedFlag {
    /// Get the severity of this red flag (0-100)
    pub fn severity(&self) -> u32 {
        match self {
            RedFlag::TrackedWallet(_) => 100, // Automatic reject
            RedFlag::HighBundled(pct) if *pct > 30.0 => 80,
            RedFlag::HighBundled(_) => 50,
            RedFlag::HighTopHolder(pct) if *pct > 50.0 => 70,
            RedFlag::HighTopHolder(_) => 40,
            RedFlag::LowHolderCount(count) if *count < 5 => 60,
            RedFlag::LowHolderCount(_) => 30,
            RedFlag::SpamTicker(_) => 50,
            RedFlag::NoImage => 20,
            RedFlag::SuspiciousName(_) => 30,
        }
    }

    /// Whether this flag should cause automatic rejection
    pub fn is_fatal(&self) -> bool {
        matches!(self, RedFlag::TrackedWallet(_))
    }
}

/// Token scorer that combines all analysis into a final score
pub struct TokenScorer {
    weights: ScoringWeights,
    /// Minimum score to pass
    min_score: u32,
    /// Maximum allowed bundled percentage
    max_bundled_pct: f64,
    /// Maximum allowed top holder percentage
    max_top_holder_pct: f64,
}

impl TokenScorer {
    /// Create a new scorer with default weights
    pub fn new(min_score: u32, max_bundled_pct: f64, max_top_holder_pct: f64) -> Self {
        Self {
            weights: ScoringWeights::default(),
            min_score,
            max_bundled_pct,
            max_top_holder_pct,
        }
    }

    /// Create a scorer with custom weights
    pub fn with_weights(
        weights: ScoringWeights,
        min_score: u32,
        max_bundled_pct: f64,
        max_top_holder_pct: f64,
    ) -> Self {
        Self {
            weights,
            min_score,
            max_bundled_pct,
            max_top_holder_pct,
        }
    }

    /// Calculate the complete token score
    pub fn score(
        &self,
        mint: &Pubkey,
        metadata: &TokenMetadata,
        metadata_score: &MetadataScore,
        holder_analysis: &HolderAnalysis,
    ) -> TokenScore {
        let mut red_flags = Vec::new();

        // Collect red flags from holder analysis
        for wallet in &holder_analysis.tracked_wallets_found {
            red_flags.push(RedFlag::TrackedWallet(*wallet));
        }

        if holder_analysis.bundled_percentage > self.max_bundled_pct {
            red_flags.push(RedFlag::HighBundled(holder_analysis.bundled_percentage));
        }

        if holder_analysis.top1_percentage > self.max_top_holder_pct {
            red_flags.push(RedFlag::HighTopHolder(holder_analysis.top1_percentage));
        }

        if holder_analysis.holder_count < 10 {
            red_flags.push(RedFlag::LowHolderCount(holder_analysis.holder_count));
        }

        // Collect red flags from metadata
        if metadata_score.ticker.score < 30 {
            red_flags.push(RedFlag::SpamTicker(metadata.symbol.clone()));
        }

        if metadata.image.is_none() {
            red_flags.push(RedFlag::NoImage);
        }

        if metadata_score.name.score < 30 {
            red_flags.push(RedFlag::SuspiciousName(metadata.name.clone()));
        }

        // Calculate component scores
        let metadata_component = metadata_score.total;
        let distribution_component = holder_analysis.distribution_score;
        let social_component = metadata_score.socials;

        // Activity score (placeholder - would need transaction history)
        let activity_component = 50u32;

        // Calculate weighted total
        let total_raw = (metadata_component as f64 * self.weights.metadata)
            + (distribution_component as f64 * self.weights.distribution)
            + (social_component as f64 * self.weights.socials)
            + (activity_component as f64 * self.weights.activity);

        // Apply red flag penalties
        let penalty: u32 = red_flags.iter().map(|f| f.severity() / 5).sum();
        let total = (total_raw as u32).saturating_sub(penalty).min(100);

        // Check if passes criteria
        let has_fatal_flag = red_flags.iter().any(|f| f.is_fatal());
        let passes_criteria = !has_fatal_flag && total >= self.min_score;

        let breakdown = ScoreBreakdown {
            ticker_score: metadata_score.ticker.score,
            name_score: metadata_score.name.score,
            image_score: if metadata.image.is_some() { 70 } else { 0 },
            top_holder_pct: holder_analysis.top1_percentage,
            bundled_pct: holder_analysis.bundled_percentage,
            holder_count: holder_analysis.holder_count,
            has_socials: metadata.has_socials(),
            tracked_wallet_count: holder_analysis.tracked_wallets_found.len(),
        };

        TokenScore {
            mint: *mint,
            total,
            metadata_score: metadata_component,
            distribution_score: distribution_component,
            social_score: social_component,
            activity_score: activity_component,
            red_flags,
            passes_criteria,
            breakdown,
        }
    }

    /// Quick score based only on essential factors
    pub fn quick_score(&self, holder_analysis: &HolderAnalysis) -> u32 {
        let mut score = holder_analysis.distribution_score;

        // Quick penalties
        if !holder_analysis.tracked_wallets_found.is_empty() {
            return 0; // Instant reject
        }

        if holder_analysis.bundled_percentage > self.max_bundled_pct {
            score = score.saturating_sub(30);
        }

        if holder_analysis.top1_percentage > self.max_top_holder_pct {
            score = score.saturating_sub(20);
        }

        score
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn test_scoring_weights_sum() {
        let weights = ScoringWeights::default();
        let sum = weights.metadata + weights.distribution + weights.socials + weights.activity;
        assert!((sum - 1.0).abs() < 0.001, "Weights should sum to 1.0");
    }

    #[test]
    fn test_red_flag_severity() {
        let flag = RedFlag::TrackedWallet(Pubkey::new_unique());
        assert_eq!(flag.severity(), 100);
        assert!(flag.is_fatal());

        let flag = RedFlag::NoImage;
        assert!(!flag.is_fatal());
    }
}
