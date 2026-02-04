//! Rug check API clients for security scanning
//!
//! References:
//! - AmIRug: https://amirug.xyz
//! - solana-rugchecker: https://github.com/degenfrends/solana-rugchecker

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;

/// Risk level from rug check
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiskLevel {
    /// Low risk
    Low,
    /// Medium risk
    Medium,
    /// High risk
    High,
    /// Critical - likely rug
    Critical,
    /// Unknown - couldn't determine
    Unknown,
}

impl RiskLevel {
    /// Get numeric score (0-100, lower is safer)
    pub fn score(&self) -> u32 {
        match self {
            RiskLevel::Low => 10,
            RiskLevel::Medium => 40,
            RiskLevel::High => 70,
            RiskLevel::Critical => 100,
            RiskLevel::Unknown => 50,
        }
    }
}

/// Security check result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityCheck {
    /// Token mint
    pub mint: Pubkey,
    /// Overall risk level
    pub risk_level: RiskLevel,
    /// Risk score (0-100)
    pub risk_score: u32,
    /// Individual risk factors
    pub risk_factors: Vec<RiskFactor>,
    /// Whether the token passes basic safety checks
    pub is_safe: bool,
    /// Detailed notes
    pub notes: Vec<String>,
}

/// Individual risk factor
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskFactor {
    /// Factor name
    pub name: String,
    /// Description
    pub description: String,
    /// Severity
    pub severity: RiskLevel,
    /// Points added to risk score
    pub score: u32,
}

/// Rug check client
pub struct RugCheckClient {
    client: reqwest::Client,
}

impl RugCheckClient {
    /// Create a new rug check client
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
        }
    }

    /// Perform basic security checks using on-chain data
    ///
    /// This performs local checks without external APIs:
    /// - Mint authority (should be disabled)
    /// - Freeze authority (should be disabled)
    /// - Supply distribution
    pub fn check_basic(
        &self,
        mint: &Pubkey,
        mint_authority_enabled: bool,
        freeze_authority_enabled: bool,
        top_holder_pct: f64,
        bundled_pct: f64,
    ) -> SecurityCheck {
        let mut risk_factors = Vec::new();
        let mut risk_score = 0u32;
        let mut notes = Vec::new();

        // Check mint authority
        if mint_authority_enabled {
            risk_factors.push(RiskFactor {
                name: "Mint Authority".to_string(),
                description: "Mint authority is still enabled - new tokens can be minted".to_string(),
                severity: RiskLevel::Critical,
                score: 40,
            });
            risk_score += 40;
            notes.push("DANGER: Mint authority enabled - unlimited supply risk".to_string());
        }

        // Check freeze authority
        if freeze_authority_enabled {
            risk_factors.push(RiskFactor {
                name: "Freeze Authority".to_string(),
                description: "Freeze authority is enabled - accounts can be frozen".to_string(),
                severity: RiskLevel::High,
                score: 30,
            });
            risk_score += 30;
            notes.push("WARNING: Freeze authority enabled - trading can be blocked".to_string());
        }

        // Check top holder concentration
        if top_holder_pct > 50.0 {
            risk_factors.push(RiskFactor {
                name: "High Concentration".to_string(),
                description: format!("Top holder owns {:.1}% of supply", top_holder_pct),
                severity: RiskLevel::Critical,
                score: 30,
            });
            risk_score += 30;
        } else if top_holder_pct > 30.0 {
            risk_factors.push(RiskFactor {
                name: "Concentrated Supply".to_string(),
                description: format!("Top holder owns {:.1}% of supply", top_holder_pct),
                severity: RiskLevel::High,
                score: 20,
            });
            risk_score += 20;
        } else if top_holder_pct > 20.0 {
            risk_factors.push(RiskFactor {
                name: "Moderate Concentration".to_string(),
                description: format!("Top holder owns {:.1}% of supply", top_holder_pct),
                severity: RiskLevel::Medium,
                score: 10,
            });
            risk_score += 10;
        }

        // Check bundled percentage
        if bundled_pct > 30.0 {
            risk_factors.push(RiskFactor {
                name: "High Bundled Supply".to_string(),
                description: format!("{:.1}% of supply appears bundled", bundled_pct),
                severity: RiskLevel::Critical,
                score: 35,
            });
            risk_score += 35;
            notes.push("DANGER: High bundled supply - likely coordinated dump incoming".to_string());
        } else if bundled_pct > 15.0 {
            risk_factors.push(RiskFactor {
                name: "Bundled Supply Detected".to_string(),
                description: format!("{:.1}% of supply appears bundled", bundled_pct),
                severity: RiskLevel::High,
                score: 20,
            });
            risk_score += 20;
        }

        // Determine overall risk level
        let risk_level = if risk_score >= 70 {
            RiskLevel::Critical
        } else if risk_score >= 40 {
            RiskLevel::High
        } else if risk_score >= 20 {
            RiskLevel::Medium
        } else {
            RiskLevel::Low
        };

        let is_safe = risk_level == RiskLevel::Low || risk_level == RiskLevel::Medium;

        SecurityCheck {
            mint: *mint,
            risk_level,
            risk_score,
            risk_factors,
            is_safe,
            notes,
        }
    }

    /// Quick safety check
    pub fn quick_check(
        &self,
        mint_authority_enabled: bool,
        freeze_authority_enabled: bool,
        top_holder_pct: f64,
        bundled_pct: f64,
    ) -> bool {
        // Fail fast on critical issues
        if mint_authority_enabled {
            return false;
        }
        if freeze_authority_enabled {
            return false;
        }
        if top_holder_pct > 50.0 {
            return false;
        }
        if bundled_pct > 30.0 {
            return false;
        }
        true
    }
}

impl Default for RugCheckClient {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_risk_level_scores() {
        assert!(RiskLevel::Low.score() < RiskLevel::Medium.score());
        assert!(RiskLevel::Medium.score() < RiskLevel::High.score());
        assert!(RiskLevel::High.score() < RiskLevel::Critical.score());
    }

    #[test]
    fn test_basic_check() {
        let client = RugCheckClient::new();
        let mint = Pubkey::new_unique();

        // Safe token
        let check = client.check_basic(&mint, false, false, 10.0, 5.0);
        assert!(check.is_safe);
        assert_eq!(check.risk_level, RiskLevel::Low);

        // Unsafe token (mint authority)
        let check = client.check_basic(&mint, true, false, 10.0, 5.0);
        assert!(!check.is_safe);
    }

    #[test]
    fn test_quick_check() {
        let client = RugCheckClient::new();

        // Safe
        assert!(client.quick_check(false, false, 10.0, 5.0));

        // Unsafe - mint authority
        assert!(!client.quick_check(true, false, 10.0, 5.0));

        // Unsafe - high bundled
        assert!(!client.quick_check(false, false, 10.0, 35.0));
    }
}
