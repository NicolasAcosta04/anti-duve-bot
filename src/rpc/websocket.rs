//! WebSocket client for real-time subscriptions
//!
//! Used as a fallback when gRPC is not available or for specific subscriptions.

use crate::config::RpcSettings;
use crate::{Error, Result};
use solana_client::nonblocking::pubsub_client::PubsubClient;
use solana_client::rpc_config::{RpcTransactionLogsConfig, RpcTransactionLogsFilter};
use solana_sdk::commitment_config::CommitmentConfig;
use solana_sdk::pubkey::Pubkey;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

/// Events emitted by the WebSocket client
#[derive(Debug, Clone)]
pub enum WsEvent {
    /// New transaction logs matching the subscription
    Logs {
        signature: String,
        logs: Vec<String>,
    },
    /// Account update
    AccountUpdate {
        pubkey: Pubkey,
        lamports: u64,
        data: Vec<u8>,
    },
    /// Connection established
    Connected,
    /// Connection lost
    Disconnected,
    /// Error occurred
    Error(String),
}

/// WebSocket client for Solana subscriptions
pub struct WebSocketClient {
    endpoint: String,
    commitment: CommitmentConfig,
}

impl WebSocketClient {
    /// Create a new WebSocket client from settings
    pub fn new(settings: &RpcSettings) -> Self {
        // Convert HTTP endpoint to WebSocket endpoint if needed
        let ws_endpoint = settings.ws_endpoint.clone().unwrap_or_else(|| {
            settings
                .endpoint
                .replace("https://", "wss://")
                .replace("http://", "ws://")
        });

        let commitment = CommitmentConfig::confirmed();

        Self {
            endpoint: ws_endpoint,
            commitment,
        }
    }

    /// Subscribe to logs for a specific program
    pub async fn subscribe_program_logs(
        &self,
        program_id: &Pubkey,
        tx: mpsc::Sender<WsEvent>,
    ) -> Result<()> {
        let endpoint = self.endpoint.clone();
        let program_id = *program_id;
        let commitment = self.commitment;

        tokio::spawn(async move {
            loop {
                info!("Connecting to WebSocket at {}", endpoint);

                match PubsubClient::new(&endpoint).await {
                    Ok(client) => {
                        let _ = tx.send(WsEvent::Connected).await;
                        info!("WebSocket connected, subscribing to program logs");

                        let filter = RpcTransactionLogsFilter::Mentions(vec![program_id.to_string()]);
                        let config = RpcTransactionLogsConfig {
                            commitment: Some(commitment),
                        };

                        match client.logs_subscribe(filter, config).await {
                            Ok((mut stream, _unsub)) => {
                                info!("Subscribed to logs for program {}", program_id);

                                while let Some(log) = stream.as_mut().next().await {
                                    let event = WsEvent::Logs {
                                        signature: log.value.signature,
                                        logs: log.value.logs,
                                    };

                                    if tx.send(event).await.is_err() {
                                        warn!("Channel closed, stopping subscription");
                                        return;
                                    }
                                }

                                warn!("Log subscription stream ended");
                            }
                            Err(e) => {
                                error!("Failed to subscribe to logs: {}", e);
                                let _ = tx.send(WsEvent::Error(e.to_string())).await;
                            }
                        }
                    }
                    Err(e) => {
                        error!("Failed to connect to WebSocket: {}", e);
                        let _ = tx.send(WsEvent::Error(e.to_string())).await;
                    }
                }

                let _ = tx.send(WsEvent::Disconnected).await;
                warn!("WebSocket disconnected, reconnecting in 5 seconds...");
                tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
            }
        });

        Ok(())
    }

    /// Subscribe to account changes for a specific pubkey
    pub async fn subscribe_account(
        &self,
        pubkey: &Pubkey,
        tx: mpsc::Sender<WsEvent>,
    ) -> Result<()> {
        let endpoint = self.endpoint.clone();
        let pubkey = *pubkey;
        let commitment = self.commitment;

        tokio::spawn(async move {
            loop {
                match PubsubClient::new(&endpoint).await {
                    Ok(client) => {
                        let _ = tx.send(WsEvent::Connected).await;

                        let config = solana_client::rpc_config::RpcAccountInfoConfig {
                            encoding: Some(solana_account_decoder::UiAccountEncoding::Base64),
                            commitment: Some(commitment),
                            ..Default::default()
                        };

                        match client.account_subscribe(&pubkey, Some(config)).await {
                            Ok((mut stream, _unsub)) => {
                                debug!("Subscribed to account {}", pubkey);

                                while let Some(response) = stream.as_mut().next().await {
                                    let account_data = response.value;
                                    let data = match &account_data.data {
                                        solana_account_decoder::UiAccountData::Binary(data, _) => {
                                            base64::Engine::decode(
                                                &base64::engine::general_purpose::STANDARD,
                                                data,
                                            )
                                            .unwrap_or_default()
                                        }
                                        _ => vec![],
                                    };

                                    let event = WsEvent::AccountUpdate {
                                        pubkey,
                                        lamports: account_data.lamports,
                                        data,
                                    };

                                    if tx.send(event).await.is_err() {
                                        return;
                                    }
                                }
                            }
                            Err(e) => {
                                error!("Failed to subscribe to account: {}", e);
                                let _ = tx.send(WsEvent::Error(e.to_string())).await;
                            }
                        }
                    }
                    Err(e) => {
                        error!("Failed to connect: {}", e);
                        let _ = tx.send(WsEvent::Error(e.to_string())).await;
                    }
                }

                let _ = tx.send(WsEvent::Disconnected).await;
                tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
            }
        });

        Ok(())
    }
}

// Helper trait for stream iteration
use futures::StreamExt;
