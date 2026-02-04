//! RPC and streaming client modules

mod client;
mod grpc;
mod websocket;

pub use client::SolanaRpcClient;
pub use grpc::GrpcStreamClient;
pub use websocket::WebSocketClient;
