//! Birdeye API client for token data
//!
//! Reference: https://birdeye.so

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;
use std::str::FromStr;

const BIRDEYE_API_BASE: &str = "https://public-api.birdeye.so";

/// Birdeye token data
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BirdeyeToken {
    pub address: String,
    pub symbol: String,
    pub name: String,
    pub decimals: u8,
    #[serde(rename = "logoURI")]
    pub logo_uri: Option<String>,
    pub price: Option<f64>,
    #[serde(rename = "priceChange24h")]
    pub price_change_24h: Option<f64>,
    pub volume24h: Option<f64>,
    #[serde(rename = "marketCap")]
    pub market_cap: Option<f64>,
    pub liquidity: Option<f64>,
}

/// Birdeye price response
#[derive(Debug, Clone, Serialize, Deserialize)]
struct BirdeyePriceResponse {
    success: bool,
    data: Option<BirdeyePriceData>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BirdeyePriceData {
    value: f64,
    #[serde(rename = "updateUnixTime")]
    update_unix_time: i64,
}

/// Birdeye token overview response
#[derive(Debug, Clone, Serialize, Deserialize)]
struct BirdeyeOverviewResponse {
    success: bool,
    data: Option<BirdeyeToken>,
}

/// Birdeye API client
pub struct BirdeyeClient {
    client: reqwest::Client,
    api_key: Option<String>,
}

impl BirdeyeClient {
    /// Create a new Birdeye client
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
            request = request.header("X-API-KEY", key);
        }
        request.header("x-chain", "solana")
    }

    /// Get token price
    pub async fn get_price(&self, mint: &Pubkey) -> Result<f64> {
        let url = format!("{}/defi/price?address={}", BIRDEYE_API_BASE, mint);

        let response: BirdeyePriceResponse = self
            .build_request(&url)
            .send()
            .await
            .map_err(|e| Error::Api(format!("Birdeye request failed: {}", e)))?
            .json()
            .await
            .map_err(|e| Error::Api(format!("Failed to parse Birdeye response: {}", e)))?;

        response
            .data
            .map(|d| d.value)
            .ok_or_else(|| Error::Api("No price data available".to_string()))
    }

    /// Get token overview
    pub async fn get_token_overview(&self, mint: &Pubkey) -> Result<BirdeyeToken> {
        let url = format!("{}/defi/token_overview?address={}", BIRDEYE_API_BASE, mint);

        let response: BirdeyeOverviewResponse = self
            .build_request(&url)
            .send()
            .await
            .map_err(|e| Error::Api(format!("Birdeye request failed: {}", e)))?
            .json()
            .await
            .map_err(|e| Error::Api(format!("Failed to parse Birdeye response: {}", e)))?;

        response
            .data
            .ok_or_else(|| Error::Api("No token data available".to_string()))
    }

    /// Get multiple token prices
    pub async fn get_multi_price(&self, mints: &[Pubkey]) -> Result<Vec<(Pubkey, f64)>> {
        let mut results = Vec::new();
        
        // Birdeye supports batch requests, but for simplicity we'll do individual calls
        // In production, use the multi_price endpoint
        for mint in mints {
            match self.get_price(mint).await {
                Ok(price) => results.push((*mint, price)),
                Err(_) => continue, // Skip failed requests
            }
        }

        Ok(results)
    }

    /// Check if API key is configured
    pub fn has_api_key(&self) -> bool {
        self.api_key.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_client_creation() {
        let client = BirdeyeClient::new(None);
        assert!(!client.has_api_key());

        let client = BirdeyeClient::new(Some("test-key".to_string()));
        assert!(client.has_api_key());
    }
}
