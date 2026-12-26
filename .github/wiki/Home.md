# TKS Node — Wiki Home

**TokenKickstarter (TKS)** is a Layer-1 blockchain built on [Substrate](https://substrate.io) with full Ethereum Virtual Machine compatibility, **1-second blocks** and **GRANDPA finality in about 4–5 seconds** when idle (slower under load), optional embedded Cipher relay and shard services, a libp2p mesh, batch Merkle anchors, adaptive gas, and native NFTs.

---

## Quick Navigation

| Section | Description |
|---------|-------------|
| [Network Overview](Network-Overview) | Chain properties, endpoints, genesis |
| [Getting Started](Getting-Started) | Install, build, run |
| [Running a Node](Running-a-Node) | Full node, dev, testnet |
| [Running a Validator](Running-a-Validator) | Validator setup and key injection |
| [MetaMask & EVM](MetaMask-and-EVM) | Connect wallets and deploy contracts |
| [Architecture](Architecture) | Codebase layout and component overview |
| [Pallet Reference](Pallet-Reference) | All runtime pallets and their purpose |
| [Custom Pallets](Custom-Pallets) | Adaptive gas, HyperSwarm, name registry |
| [RPC API Reference](RPC-API-Reference) | JSON-RPC endpoints and examples |
| [CLI Reference](CLI-Reference) | All command-line flags |
| [Build & Release](Build-and-Release) | CI/CD pipeline and release process |
| [Contributing](Contributing) | Development workflow and standards |
| [Security](Security) | Responsible disclosure policy |

### Cipher and network specs (repository `network/`)

| Document | Topic |
|----------|--------|
| [CIPHER-TKS-THROUGHPUT-SPEC.md](../../network/CIPHER-TKS-THROUGHPUT-SPEC.md) | Hybrid 1k–500k Cipher throughput |
| [HYPERSWARM-PEERS.md](../../network/HYPERSWARM-PEERS.md) | Multi-relay discovery |
| [SHARD-AND-RELAY.public.md](../../network/SHARD-AND-RELAY.public.md) | Relay vs shard roles |
| [CIPHER-CLIENT-CHUNKING-SPEC.md](../../network/CIPHER-CLIENT-CHUNKING-SPEC.md) | Media chunking |
| [R6-AUDIT-RESPONSE.md](../../network/R6-AUDIT-RESPONSE.md) | Audit remediation status |

---

## At a Glance

| Property | Value |
|----------|-------|
| Chain ID | **7779** (`0x1E63`) |
| Native Token | **TKS** (18 decimals) |
| Block Time | **1 second** |
| Block Finality | **GRANDPA** (deterministic) |
| Consensus | **Aura** (production) + **GRANDPA** (finality) |
| Address Format | Ethereum-compatible (20-byte `AccountId20`) |
| EVM | Full — MetaMask, Hardhat, Foundry, wagmi, ethers.js |
| Substrate SDK | [polkadot-sdk stable2512](https://github.com/paritytech/polkadot-sdk) |
| License | MIT |

---

## Key Features

- **Full EVM Compatibility** — Deploy any Solidity contract without modification
- **1-Second Finality** — Aura block production + GRANDPA deterministic finality
- **Adaptive Gas** — Block gas limits scale automatically from 1,500 to 80,000 tx/block
- **HyperSwarm Anchor** — On-chain DHT key anchoring at Layer-1 finality
- **Cipher relay and shards** — Encrypted message plane with optional libp2p mesh (ports 4001–4010)
- **Free Name Registry** — Human-readable on-chain names with no deposit
- **Native NFTs** — Substrate-layer NFT collections independent of EVM
- **NPoS Staking** — Full nominated proof-of-stake validator election

---

## Network Endpoints

| Service | URL |
|---------|-----|
| RPC (HTTP) | `https://rpc.tokenkickstarter.com` |
| RPC (WebSocket) | `wss://rpc.tokenkickstarter.com` |
| Block Explorer | `https://scan.tokenkickstarter.com` |
| Chain ID | `7779` |

### Live Bootnodes & WSS Seeds

| Endpoint | Transport |
|----------|-----------|
| `144.91.122.247:30333` | Direct TCP |
| `seed.tokenkickstarter.com:443` | WSS (Cloudflare proxy) |
| `seed.tkstoken.com:443` | WSS (Cloudflare proxy) |
| `seed.tksscan.com:443` | WSS (Cloudflare proxy) |
| `seed.tokenkickstarter.ink:443` | WSS (Cloudflare proxy) |
| `seed.tokenkickstarter.xyz:443` | WSS (Cloudflare proxy) |
| `seed.tokenkickstarter.pw:443` | WSS (Cloudflare proxy) |

---

## Repository Structure

```
tokenkickstarter-node/
├── node/           Node binary (networking, RPC, CLI)
├── runtime/        WASM runtime (all business logic)
├── pallets/        Custom pallets
│   ├── pallet-adaptive-gas/
│   ├── pallet-hyperswarm-anchor/
│   ├── pallet-name-registry/
│   └── pallet-shard-registry/
├── network/        Operator scripts, chain specs, Cipher specs
├── cipher-relay/   Embedded relay and HyperSwarm mesh
├── cipher-hybrid/  Adaptive throughput controller
└── cipher-shard-executor/  Standalone shard binary
```

---

*This wiki is maintained by the [TokenKickstarter](https://github.com/TokenKickstarter) team.*
