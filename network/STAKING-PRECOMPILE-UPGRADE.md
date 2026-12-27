# TKS L1 `spec_version 414` — Native EVM Staking Upgrade Guide

## Summary of Changes
- **Precompile `0x0000000000000000000000000000000000000800` (`IStakingPrecompile`):**
  - Writes: `bond(uint256,uint8,address)`, `bondExtra(uint256)`, `unbond(uint256)`, `rebond(uint256)`, `withdrawUnbonded()` (auto-reads `SlashingSpans`), `validate(uint32,bool)`, `nominate(address[])`, `chill()`, `setPayee(uint8,address)`, `payoutStakers(address,uint32)`.
  - Reads: `minValidatorBond()`, `minNominatorBond()`, `bondingDuration()`, `historyDepth()`, `validatorCount()`, `currentEra()`, `activeEra()`, `eraTotalStake(uint32)`, `estimatedBlockReward()`, `ledger(address)`, `unlockingChunks(address)`, `payee(address)`, `validators(address)`, `nominators(address)`, `activeValidators()`.
- **Precompile `0x0000000000000000000000000000000000000801` (`ISessionPrecompile`):**
  - Writes: `setKeys(bytes,bytes)` (exact 64-byte Aura 32B + GRANDPA 32B; rejects all-zero full key or half; proof capped at 256B), `purgeKeys()`.
  - Reads: `nextKeys(address)`.
- **Security guards:**
  - `msg.value == 0` enforced on every call to both precompiles.
  - `STATICCALL` and `DELEGATECALL`/`CALLCODE` rejected on all mutating calls.
  - Strictly dispatches as `RawOrigin::Signed(handle.context().caller)` (1:1 `H160` -> `AccountId20`).
  - Solidity `Error(string)` reverts for clean MetaMask / `viem` / `wagmi` messages.
- **Economics & unbonding:**
  - `BondingDuration = 56` eras (**14 days** at 6h eras).
  - `SlashDeferDuration = 52` eras (**13 days**, `< BondingDuration`).
  - `HistoryDepth = 112` eras (**28 days** claim buffer).
  - Adaptive `TksEraPayout`: `0.0001 -> 2.0 TKS/block`, linear ramp `0% -> 50%` staked (`total_staked / total_issuance`), clamped at `2.0 TKS/block` above `50%` (~`6.31%/yr` max inflation on `1B`), `80%` stakers / `20%` treasury.
- **Slashing status:** `pallet_grandpa::Config` currently uses `EquivocationReportSystem = ()` and neither `pallet_offences` nor `pallet_im_online` is included in `construct_runtime!`. Automatic slashing is inactive until a future upgrade enables it; `withdrawUnbonded()` already auto-reads `SlashingSpans` so it remains future-proof.

## Mainnet Rollout Steps
1. Build release runtime WASM (from `tks-substrate-node`):
   `cargo build --release -p tks-runtime`
   Locate `target/release/wbuild/tks-runtime/tks_runtime.compact.compressed.wasm`.
2. Test end-to-end on a local `--dev` chain with `viem` / MetaMask (`bond`, `setKeys`, `validate`, `nominate`, `chill`, `unbond`, `rebond`, `withdrawUnbonded`, `payoutStakers`).
3. Propose & approve `sudo.sudo(system.setCode(wasm))` using 2 of 3 signatories of the `sudo` multisig (`0x3dc08172df5ab02f8b20d7fe7eadfb41baf008fb`).
   - `SPEC_VERSION_TOLERANCE = 4`, so `v0.1.30` nodes (spec `413`) stay compatible during the forkless upgrade.
4. Raise `staking.validatorCount` above `2` (e.g. `25` or `50`, capped by `MaxWinners = 50`) via `sudo.sudo(staking.setValidatorCount(N))`.
5. Start the 6-hour `payoutStakers` keeper (`network/payout-keeper.mjs`) with a low-balance gas-only wallet (`0 */6 * * *`).
   - Example: `KEEPER_PRIVATE_KEY=0x... TKS_RPC_URL=https://rpc.tokenkickstarter.com node network/payout-keeper.mjs`
   - Note: `activeValidators()` only tracks the *current* session's validators; for historical transitions during the first few eras, `LOOKBACK_ERAS=4` covers 24h cleanly.

## `/validators` Frontend Handoff Notes
- Import `network/abi/IStakingPrecompile.json` (`0x...0800`) and `network/abi/ISessionPrecompile.json` (`0x...0801`).
- Always pass `value: 0n` on every contract write.
- **Gas buffer on "Max":** Always reserve **1–5 TKS** from wallet balance so users can pay gas for `nominate`, `chill`, `unbond`, and `withdrawUnbonded`.
- Update unbonding copy from `7 days` / `28 days` to **`14 days` (`56 eras`, 6h/era)** and clearly distinguish `/validators` (L1 native NPoS) from `/staking` (ETH/BSC ERC-20).
- Display `estimatedBlockReward()` live from on-chain state — do not promise a fixed/guaranteed APY.
- Clearly note that automatic slashing is not yet active on-chain.
