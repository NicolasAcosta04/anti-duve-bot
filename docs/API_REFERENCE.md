# External API Reference

## Solana RPC

### Endpoints
- **Mainnet**: `https://api.mainnet-beta.solana.com` (rate limited)
- **Helius**: `https://mainnet.helius-rpc.com/?api-key=YOUR_KEY`
- **QuickNode**: `https://YOUR_ENDPOINT.quiknode.pro/YOUR_KEY/`

### Key Methods Used

| Method | Purpose |
|--------|---------|
| `getBalance` | Get SOL balance |
| `getAccountInfo` | Get account data |
| `getTokenAccountsByOwner` | Get token accounts |
| `getTokenLargestAccounts` | Get top token holders |
| `getTokenSupply` | Get token total supply |
| `getLatestBlockhash` | Get recent blockhash |
| `sendTransaction` | Submit transaction |

### Rate Limits
- Public RPC: ~10 requests/second
- Helius Free: ~50 requests/second
- Helius Paid: Higher limits

**Reference**: https://solana.com/docs/rpc

---

## Yellowstone gRPC

### Endpoints
- **Triton**: Contact for access
- **QuickNode**: Marketplace add-on
- **Helius**: Enhanced WebSockets alternative

### Subscription Types

```protobuf
// Subscribe to transactions
SubscribeRequestFilterTransactions {
    vote: bool,
    failed: bool,
    account_include: string[],
    account_exclude: string[]
}

// Subscribe to accounts
SubscribeRequestFilterAccounts {
    account: string[],
    owner: string[],
    filters: MemcmpFilter[]
}
```

### Key Features
- Transaction streaming
- Account update streaming
- Slot notifications
- ~50-100ms latency

**Reference**: https://docs.triton.one/project-yellowstone/dragons-mouth-grpc-subscriptions

---

## Jito Block Engine

### Endpoints
- **Mainnet**: `https://mainnet.block-engine.jito.wtf`
- **WebSocket Tips**: `wss://bundles-api-rest.jito.wtf/api/v1/bundles/tip_stream`

### API Methods

#### sendBundle
Submit a bundle of transactions.

```json
{
    "jsonrpc": "2.0",
    "id": 1,
    "method": "sendBundle",
    "params": [["base58_tx_1", "base58_tx_2"]]
}
```

#### getBundleStatuses
Check bundle status.

```json
{
    "jsonrpc": "2.0",
    "id": 1,
    "method": "getBundleStatuses",
    "params": [["bundle_id"]]
}
```

### Tip Accounts
```
96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5
HFqU5x63VTqvQss8hp11i4wVV8bD44PvwucfZ2bU7gRe
Cw8CFyM9FkoMi7K7Crf6HNQqf4uEMzpKw6QNghXLvLkY
ADaUMid9yfUytqMBgopwjb2DTLSokTSzL1zt6iGPaS49
DfXygSm4jCyNCybVYYK6DwvWqjKee8pbDmJGcLWNDXjh
ADuUkR4vqLUMWXxW9gh6D6L8pMSawimctcNZ5pGwDcEt
DttWaMuVvTiduZRnguLF7jNxTgiMBZ1hyAumKUiL2KRL
3AVi9Tg9Uo68tJfuvoKvqKNWKkC5wPdSSdeBnizKZ6jT
```

### Constraints
- Max 5 transactions per bundle
- Minimum tip: 1,000 lamports
- Tip must be in LAST transaction

**Reference**: https://jito-labs.gitbook.io/mev/searcher-resources/bundles

---

## Pump.fun

### Program ID
`6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P`

### Fee Recipient
`CebN5WGQ4jvEPvsVU4EoHEpgzq1VV7AbicfhtW4xC9iM`

### Bonding Curve PDA
```rust
Pubkey::find_program_address(
    &[b"bonding-curve", mint.as_ref()],
    &pump_program_id
)
```

### Instructions

| Name | Discriminator |
|------|---------------|
| Buy | `0x66063d1201daebea` |
| Sell | `0x33e685a4017f83ad` |

**Reference**: https://github.com/s6nqou/pump-anchor

---

## PumpPortal API

### Base URL
`https://pumpportal.fun`

### Trading Endpoint
`POST /api/trade?api-key=YOUR_KEY`

#### Buy Request
```json
{
    "action": "buy",
    "mint": "TOKEN_ADDRESS",
    "amount": 0.1,
    "denominatedInSol": true,
    "slippage": 5,
    "priorityFee": 0.0001
}
```

#### Sell Request
```json
{
    "action": "sell",
    "mint": "TOKEN_ADDRESS",
    "amount": "100%",
    "denominatedInSol": false,
    "slippage": 5,
    "priorityFee": 0.0001
}
```

### Fee
0.5% per trade

**Reference**: https://pumpportal.fun/trading-api/

---

## Birdeye

### Base URL
`https://public-api.birdeye.so`

### Headers
- `X-API-KEY`: Your API key
- `x-chain`: `solana`

### Endpoints

#### Get Price
`GET /defi/price?address={mint}`

#### Get Token Overview
`GET /defi/token_overview?address={mint}`

#### Get Multi Price
`GET /defi/multi_price?list_address={mint1},{mint2}`

**Reference**: https://docs.birdeye.so

---

## SolanaTracker

### Base URL
`https://data.solanatracker.io`

### Endpoints

#### Get Token
`GET /tokens/{mint}`

#### Get Token Pools
`GET /tokens/{mint}/pools`

#### Get Latest Tokens
`GET /tokens/latest?limit=N`

#### Get Trending
`GET /tokens/trending?limit=N`

**Reference**: https://solanatracker.io/data-api

---

## Rate Limit Guidelines

| Service | Free Tier | Paid Tier |
|---------|-----------|-----------|
| Solana Public RPC | ~10/s | N/A |
| Helius | 50/s | 500+/s |
| Birdeye | Limited | Higher |
| SolanaTracker | Limited | Higher |
| PumpPortal | Limited | Higher |

### Best Practices
1. Implement exponential backoff on rate limit errors
2. Cache responses where appropriate
3. Batch requests when possible
4. Use WebSocket/gRPC for real-time data instead of polling
