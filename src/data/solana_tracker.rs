//! Solana Tracker API client for multi-DEX data
//!
//! Reference: https://solanatracker.io/data-api

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;
use std::str::FromStr;

const SOLANA_TRACKER_API_BASE: &str = "https://data.solanatracker.io";

/// Token data from Solana Tracker
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackerToken {
    /// Token address
    pub token: String,
    /// Token symbol
    pub symbol: Option<String>,
    /// Token name
    pub name: Option<String>,
    /// Token decimals
    pub decimals: Option<u8>,
    /// Token image URL
    pub image: Option<String>,
    /// Price in USD
    pub price: Option<f64>,
    /// Market cap in USD
    #[serde(rename = "marketCap")]
    pub market_cap: Option<f64>,
    /// 24h volume
    pub volume24h: Option<f64>,
    /// Price change 24h
    #[serde(rename = "priceChange24h")]
    pub price_change_24h: Option<f64>,
    /// Liquidity
    pub liquidity: Option<f64>,
    /// Holder count
    pub holders: Option<u64>,
}

/// Pool data from Solana Tracker
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackerPool {
    /// Pool address
    pub pool: String,
    /// DEX name (pumpfun, raydium, orca, etc.)
    pub dex: String,
    /// Base token
    #[serde(rename = "tokenA")]
    pub token_a: String,
    /// Quote token
    #[serde(rename = "tokenB")]
    pub token_b: String,
    /// Pool liquidity
    pub liquidity: Option<f64>,
    /// 24h volume
    pub volume24h: Option<f64>,
}

/// API response wrapper
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ApiResponse<T> {
    #[serde(default)]
    success: bool,
    data: Option<T>,
    error: Option<String>,
}

/// Solana Tracker API client
pub struct SolanaTrackerClient {
    client: reqwest::Client,
    api_key: Option<String>,
}

impl SolanaTrackerClient {
    /// Create a new Solana Tracker client
    pub fn new(api_key: Option<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
            api_key,
        }
    }

    /// Build request with auth header
    fn build_request(&self, url: &str) -> reqwest::RequestBuilder {
        let mut request = self.client.get(url);
        if let Some(ref key) = self.api_key {
            request = request.header("x-api-key", key);
        }
        request
    }

    /// Get token information
    pub async fn get_token(&self, mint: &Pubkey) -> Result<TrackerToken> {
        let url = format!("{}/tokens/{}", SOLANA_TRACKER_API_BASE, mint);

        let response = self
            .build_request(&url)
            .send()
            .await
            .map_err(|e| Error::Api(format!("Request failed: {}", e)))?;

        if !response.status().is_success() {
            return Err(Error::Api(format!("API error: {}", response.status())));
        }

        let token: TrackerToken = response
            .json()
            .await
            .map_err(|e| Error::Api(format!("Failed to parse response: {}", e)))?;

        Ok(token)
    }

    /// Get token pools
    pub async fn get_pools(&self, mint: &Pubkey) -> Result<Vec<TrackerPool>> {
        let url = format!("{}/tokens/{}/pools", SOLANA_TRACKER_API_BASE, mint);

        let response = self
            .build_request(&url)
            .send()
            .await
            .map_err(|e| Error::Api(format!("Request failed: {}", e)))?;

        if !response.status().is_success() {
            return Err(Error::Api(format!("API error: {}", response.status())));
        }

        let pools: Vec<TrackerPool> = response
            .json()
            .await
            .map_err(|e| Error::Api(format!("Failed to parse response: {}", e)))?;

        Ok(pools)
    }

    /// Get latest tokens
    pub async fn get_latest_tokens(&self, limit: u32) -> Result<Vec<TrackerToken>> {
        let url = format!("{}/tokens/latest?limit={}", SOLANA_TRACKER_API_BASE, limit);

        let response = self
            .build_request(&url)
            .send()
            .await
            .map_err(|e| Error::Api(format!("Request failed: {}", e)))?;

        if !response.status().is_success() {
            return Err(Error::Api(format!("API error: {}", response.status())));
        }

        let tokens: Vec<TrackerToken> = response
            .json()
            .await
            .map_err(|e| Error::Api(format!("Failed to parse response: {}", e)))?;

        Ok(tokens)
    }

    /// Get trending tokens
    pub async fn get_trending(&self, limit: u32) -> Result<Vec<TrackerToken>> {
        let url = format!("{}/tokens/trending?limit={}", SOLANA_TRACKER_API_BASE, limit);

        let response = self
            .build_request(&url)
            .send()
            .await
            .map_err(|e| Error::Api(format!("Request failed: {}", e)))?;

        if !response.status().is_success() {
            return Err(Error::Api(format!("API error: {}", response.status())));
        }

        let tokens: Vec<TrackerToken> = response
            .json()
            .await
            .map_err(|e| Error::Api(format!("Failed to parse response: {}", e)))?;

        Ok(tokens)
    }

    /// Check if token has graduated from Pump.fun to Raydium
    pub async fn has_graduated(&self, mint: &Pubkey) -> Result<bool> {
        let pools = self.get_pools(mint).await?;
        Ok(pools.iter().any(|p| p.dex.to_lowercase() == "raydium"))
    }

    /// Get all Pump.fun pools for a token
    pub async fn get_pumpfun_pools(&self, mint: &Pubkey) -> Result<Vec<TrackerPool>> {
        let pools = self.get_pools(mint).await?;
        Ok(pools
            .into_iter()
            .filter(|p| p.dex.to_lowercase() == "pumpfun")
            .collect())
    }
}

impl Default for SolanaTrackerClient {
    fn default() -> Self {
        Self::new(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_client_creation() {
        let client = SolanaTrackerClient::new(None);
        let _ = client; // Just ensure it compiles
    }
}
