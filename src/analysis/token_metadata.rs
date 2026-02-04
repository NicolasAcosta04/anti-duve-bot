//! Token metadata analysis
//!
//! Fetches and analyzes token metadata including name, ticker, image, and socials.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;
use std::collections::HashMap;

/// Token metadata from on-chain and off-chain sources
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenMetadata {
    /// Token mint address
    pub mint: Pubkey,
    /// Token name
    pub name: String,
    /// Token symbol/ticker
    pub symbol: String,
    /// Token decimals
    pub decimals: u8,
    /// Metadata URI (usually IPFS)
    pub uri: Option<String>,
    /// Token image URL
    pub image: Option<String>,
    /// Token description
    pub description: Option<String>,
    /// Twitter handle
    pub twitter: Option<String>,
    /// Telegram link
    pub telegram: Option<String>,
    /// Website URL
    pub website: Option<String>,
    /// Creator/deployer address
    pub creator: Option<Pubkey>,
    /// Creation timestamp
    pub created_at: Option<i64>,
    /// Additional attributes
    pub attributes: HashMap<String, String>,
}

impl TokenMetadata {
    /// Create a new TokenMetadata with basic info
    pub fn new(mint: Pubkey, name: String, symbol: String, decimals: u8) -> Self {
        Self {
            mint,
            name,
            symbol,
            decimals,
            uri: None,
            image: None,
            description: None,
            twitter: None,
            telegram: None,
            website: None,
            creator: None,
            created_at: None,
            attributes: HashMap::new(),
        }
    }

    /// Check if the token has complete metadata
    pub fn is_complete(&self) -> bool {
        !self.name.is_empty()
            && !self.symbol.is_empty()
            && self.image.is_some()
            && self.description.is_some()
    }

    /// Check if the token has socials
    pub fn has_socials(&self) -> bool {
        self.twitter.is_some() || self.telegram.is_some() || self.website.is_some()
    }
}

/// Metadata analyzer for scoring token quality
pub struct MetadataAnalyzer {
    /// HTTP client for fetching off-chain metadata
    client: reqwest::Client,
    /// Birdeye API key (optional)
    birdeye_key: Option<String>,
}

impl MetadataAnalyzer {
    /// Create a new metadata analyzer
    pub fn new(birdeye_key: Option<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
            birdeye_key,
        }
    }

    /// Fetch metadata from URI (usually IPFS)
    pub async fn fetch_uri_metadata(&self, uri: &str) -> Result<UriMetadata> {
        // Handle IPFS URIs
        let url = if uri.starts_with("ipfs://") {
            format!("https://ipfs.io/ipfs/{}", &uri[7..])
        } else {
            uri.to_string()
        };

        let response = self
            .client
            .get(&url)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
            .map_err(|e| Error::Api(format!("Failed to fetch metadata: {}", e)))?;

        let metadata: UriMetadata = response
            .json()
            .await
            .map_err(|e| Error::Api(format!("Failed to parse metadata: {}", e)))?;

        Ok(metadata)
    }

    /// Analyze ticker quality (score 0-100)
    pub fn analyze_ticker(&self, symbol: &str) -> TickerAnalysis {
        let mut score = 50;
        let mut issues = Vec::new();

        // Length check (3-5 chars is ideal for memecoins)
        let len = symbol.len();
        if len < 2 {
            score -= 20;
            issues.push("Ticker too short".to_string());
        } else if len > 10 {
            score -= 15;
            issues.push("Ticker too long".to_string());
        } else if (3..=5).contains(&len) {
            score += 10;
        }

        // All caps is standard
        if symbol.chars().all(|c| c.is_uppercase() || c.is_numeric()) {
            score += 5;
        } else if symbol.chars().any(|c| c.is_lowercase()) {
            score -= 5;
            issues.push("Mixed case ticker".to_string());
        }

        // Check for common spam patterns
        let lower = symbol.to_lowercase();
        let spam_patterns = ["test", "scam", "rug", "fake", "xxx", "aaa", "123"];
        for pattern in spam_patterns {
            if lower.contains(pattern) {
                score -= 30;
                issues.push(format!("Contains spam pattern: {}", pattern));
                break;
            }
        }

        // Memorability - simple patterns are better
        if symbol.chars().all(|c| c.is_alphabetic()) {
            score += 5;
        }

        TickerAnalysis {
            score: score.clamp(0, 100) as u32,
            issues,
        }
    }

    /// Analyze token name quality (score 0-100)
    pub fn analyze_name(&self, name: &str) -> NameAnalysis {
        let mut score = 50;
        let mut issues = Vec::new();

        // Length check
        let len = name.len();
        if len < 3 {
            score -= 20;
            issues.push("Name too short".to_string());
        } else if len > 50 {
            score -= 10;
            issues.push("Name too long".to_string());
        } else if (5..=30).contains(&len) {
            score += 10;
        }

        // Check for spam patterns
        let lower = name.to_lowercase();
        let spam_patterns = ["test", "scam", "rug", "fake", "presale", "airdrop"];
        for pattern in spam_patterns {
            if lower.contains(pattern) {
                score -= 25;
                issues.push(format!("Contains spam pattern: {}", pattern));
                break;
            }
        }

        // Good patterns for memecoins
        let good_patterns = ["dog", "cat", "pepe", "wojak", "chad", "degen", "ape", "moon"];
        for pattern in good_patterns {
            if lower.contains(pattern) {
                score += 10;
                break;
            }
        }

        // Readable (mostly alphabetic with spaces)
        let readable_chars = name.chars().filter(|c| c.is_alphabetic() || *c == ' ').count();
        if readable_chars as f64 / len as f64 > 0.8 {
            score += 5;
        }

        NameAnalysis {
            score: score.clamp(0, 100) as u32,
            issues,
        }
    }

    /// Check if image URL is valid and accessible
    pub async fn validate_image(&self, url: &str) -> ImageAnalysis {
        let mut score = 50;
        let mut issues = Vec::new();

        // Check URL format
        if url.is_empty() {
            return ImageAnalysis {
                score: 0,
                issues: vec!["No image URL".to_string()],
                accessible: false,
            };
        }

        // Handle IPFS
        let url = if url.starts_with("ipfs://") {
            format!("https://ipfs.io/ipfs/{}", &url[7..])
        } else {
            url.to_string()
        };

        // Check if image is accessible
        let accessible = match self
            .client
            .head(&url)
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .await
        {
            Ok(response) => {
                if response.status().is_success() {
                    // Check content type
                    if let Some(content_type) = response.headers().get("content-type") {
                        let ct = content_type.to_str().unwrap_or("");
                        if ct.starts_with("image/") {
                            score += 30;
                            true
                        } else {
                            issues.push("Invalid content type".to_string());
                            false
                        }
                    } else {
                        score += 20;
                        true
                    }
                } else {
                    issues.push(format!("Image returned status {}", response.status()));
                    false
                }
            }
            Err(e) => {
                issues.push(format!("Failed to access image: {}", e));
                false
            }
        };

        // Prefer IPFS or established hosts
        if url.contains("ipfs") {
            score += 10;
        } else if url.contains("arweave") {
            score += 10;
        } else if url.contains("pump.fun") {
            score += 5;
        }

        ImageAnalysis {
            score: score.clamp(0, 100) as u32,
            issues,
            accessible,
        }
    }

    /// Calculate overall metadata score
    pub fn calculate_metadata_score(&self, metadata: &TokenMetadata) -> MetadataScore {
        let ticker_analysis = self.analyze_ticker(&metadata.symbol);
        let name_analysis = self.analyze_name(&metadata.name);

        // Weight the components
        let ticker_weight = 0.25;
        let name_weight = 0.25;
        let completeness_weight = 0.25;
        let socials_weight = 0.25;

        let completeness_score = if metadata.is_complete() { 100 } else { 50 };
        let socials_score = if metadata.has_socials() { 100 } else { 30 };

        let total = (ticker_analysis.score as f64 * ticker_weight)
            + (name_analysis.score as f64 * name_weight)
            + (completeness_score as f64 * completeness_weight)
            + (socials_score as f64 * socials_weight);

        MetadataScore {
            total: total.round() as u32,
            ticker: ticker_analysis,
            name: name_analysis,
            completeness: completeness_score,
            socials: socials_score,
        }
    }
}

/// Metadata from token URI (IPFS/Arweave)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UriMetadata {
    pub name: Option<String>,
    pub symbol: Option<String>,
    pub description: Option<String>,
    pub image: Option<String>,
    #[serde(default)]
    pub attributes: Vec<MetadataAttribute>,
    pub external_url: Option<String>,
    // Pump.fun specific fields
    pub twitter: Option<String>,
    pub telegram: Option<String>,
    pub website: Option<String>,
}

/// Metadata attribute (like NFT traits)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataAttribute {
    pub trait_type: Option<String>,
    pub value: serde_json::Value,
}

/// Ticker analysis result
#[derive(Debug, Clone)]
pub struct TickerAnalysis {
    pub score: u32,
    pub issues: Vec<String>,
}

/// Name analysis result
#[derive(Debug, Clone)]
pub struct NameAnalysis {
    pub score: u32,
    pub issues: Vec<String>,
}

/// Image analysis result
#[derive(Debug, Clone)]
pub struct ImageAnalysis {
    pub score: u32,
    pub issues: Vec<String>,
    pub accessible: bool,
}

/// Complete metadata score
#[derive(Debug, Clone)]
pub struct MetadataScore {
    pub total: u32,
    pub ticker: TickerAnalysis,
    pub name: NameAnalysis,
    pub completeness: u32,
    pub socials: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ticker_analysis() {
        let analyzer = MetadataAnalyzer::new(None);

        // Good ticker
        let result = analyzer.analyze_ticker("PEPE");
        assert!(result.score >= 60);

        // Bad ticker
        let result = analyzer.analyze_ticker("TESTTOKEN");
        assert!(result.score < 50);
    }

    #[test]
    fn test_name_analysis() {
        let analyzer = MetadataAnalyzer::new(None);

        // Good name
        let result = analyzer.analyze_name("Pepe the Frog");
        assert!(result.score >= 60);

        // Spam name
        let result = analyzer.analyze_name("TEST PRESALE AIRDROP");
        assert!(result.score < 40);
    }
}
