# TKS Node release notes

Professional changelog for [GitHub Releases](https://github.com/TokenKickstarter/tokenkickstarter-node/releases). The release workflow merges the section for the tagged version with `.github/release-footer.md`.

---

## v0.1.31

**TKS L1 `spec_version 414` — Native EVM Staking (`0x0800`) + Session (`0x0801`) Precompiles, Adaptive Block Rewards, & Live WSS Seed Config** — enables MetaMask / `wagmi` native NPoS staking on Chain `7779`, cuts unbonding to 14 days, replaces flat `15 TKS/block` issuance with a spam-resistant adaptive curve (`0.0001 -> 2.0 TKS/block`), and updates all bootnode/seed scripts to match live infrastructure.

### Runtime (`spec_version 413` → `414`, forkless upgrade)

- **Staking Precompile (`0x0000000000000000000000000000000000000800`):**
  - Writes: `bond`, `bondExtra`, `unbond`, `rebond`, `withdrawUnbonded()` (auto-reads on-chain `SlashingSpans`, including legacy `controller != stash` accounts), `validate`, `nominate`, `chill`, `setPayee`, `payoutStakers`.
  - Reads: `minValidatorBond`, `minNominatorBond`, `bondingDuration`, `historyDepth`, `validatorCount`, `currentEra`, `activeEra`, `eraTotalStake`, `estimatedBlockReward`, `ledger`, `unlockingChunks`, `payee`, `validators`, `nominators`, `activeValidators`.
- **Session Precompile (`0x0000000000000000000000000000000000000801`):**
  - `setKeys(bytes,bytes)` (strict 64-byte Aura + GRANDPA check, rejects all-zero full or half keys, caps proof at 256 bytes), `purgeKeys()`, and `nextKeys(address)`.
- **Security Hardening:**
  - Enforces `msg.value == 0` on every call to both precompiles (prevents permanent fund locks).
  - Rejects `STATICCALL` and `DELEGATECALL`/`CALLCODE` on all mutating calls; dispatches strictly as `RawOrigin::Signed(caller)`.
  - Charges `ENTRY_BASE_GAS = 500` on every call to prevent free invalid-selector probing, bounds-checks all dynamic ABI reads, and emits Solidity `Error(string)` reverts.
- **Economics & Unbonding:**
  - `BondingDuration = 56` eras (14 days at 6h eras), `SlashDeferDuration = 52` eras (13 days, `< BondingDuration`), `HistoryDepth = 112` eras (28 days payout buffer).
  - Adaptive `TksEraPayout`: `0.0001 -> 2.0 TKS/block` scaled linearly by `total_staked / total_issuance` up to `50%` staked (clamped above `50%`, max `~6.31%/yr` on 1B, `80%` stakers / `20%` treasury), implemented with `U256` overflow-safe integer math.

### Tooling, Networking & Docs

- Added Solidity/JSON ABIs (`network/abi/`), multi-page 6-hour `network/payout-keeper.mjs`, and rollout guide `network/STAKING-PRECOMPILE-UPGRADE.md`.
- Updated live bootnode (`144.91.122.247:30333`) and Cloudflare-proxied WSS seeds (`seed.tokenkickstarter.{com,ink,xyz,pw}`, `seed.tkstoken.com`, `seed.tksscan.com` on `/tcp/443/wss/`) across operator scripts, Docker configs, and wiki docs.
- Note: Automatic slashing remains inactive until `EquivocationReportSystem` + `pallet_offences` are wired in a future runtime upgrade.

---

## v0.1.29

**5-Layer Business-Standard Anti-Flood & Unlinkable Contact Mailbox Architecture** — protects public directory slots, separates unknown request mailboxes from unlinkable contact mailboxes, enforces sender Sybil resistance (ECDSA + on-chain trust cache / Hashcash PoW), and upgrades relay eviction and edge subnet limits.

### Security & Architecture

- **Layer 1 — Authenticated single-slot `peer-dir-v1:*` directory writes ([`cipher-relay`](cipher-relay/src/lib.rs)):**
  - Enforces mailbox-owner secp256k1 ECDSA authentication (`TKS-CIPHER-STORE-V1`) on `/store` & `/store/batch` writes targeting `peer-dir-v1:*`, enforces `MAX_PEER_DIR_BYTES = 64 KiB`, and replaces in place so at most one newest-timestamp `SignedPeerBundle` slot is stored per identity (with signed `X-TKS-*` mesh forwarding).
- **Layer 2 — Unlinkable `contact-v1:*` capability mailboxes ([`security.rs`](cipher-relay/src/security.rs), [`signal.rs`](cipher-relay/src/signal.rs)):**
  - Supports deterministic unlinkable `contact-v1:<sha256>` delivery mailboxes derived per peer over HKDF (`TKS-CIPHER-AUTH-V1` verified without linking back to the user's public `0x...` address) across HTTP `/fetch`, `/ack`, `/store`, and WebSocket `/ws`.
- **Layer 3 — Sybil-resistant `/store` & `/store/batch` admission (`TKS-CIPHER-STORE-V1` + Tier A On-Chain Gate / Tier B Hashcash PoW):**
  - Verifies sender ECDSA signature binding recipient, payload SHA-256, and timestamp (`X-TKS-Ts`, `X-TKS-Sig`).
  - Exempts accounts with non-zero on-chain TKS balance (`eth_getBalance`) or `NameRegistry::ReverseLookup` registration (bounded 120s RPC cache); requires valid `X-TKS-Pow` Hashcash stamps (`CIPHER_POW_BITS`, `429` + `X-TKS-Pow-Required-Bits` challenge) for unregistered zero-balance accounts.
- **Layer 4 — Partitioned `ShardedChunkStore` quotas & cold eviction:**
  - Tracks per-recipient chunk/byte caps (`2_000` chunks / `32 MiB`), per-sender request sub-quotas (`64` chunks / `8 MiB`), idempotent `message_id` replacement, and isolated `200`-chunk / `4 MiB` FIFO ring-buffer cold eviction so unverified spam cannot evict or block verified/contact deliveries.
- **Layer 5 — Edge `/24` & `/64` subnet rate-limit templates ([`network/nginx/relay-http-zones.conf`](network/nginx/relay-http-zones.conf), [`network/nginx/relay.tokenkickstarter.com.conf`](network/nginx/relay.tokenkickstarter.com.conf)):**
  - Adds Nginx subnet mapping (`/24` IPv4, `/64` IPv6) and dedicated `/store` + `/store/batch` throttling alongside `v0.2.7` CLI defaults.

---

## v0.1.28

**Relay ECDSA auth, SSRF elimination, & per-IP rate limiting** — closes unauthenticated mailbox tampering/WS hijacking and removes the legacy `/relay` SSRF `RpcProxy` path.

### Security & Hardening

- **`cipher-relay` (`security.rs`, `lib.rs`, `signal.rs`):**
  - **Eliminate `/relay` `RpcProxy` SSRF:** disable `RelayRequest::RpcProxy` (`403` / `"RpcProxy disabled for security"`), preventing arbitrary internal POST forwarding.
  - **ECDSA wallet ownership auth (`CIPHER_REQUIRE_CLIENT_SIG`, default `true`):** verify `secp256k1` `TKS-CIPHER-AUTH-V1` signatures (`X-TKS-Ts` / `X-TKS-Sig`, 5-minute replay window) across private `/fetch`, all `/ack` (including `peer-dir-v1:*` directory bundles), `/register`, `/relay`, and `GET /ws?addr=...&ts=...&sig=...`; keeps `0000...` relay probe and read-only `peer-dir-v1:*` discovery lookups compatible.
  - **Rate limiting & memory/mailbox bounds:** trusted-proxy IP extraction (only honoring `X-Real-IP` / `X-Forwarded-For` from loopback), per-IP fixed-window rate limiter (`CIPHER_RATE_LIMIT_PER_MIN`, `429`), `MAX_CHUNKS_PER_RECIPIENT = 2000`, `MAX_WS_CONN_PER_IP = 32`, bounded `SignalHub` session/queue tables, and per-socket WS frame throttling (`120` msgs / `10s`).
  - **Docker / Compose defaults:** updated [network/docker-compose-3nodes-2cli.yml](network/docker-compose-3nodes-2cli.yml) with `--rpc-rate-limit`, `--rpc-max-connections`, `--rpc-max-batch-request-len`, strict `127.0.0.1` bindings, and Nginx route hardening ([network/nginx/relay.tokenkickstarter.com.conf](network/nginx/relay.tokenkickstarter.com.conf)).

---

## v0.1.27

**Security hardening & release deploy fix** — locks down reverse-proxied relay/shard endpoints, bounds HTTP/WS body sizes, adds SSRF guards on mesh fanout, and defaults standalone binaries to `127.0.0.1` binding.

### Security & Hardening

- **`cipher-relay`:** fix Nginx loopback bypass on `POST /signal/push` (`X-Forwarded-For` / `X-Real-IP` / `Forwarded` never auto-trust loopback), constant-time `X-TKS-Federated-Push-Key` check, `16 MiB` POST & `1 MiB` `/internal/push` body caps (`413 Payload Too Large`), `addr` & WS payload validation, SSRF IP/hostname filtering on outbound mesh replication/push, and default `CIPHER_BIND_ADDR=127.0.0.1` for bare-metal runs.
- **`cipher-shard-executor`:** authorize `/ingest` & `/ingest/batch` (`X-TKS-Shard-Ingest-Key` or unproxied loopback), enforce `16 MiB` body cap, serialize JSON responses safely with `serde_json::json!`, and default `CIPHER_BIND_ADDR=127.0.0.1`.
- **Docker & Ops:** `Dockerfile` sets container-internal `CIPHER_BIND_ADDR=0.0.0.0` (preserving `network/docker-compose-live.yml` `127.0.0.1:` host mappings); `network/tks-node.service` drops `--rpc-external --rpc-cors all`; `network/scripts/vps-docker-github-release.sh` verifies standalone `SHA256SUMS.txt` assets directly.

---

## v0.1.26

**High-throughput Cipher relay/shard pipeline + L1 `specVersion 413` slot calibration** — eliminates HTTP/WS bottlenecks, removes global shard ingest locking, and aligns 1-second Aura slot headroom with `SLOT_GAS_CAP`.

### Features & Performance

- **`cipher-relay`:** 64-shard `ShardedChunkStore`, `.with_upgrades()` for reliable HTTP 101 WebSocket upgrades on `:4002/ws` & `:4003`, pooled shared `reqwest::Client`, `DiscoveryCache`, `POST /store/batch`, and batch shard forwarding (`POST /ingest/batch` with `/ingest` fallback).
- **`cipher-shard-executor`:** per-shard `Mutex<ShardSlot>` locks with atomic `total_pending`, `POST /ingest/batch`, and lock-free Merkle/DA + atomic `.tmp` + `rename` anchor JSON sealing.
- **`tks-chain-node` anchor worker:** sorted `anchor_*.json` sweep with sequential `pending_nonce` tracking across ticks.
- **`cipher-loadtest`:** pooled HTTP client + `--batch-size` + `--shard-url` benchmarking support.

### Runtime (`specVersion 413`)

- **`pallet-adaptive-gas`:** tightened `SLOT_GAS_CAP` from `35_000_000` to `25_000_000` (50% of `50M` floor).
- **Aura / weights (`runtime` & `service.rs`):** kept `MILLISECS_PER_BLOCK = 1000` (`chainId 7779`), aligned `WEIGHT_MILLISECS_PER_BLOCK = 700` + `AUTHORING_WEIGHT_HEADROOM_MS`, and tightened Aura `block_proposal_slot_portion` to `0.55` (max `0.75`).

### Deploy

1. Tag **v0.1.26**, wait for GitHub Release assets (`tks-chain-node` + `tks_runtime.compact.compressed.wasm`).
2. VPS: `VERSION=v0.1.26 bash network/scripts/vps-docker-github-release.sh`.
3. Runtime upgrade (`412 -> 413`): `TKS_WASM=/opt/tks-docker/config/tks_runtime.compact.compressed.wasm bash network/scripts/live-multisig-sudo-set-code.sh`.
4. Verify: `bash network/scripts/vps-docker-audit.sh`, `bash network/scripts/anchor-store-smoke.sh`, and `EXPECTED_SPEC=413 bash network/scripts/public-rpc-test.sh`.

---

## v0.1.25

**Cipher relay `/fetch` hotfix** — HTTP mailbox no longer blocks on libp2p chunk pull when messages are already stored locally.

### Fixes

- **`POST /fetch`:** return local chunks immediately; optional 2s HyperSwarm pull only when inbox is empty (fixes hung fetch / empty recv on CLI).

### Deploy

1. Tag **v0.1.25**, upgrade VPS: `VERSION=v0.1.25 bash network/scripts/vps-docker-github-release.sh`.

---

## v0.1.24

**Cipher signal mesh + embedded WS** — one binary for relay, discovery, and instant push (no Node sidecar required).

### Features

- **Embedded signal server** (`cipher-relay/src/signal.rs`): WebSocket `/ws?addr=…`, localhost `/internal/push`, default port **4003** (`--cipher-embedded-signal`, on by default).
- **Federated push (Phase 2):** `POST /signal/push` on relay; mesh fanout to peer validators after `/store` (`CIPHER_FEDERATED_PUSH_KEY` / `--cipher-federated-push-key`).
- **Discovery:** gossip + `GET /discovery` advertise **`federated_push`** and **`signal_ws`** per relay.
- **Ops:** Cipher stack **on by default**; `--disable-cipher-stack` to turn off; public URL via `CIPHER_PUBLIC_RELAY_URL` (see [`network/SIGNAL-MESH.public.md`](network/SIGNAL-MESH.public.md)).

### Fixes

- **Build:** enable clap **`env`** feature so `CIPHER_*` / `#[arg(env = …)]` compiles on release CI.

### Deploy

1. Tag **v0.1.24**, wait for GitHub Release assets.
2. VPS: `VERSION=v0.1.24 bash network/scripts/vps-docker-github-release.sh`.
3. Nginx: `/signal/push` → relay `:4002`, `/ws` → `:4003` (embedded signal in node).
4. Set **`CIPHER_PUBLIC_RELAY_URL`** (+ shared **`CIPHER_FEDERATED_PUSH_KEY`** across validators for push mesh).

---

## v0.1.23

**Cipher discovery fix** — clients no longer treat shard ingest hosts as message relays.

### Changes

- **`GET /discovery`:** each `relays[]` entry includes **`message_relay`** (`false` for `shard.*` / `:4010` ingest vhosts).
- Reference nginx snippet: **`network/nginx/relay.tokenkickstarter.com.conf`** (fast `/fetch` → `127.0.0.1:4002`).

### Deploy

1. Tag **v0.1.23**, upgrade VPS Docker binary (`VERSION=v0.1.23`).
2. Apply relay vhost nginx (no long-poll buffering on `/fetch`).

---

## v0.1.22

**Cipher federated messaging** — instant WebSocket push + discovery; same runtime as v0.1.21 unless you also run `set_code`.

### Features

- **Relay → signal push:** after `POST /store`, relay notifies co-located signal server (`/internal/push`) for ~100ms delivery to online peers.
- **Discovery:** `GET /discovery` advertises `signal_ws` / `self_signal_ws` per validator (no fixed hostname required).
- **CLI flags:** `--cipher-public-signal-ws`, `--cipher-signal-push-url` (default `http://127.0.0.1:4003/internal/push`).
- **`network/vps-signal-server`:** Node.js WS hub + internal push endpoint (deploy beside relay on :4003).

### Fixes

- **HTTP `/fetch`:** JSON error path no longer breaks the HTTP handler.
- **VPS Docker script:** SHA256 verify uses unpacked binary name from release `SHA256SUMS.txt`.

### Deploy

1. Tag **v0.1.22**, wait for GitHub Release assets.
2. On VPS: `VERSION=v0.1.22 bash network/scripts/vps-docker-github-release.sh`.
3. `cd network/vps-signal-server && ./deploy.sh` (or refresh container) and nginx `/ws` → :4003.
4. Start node with `--cipher-public-relay-url` and `--cipher-public-signal-ws` pointing at your domain.

---

## v0.1.21

**Governance / VPS hotfix** — same runtime **spec 413** WASM as v0.1.20; no genesis change.

### Fixes

- **Extrinsic signing:** CLI multisig / fund / shard helpers sign with **on-chain** `spec_version` + `transaction_version` from RPC (fixes `Transaction has a bad signature` when binary is ahead of live runtime during `multisig-sudo-set-code`).

### Deploy

1. Tag **v0.1.21**, wait for GitHub Release assets.
2. On VPS (`/opt/tks-docker`): `VERSION=v0.1.21 bash network/scripts/vps-docker-github-release.sh` (Docker binary only, no purge).
3. Run **`live-multisig-sudo-set-code.sh`** with existing `config/tks_runtime.compact.compressed.wasm` if spec is still 412.

---

## v0.1.20

**R6 investor audit remediation.** Runtime **spec 413** (`set_code` required on live chain).

### Fixes

- **Gas enforcement:** `AdaptiveWeightPerGas` ties block weight to live `CurrentGasLimit` (fixes blocks where `gasUsed` could exceed `gasLimit` under load). Harness: `network/scripts/assert-block-gas-limits.py`, `run-r6-20k-evidence.sh`.
- **Anchors:** batch `msg_id` dedupe (relay + ingest); [`ANCHOR-VERIFICATION.public.md`](network/ANCHOR-VERIFICATION.public.md).
- **Multisig:** timepoint-safe approve (v0.1.19+); live smoke script [`live-multisig-sudo-force-rotate.sh`](network/scripts/live-multisig-sudo-force-rotate.sh).
- **Shard HTTP:** `/stats`, `/discovery`, `POST /ack` (non-404) on shard vhost.
- **Hygiene:** `LICENSE`, CI (`ci.yml`), Frontier pinned to `0eeb4266`, release builds refuse implicit Alice/Bob chain without `TKS_ALLOW_DEV_CHAIN`.
- **Docs:** README finality / 500k / HyperSwarm scope; [`R6-AUDIT-RESPONSE.md`](network/R6-AUDIT-RESPONSE.md).

### Deploy

1. Tag **v0.1.20**, upgrade VPS Docker (no purge).
2. Submit **spec 413** WASM via multisig → sudo.
3. Run **`run-r6-20k-evidence.sh`** ×3 on VPS; attach logs to investor packet.

---

## v0.1.19

R4 audit closure — **no genesis change** (same `0x28a554…`).

### Fixes

- **Published bootnodes:** `tks-network-spec-raw.json` + [`network/bootnodes.public.txt`](network/bootnodes.public.txt) use public VPS P2P (`144.91.122.247:30333`); `build-tks-network-spec.sh` overwrites dev `127.0.0.1` from `build-spec`.
- **Multisig:** `multisig-sudo-force-rotate` waits for on-chain **timepoint** before `approve_as_multi`; **`production multisig-list-pending`** / **`multisig-cancel-pending`** for stuck calls.
- **Anchors:** shard batch engine **dedupes `msg_id`** (relay + forwarded ingest no longer double-count on L1).
- **Docs:** [`SUDO-MULTISIG.public.md`](network/SUDO-MULTISIG.public.md) (regen), [`MAINNET-STABILITY.md`](network/MAINNET-STABILITY.md), [`R6-AUDIT-RESPONSE.md`](network/R6-AUDIT-RESPONSE.md).

### Deploy

1. Replace `config/chainspec-raw.json` + `bootnodes.txt` on VPS (`network/scripts/vps-patch-chainspec-bootnodes.sh`).
2. Rebuild Docker image **v0.1.19**, recreate containers (no purge).
3. Run `clear-sudo-multisig-pending.sh` if `multisig-list-pending` shows entries.
4. `./network/scripts/public-rpc-test.sh` and `./network/scripts/verify-sudo-multisig.sh`.

---

## v0.1.17

**New production genesis** (mainnet regen). **Not** a drop-in binary upgrade on old chain data — purge all validator/fullnode data and deploy the release **`tks-network-spec-raw.json`**.

### Node

- **`tks_anchorStats` RPC** — `total_anchors`, `total_messages` for audits.
- **Shard executor `POST /store`** — same JSON as relay (compat for `shard.*` vhosts); prefer relay `/store` in production.
- Wallet tooling: `generate-production-wallets.sh`, `bootstrap-production-genesis.sh`.

### Genesis / sudo

- Sudo **`sudo.key`** matches **pallet-multisig** derivation (`production multisig-account`), not legacy `0xd0ec…`.
- New validator stashes and sudo signers — see [network/GENESIS-ALLOCATION.public.md](network/GENESIS-ALLOCATION.public.md).

### Deploy

1. Publish/release includes **`tks-network-spec-raw.json`** + SHA-256 sidecar.
2. On VPS: copy **production-keys/** (secrets, never in git), raw spec → `config/chainspec-raw.json`, then **`network/scripts/vps-chain-reset-and-up.sh`** or a tagged **`vps-docker-github-release.sh`** (see release section for that version).
3. Re-run **`public-rpc-test.sh`** with new `EXPECTED_GENESIS` from `chain_getBlockHash(0)`.

---

## v0.1.16

Public RPC identity hardening at the **node** (HTTP + WebSocket). **Runtime spec 412 unchanged.**

### Fixes

- **`--rpc-hide-node-identity` works end-to-end:** Patched `sc-service` `gen_rpc_module` removes `system_localPeerId`, `system_localListenAddresses`, `system_peers`, and `system_unstable_networkState` after all RPC modules are merged (no nginx Lua required for audits).
- Ops: public fullnodes should keep `--rpc-hide-node-identity`; reverse-proxy filtering is optional defense-in-depth.

### Deploy

1. Upgrade binary to **v0.1.16**, rebuild Docker, `docker compose up -d --force-recreate` on fullnode.
2. Fullnode Cmd must include `--rpc-hide-node-identity` (see `network/docker-compose-live.yml`).
3. DNS: single **A** record for `rpc` → VPS; grey or orange cloud both OK once SSL vhost serves `rpc` on 443.

---

## v0.1.15

R4 audit follow-up (node + docs). **Runtime spec 412 unchanged** unless you regen genesis for multisig sudo fix.

### Fixes

- **Anchors:** `load_ecdsa_from_seed_text` now derives the signing pair with `//mnemonic` (was `from_legacy_string` → `InvalidTransaction::BadProof`). Anchor submitter uses `TransactionSource::External`.
- **Multisig helper:** `production multisig-account` uses the same encoding as `pallet_multisig::multi_account_id` (`b"modlpy/utilisuba"` prefix). Legacy genesis `0xd0ec…` documented in [network/SUDO-MULTISIG.public.md](network/SUDO-MULTISIG.public.md).
- **Public RPC:** Documented Substrate merge order; use `network/nginx/rpc-deny-node-identity.conf` on the public reverse proxy (v0.1.14 `strip` in `create_full` did not affect `sc_rpc::system`).

### Ops

- `network/scripts/publish-production-chainspec.sh` — pull live raw spec + SHA-256 for releases.

---

## v0.1.14

Audit remediation (node + ops). **No runtime spec bump** — deploy binary + Docker flags on existing spec **412** genesis.

### Fixes

- **Mempool bursts:** `--pool-future-divisor` (default `10`) scales pool caps so the *future* queue matches nominal `--pool-limit` (fixes ~10×2k transfer loss). See [network/TX-POOL-AND-REORG.md](network/TX-POOL-AND-REORG.md).
- **Anchors:** Hybrid shard executor always posts L1 anchors for the node’s `--cipher-shard-id` (was using logical shard indices 1…N → `NotShardValidator`).
- **Anchor signer:** `--cipher-anchor-seed-file` accepts JSON `secretPhrase` / `//URI` (same as production keys).
- **Public RPC:** `--rpc-hide-node-identity` removes `system_localPeerId`, listen addresses, and raw peer lists.
- **Dev keys:** `EthDevSigner` off by default; use `--ethereum-dev-signer` only on dev chains.

### Ops / audit docs

- [network/SUDO-MULTISIG.public.md](network/SUDO-MULTISIG.public.md), [network/GENESIS-ALLOCATION.public.md](network/GENESIS-ALLOCATION.public.md), [network/SHARD-ENDPOINTS.md](network/SHARD-ENDPOINTS.md), [network/AUDIT-READ-ACCESS.md](network/AUDIT-READ-ACCESS.md)
- Regression: `network/scripts/loadtest-20k-transfers.py`
- Release bundle includes `tks-network-spec.template.json` (not local 127.0.0.1 testnet as production spec)

### Deploy (VPS `/opt/tks-docker`)

1. Upgrade binary to **v0.1.14**, rebuild images, `docker compose up -d --force-recreate`
2. Fullnode Cmd must include: `--pool-type fork-aware --pool-future-divisor 10 --rpc-hide-node-identity`
3. Sweep any **//Alice** balance on live chain to treasury (never fund dev H160s on mainnet)

---

## v0.1.13

### Runtime **spec 412** — **new genesis required**

Production mainnet launched on v0.1.12 must **wipe and redeploy** with this release. Balances on v0.1.12 at `0x02…` / `0x03…` “addresses” (truncated compressed pubkeys) **cannot be signed for**; they are not standard Ethereum H160s.

### Fixes

- **`get_account_id_from_seed`:** derive H160 via `fp_account::AccountId20` (Keccak-256 of uncompressed secp256k1 pubkey), matching `EthereumSignature` verification and MetaMask.
- Regenerated **`network/tks-network-spec.json`** and **`tks-network-spec-raw.json`** from existing `production-keys/` (same mnemonics, **correct** recipient addresses).

### Ops

- Re-assemble after key changes: `network/scripts/assemble-tks-network-spec.sh` then `build-tks-network-spec.sh`.
- Audit: `network/scripts/audit-genesis-addresses.py`.
- Coordinate validator **chain-spec replace + purge** on VPS; update `genesis-summary.json` / session keys as needed.
- **Do not** upgrade v0.1.12 in place — genesis hash and all funded H160s change.

---

## v0.1.12

### Runtime **spec 411**

- `pallet-multisig` for production sudo (2-of-N derived account).
- Production genesis tooling: `bootstrap-production-genesis.sh`, Live **TKS Network** spec, HyperSwarm validators at genesis.

### Fixes

- **AccountId20 extrinsics:** Keccak-256 signing for `EthereumSignature` (fixes `bad signature` on `cipher-register-shard` and anchor auto-post).
- **AccountId20 identity:** Cipher/signer accounts match genesis `get_account_id_from_seed` (not raw `pair.public()`).

### Ops

- `cipher-register-shard` requires `--seed-file` (no default `//Alice`).
- `--disable-cipher-stack` for validator-only containers.
- Cipher relay + shard: **GET `/version`** (node version, spec version, chain name, genesis hash).
- `production multisig-sudo-force-rotate` — smoke test for multisig → sudo dispatch.
- Release CI rejects `production-keys` / secret material in artifacts.

---

## v0.1.11

### Ops

- CLI: `tks-chain-node cipher-register-shard` — `ShardRegistry.register_validator` + sudo `force_rotate` via validator RPC (Frontier ECDSA signing).

---

## v0.1.10

### Fixes

- **Cipher auto-anchor:** avoid `SignedPayload::new` on the async executor (fixes node panic when `--cipher-auto-post-anchor` is enabled). Use `SignedPayload::from_raw` with explicit version/genesis data.

### Upgrade (Linux amd64 example)

```bash
VERSION=v0.1.10
curl -L -o tks-chain-node \
  "https://github.com/TokenKickstarter/tokenkickstarter-node/releases/download/${VERSION}/tks-chain-node-${VERSION}-linux-amd64"
chmod +x tks-chain-node
```

---

## v0.1.9

Audit remediation release (code + operator tooling). **Runtime spec 410** — existing chains need `set_code` before pallet fixes apply.

### Fixes

- Hybrid `lifetime_ingress` no longer double-counts when relay forwards to shard ingest on the same node.
- Hybrid snapshot includes `metrics_note` (configured ceilings vs measured TPS).
- `pallet-adaptive-gas`: block gas accumulator capped at `CurrentGasLimit` (no overshoot in metrics).
- `pallet-shard-registry`: optional `require_staked_validators` genesis flag; `register_validator` checks staking ledger when enabled.

### Cipher / L1 anchors

- Node watches `{base-path}/cipher/anchors/` and submits signed `HyperSwarmAnchor::post_anchor` extrinsics (`--cipher-auto-post-anchor`, `--cipher-anchor-seed-file`).
- Embedded shard executor follows on-chain `ShardRegistry::CurrentEpoch` (5s poll).
- Docker live compose: anchor seed mount and auto-post flags documented in [network/docker-compose-live.yml](network/docker-compose-live.yml).

### Production chainspec

- `--chain tks-network` loads [network/tks-network-spec.json](network/tks-network-spec.json) (Live / `TKS Network` template).
- Scripts: [network/scripts/bootstrap-production-genesis.sh](network/scripts/bootstrap-production-genesis.sh), [network/scripts/build-tks-network-spec.sh](network/scripts/build-tks-network-spec.sh).

### Upgrade (Linux amd64 example)

```bash
VERSION=v0.1.9
curl -L -o tks-chain-node \
  "https://github.com/TokenKickstarter/tokenkickstarter-node/releases/download/${VERSION}/tks-chain-node-${VERSION}-linux-amd64"
chmod +x tks-chain-node
# Restart node; mount cipher anchor seed if using auto-post; run set_code for spec 410.
```

---

## v0.1.8

**Recommended production binary** (HyperSwarm RPC and Cipher stack compile cleanly on CI).

### Fixes

- Register HyperSwarm JSON-RPC before `Web3` consumes the shared client `Arc` (`tks_listSwarmValidators`, `tks_hyperswarmNetworkInfo`).

### Includes (from v0.1.4 through v0.1.7)

- Embedded Cipher relay (HTTP `:4002`), shard executor (`:4010`), HyperSwarm libp2p mesh (`:4001`).
- libp2p torrent-style ciphertext chunk pull and mesh HTTP fanout.
- Hybrid throughput controller (`cipher-hybrid`, approximately 1k to 500k aggregate Cipher messaging under load).
- Runtime support for name batch registration and adaptive gas (spec 408/409) in WASM; live chains require a `set_code` upgrade to activate on-chain rules.

### Documentation

- README and `network/` operator guides updated for production flags and upgrades.
- [CIPHER-CLIENT-CHUNKING-SPEC.md](network/CIPHER-CLIENT-CHUNKING-SPEC.md) (512 KiB client pieces).

### Upgrade (Linux amd64 example)

```bash
VERSION=v0.1.8
curl -L -o tks-chain-node \
  "https://github.com/TokenKickstarter/tokenkickstarter-node/releases/download/${VERSION}/tks-chain-node-${VERSION}-linux-amd64"
chmod +x tks-chain-node
# Replace binary and restart systemd or docker compose (keep same --base-path and chainspec)
```

---

## v0.1.7

### Fixes

- Node build: add `serde` and `sp-storage` dependencies for HyperSwarm RPC types.
- Align `StorageProvider::storage_keys` with polkadot-sdk stable2512 (prefix + start key).
- Thread `BE` through `HyperswarmRpc` generics; import `HyperswarmRpc` in `rpc.rs`.

---

## v0.1.6

Release tag only (version bump). Same artifacts intent as v0.1.5 plus client chunking specification document on `main`.

---

## v0.1.5

### Features

- libp2p request-response protocol for ciphertext chunk pull (`/tks-hyperswarm/chunk/1.0.0`).
- Gossip notifications when chunks are available on peers.

---

## v0.1.4

### Features

- HyperSwarm libp2p relay mesh and HTTP discovery endpoint.
- JSON-RPC: `tks_listSwarmValidators`, `tks_hyperswarmNetworkInfo`.
- Mesh fanout for relay redundancy.

---

## v0.1.3

### Features

- `cipher-hybrid`: adaptive Cipher throughput (floor approximately 1k, ceiling approximately 500k aggregate msg/s).
- `pallet-name-registry`: batch unsigned registration path (runtime spec 408).
- `pallet-adaptive-gas`: initial/min block gas targeting approximately 1k L1 TPS at idle (spec 409).
- CI fix: capture cipher base path before config move in node service startup.

### Notes

- Cipher aggregate TPS and L1 EVM TPS are separate metrics; see [CIPHER-TKS-THROUGHPUT-SPEC.md](network/CIPHER-TKS-THROUGHPUT-SPEC.md).

---

## v0.1.1

EVM + Frontier node baseline, testnet chainspec, multi-platform release binaries.

---

## v0.1.0

Initial public node release.
