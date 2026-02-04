# Anti-Duve Bot Architecture

## Overview

Anti-Duve Bot is a monolithic Rust binary designed for automated memecoin trading on the Solana blockchain. The primary focus is detecting and avoiding tokens controlled by known "bundlers" who accumulate large positions across multiple wallets and dump on retail traders.

## System Architecture

```
┌─────────────────────────────────────────────────────────────────────┐
│                         Anti-Duve Bot                                │
├─────────────────────────────────────────────────────────────────────┤
│                                                                      │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────┐              │
│  │  Data Layer  │  │  Analysis    │  │   Trading    │              │
│  │              │  │   Layer      │  │    Layer     │              │
│  │ - gRPC      │──│ - Metadata   │──│ - Pump.fun   │              │
│  │ - WebSocket │  │ - Holders    │  │ - Raydium    │              │
│  │ - RPC       │  │ - Scoring    │  │ - Jito       │              │
│  │ - APIs      │  │ - Tracker    │  │              │              │
│  └──────────────┘  └──────────────┘  └──────────────┘              │
│         │                 │                 │                       │
│         └─────────────────┼─────────────────┘                       │
│                           │                                         │
│                    ┌──────────────┐                                 │
│                    │   Strategy   │                                 │
│                    │    Engine    │                                 │
│                    │              │                                 │
│                    │ - Snipe      │                                 │
│                    │ - Exit       │                                 │
│                    │ - Dump Det.  │                                 │
│                    └──────────────┘                                 │
│                                                                      │
└─────────────────────────────────────────────────────────────────────┘
```

## Module Responsibilities

### Core Modules

#### `config/`
- Load and validate TOML configuration files
- Handle environment variable overrides
- Provide type-safe settings structures

#### `wallet/`
- Manage keypairs for signing transactions
- Track SOL and token balances
- Handle wallet security

#### `rpc/`
- **client.rs**: Solana RPC client with retry logic
- **grpc.rs**: Yellowstone gRPC streaming for real-time data
- **websocket.rs**: WebSocket subscriptions as fallback

### Analysis Modules

#### `analysis/`
- **token_metadata.rs**: Fetch and analyze token metadata (name, ticker, image)
- **holder_analysis.rs**: Analyze holder distribution, detect bundled wallets
- **scoring.rs**: Combine all factors into a composite token score
- **wallet_tracker.rs**: Track known "duve" wallets across all tokens

### Trading Modules

#### `trading/`
- **pumpfun.rs**: Buy/sell on Pump.fun bonding curve
- **raydium.rs**: Swap on Raydium AMM (for graduated tokens)
- **jito.rs**: Bundle submission for MEV protection

### Strategy Modules

#### `strategy/`
- **snipe.rs**: Entry strategy for new tokens
- **exit.rs**: Exit management (TP/SL/trailing)
- **dump_detector.rs**: Detect imminent dumps from tracked wallets

### Data Modules

#### `data/`
- **birdeye.rs**: Birdeye API client for token data
- **solana_tracker.rs**: SolanaTracker API for multi-DEX data
- **rugcheck.rs**: Security scanning utilities

## Data Flow

```
1. New Token Detection
   gRPC Stream → Parse Pump.fun TX → Extract Mint

2. Token Analysis
   Fetch Metadata → Analyze Holders → Calculate Score → Check Tracked Wallets

3. Trade Decision
   Score ≥ Threshold? → No Tracked Wallets? → Position Available? → BUY

4. Position Monitoring
   Track Price → Check TP/SL → Monitor Tracked Wallets → EXIT if triggered

5. Exit Execution
   Build Sell TX → Wrap in Jito Bundle → Submit → Confirm
```

## Key Design Decisions

### Why Monolithic?
- **Latency**: No IPC overhead between components
- **Simplicity**: Single binary deployment
- **Debugging**: Easier to trace execution flow

### Why Rust?
- **Performance**: Near-zero overhead, crucial for trading
- **Safety**: Memory safety without garbage collection
- **Ecosystem**: Strong Solana SDK support

### Why Jito Bundles?
- **MEV Protection**: Prevents front-running of trades
- **Atomicity**: All-or-nothing execution guarantees
- **Ordering**: Guaranteed transaction sequence

## Configuration

Configuration is loaded from TOML files with environment variable overrides:

```
config/default.toml    → Base configuration
SOLANA_RPC_ENDPOINT    → Override RPC endpoint
WALLET_PRIVATE_KEY     → Override wallet key
```

## Error Handling

The crate defines a unified `Error` enum in `lib.rs`:
- `Config` - Configuration errors
- `Rpc` - RPC/network errors
- `Trading` - Trade execution errors
- `Analysis` - Token analysis errors
- `Wallet` - Wallet/signing errors
- `Api` - External API errors

## Testing

- Unit tests in each module (`#[cfg(test)]`)
- Integration tests in `tests/`
- Mock data in `tests/fixtures/`

## Logging

Uses `tracing` for structured logging:
- `INFO` - Normal operation events
- `WARN` - Recoverable issues
- `ERROR` - Critical failures
- `DEBUG` - Detailed execution flow
