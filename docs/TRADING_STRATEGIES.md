# Trading Strategies

## Overview

The bot implements multiple trading strategies that work together to maximize profits while minimizing exposure to "duve" wallets (bundlers/dumpers).

## Strategy 1: Quality Snipe

### Description
Enter positions early on high-quality tokens that meet strict criteria.

### Entry Criteria
1. **Token Score ≥ 60** (configurable)
   - Metadata quality score
   - Holder distribution score
   - Social presence score

2. **Bundled Percentage < 25%** (configurable)
   - Combined holdings of suspected bundled wallets

3. **Top Holder < 20%** (configurable)
   - Largest single wallet holding

4. **No Tracked Wallets** (configurable)
   - Token not held by any known duve wallets

5. **Position Capacity**
   - Current positions < max_positions

### Position Sizing
- Base: `max_buy_sol` from config
- Adjusted by score: `base * (score / 100)`
- Example: Score 80, max_buy 0.1 SOL → 0.08 SOL

### Parameters
```toml
[strategy]
min_score = 60
max_bundled_pct = 25.0
max_top_holder_pct = 20.0
skip_tracked_wallets = true
```

## Strategy 2: Duve Front-Run

### Description
Detect when tracked wallets are about to dump and exit before them.

### Detection Signals

1. **Sell Activity**
   - Tracked wallet initiates sell
   - Severity: CRITICAL
   - Action: EXIT NOW

2. **Transfer Activity**
   - Tracked wallet moves tokens (preparing to dump)
   - Severity: HIGH
   - Action: PREPARE EXIT

3. **Position Threshold**
   - Tracked wallet accumulates > 10% of supply
   - Severity: MEDIUM
   - Action: MONITOR

### Response Actions

| Severity | Action | Timing |
|----------|--------|--------|
| CRITICAL | Full Exit | Immediate |
| HIGH | Partial Exit (50%) | < 1 second |
| MEDIUM | Monitor | Passive |
| LOW | Log | Passive |

### Bundle Priority
When front-running a dump:
1. Build sell transaction
2. Set high Jito tip (2-3x normal)
3. Submit as single-transaction bundle
4. Monitor for landing

## Strategy 3: Momentum Exit

### Description
Exit based on price/volume signals rather than strict TP/SL.

### Exit Triggers

1. **Price Target Hit**
   - Position value ≥ entry * (1 + take_profit_pct/100)
   - Example: 2x at take_profit_pct = 100

2. **Stop Loss Hit**
   - Position value ≤ entry * (1 - stop_loss_pct/100)
   - Example: -50% at stop_loss_pct = 50

3. **Volume Spike**
   - Sudden increase in sell volume
   - May indicate incoming dump

4. **Time Limit**
   - Position held > max_hold_time_secs
   - Prevents capital lock-up

### Parameters
```toml
[strategy]
take_profit_pct = 100.0    # Exit at 2x
stop_loss_pct = 50.0       # Exit at -50%
max_hold_time_secs = 3600  # Exit after 1 hour
```

## Risk Management

### Position Limits
- **Max Positions**: 5 concurrent positions
- **Max SOL Per Trade**: 0.1 SOL
- **Total Exposure**: max_positions * max_buy_sol = 0.5 SOL

### Slippage Control
- Default: 500 bps (5%)
- Higher for urgent exits (tracked wallet activity)
- Lower for normal trades

### Priority Fees
- Normal: 100,000 lamports (0.0001 SOL)
- Urgent: 500,000 lamports (0.0005 SOL)
- Jito tip: 10,000 lamports minimum

## Scoring Weights

| Factor | Weight | Description |
|--------|--------|-------------|
| Metadata | 30% | Ticker, name, image quality |
| Distribution | 40% | Holder concentration, bundled % |
| Socials | 15% | Twitter, Telegram, website |
| Activity | 15% | Trading volume, holder growth |

### Score Calculation
```
total = (metadata * 0.30) + (distribution * 0.40) + (socials * 0.15) + (activity * 0.15)
```

## Example Trade Flow

```
1. New token "PEPE2" created on Pump.fun
   └─ gRPC stream detects creation

2. Analysis begins
   ├─ Fetch metadata: name="Pepe 2.0", symbol="PEPE2", image=✓
   ├─ Analyze holders: top=12%, bundled=8%
   ├─ Check tracked wallets: none found
   └─ Calculate score: 75/100

3. Entry decision
   ├─ Score 75 ≥ min 60 ✓
   ├─ Bundled 8% < max 25% ✓
   ├─ Top holder 12% < max 20% ✓
   ├─ No tracked wallets ✓
   └─ DECISION: BUY

4. Execute buy
   ├─ Amount: 0.075 SOL (0.1 * 0.75)
   ├─ Build Pump.fun buy instruction
   ├─ Wrap in Jito bundle with tip
   └─ Submit and confirm

5. Monitor position
   ├─ Entry: 0.075 SOL
   ├─ Take profit: 0.15 SOL (2x)
   └─ Stop loss: 0.0375 SOL (-50%)

6. Exit trigger (example: take profit)
   ├─ Current value: 0.16 SOL > 0.15 SOL TP
   ├─ Build Pump.fun sell instruction
   ├─ Wrap in Jito bundle
   └─ Submit and confirm

7. Record result
   ├─ Entry: 0.075 SOL
   ├─ Exit: 0.16 SOL
   └─ Profit: +0.085 SOL (+113%)
```
