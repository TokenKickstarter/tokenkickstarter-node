//! Frontier EVM precompile exposing `pallet-staking` at `0x...0800`.
//!
//! Safety guarantees:
//! - Rejects `msg.value > 0` on EVERY call (prevents permanent fund lock).
//! - Rejects `STATICCALL` and `DELEGATECALL`/`CALLCODE` on all mutating calls.
//! - Dispatches strictly as `RawOrigin::Signed(handle.context().caller)` (1:1 H160 -> AccountId20).
//! - `withdrawUnbonded()` auto-reads `SlashingSpans::<R>::get(&caller)` on-chain.
//! - Charges accurate gas via `GasWeightMapping` on writes and base+item gas on reads.

use alloc::vec::Vec;
use core::marker::PhantomData;
use fp_evm::{Precompile, PrecompileFailure, PrecompileHandle, PrecompileResult};
use frame_support::dispatch::{GetDispatchInfo, PostDispatchInfo};
use frame_support::traits::Get;
use pallet_evm::AddressMapping;
use pallet_staking::{RewardDestination, ValidatorPrefs};
use sp_core::H160;
use sp_runtime::traits::{Dispatchable, StaticLookup};
use sp_runtime::Perbill;

use crate::precompile_abi::{
    dispatch_call, encode_address_array, ensure_min_args, ensure_mutable_call, ensure_zero_value,
    push_bool, push_h160, push_u128, push_u32, push_u64, push_u8, read_address_array, read_bool,
    read_h160, read_selector, read_u128, read_u32, read_u8, revert, succeed, ENTRY_BASE_GAS,
    VIEW_BASE_GAS, VIEW_PER_ITEM_GAS,
};

/// Precompile address: `0x0000000000000000000000000000000000000800`.
pub const STAKING_PRECOMPILE_ADDRESS: u64 = 0x0800;

/// Verified Solidity selectors (`keccak256(sig)[0..4]`).
pub mod selectors {
    // State-changing
    pub const BOND: [u8; 4] = [0x70, 0xc4, 0x87, 0x66]; // bond(uint256,uint8,address)
    pub const BOND_EXTRA: [u8; 4] = [0xea, 0xca, 0x88, 0xde]; // bondExtra(uint256)
    pub const UNBOND: [u8; 4] = [0x27, 0xde, 0x9e, 0x32]; // unbond(uint256)
    pub const REBOND: [u8; 4] = [0xea, 0xff, 0xb3, 0xf9]; // rebond(uint256)
    pub const WITHDRAW_UNBONDED: [u8; 4] = [0x6e, 0x37, 0x3b, 0xef]; // withdrawUnbonded()
    pub const VALIDATE: [u8; 4] = [0x6f, 0xc1, 0x67, 0xfd]; // validate(uint32,bool)
    pub const NOMINATE: [u8; 4] = [0x19, 0xf2, 0xfd, 0xad]; // nominate(address[])
    pub const CHILL: [u8; 4] = [0x2b, 0x8a, 0x3a, 0xe6]; // chill()
    pub const SET_PAYEE: [u8; 4] = [0xac, 0xf9, 0x9b, 0x04]; // setPayee(uint8,address)
    pub const PAYOUT_STAKERS: [u8; 4] = [0x6d, 0x4f, 0xc2, 0x5a]; // payoutStakers(address,uint32)

    // Read-only views
    pub const MIN_VALIDATOR_BOND: [u8; 4] = [0xc2, 0x86, 0x15, 0xa3]; // minValidatorBond()
    pub const MIN_NOMINATOR_BOND: [u8; 4] = [0x51, 0x02, 0x6c, 0xd4]; // minNominatorBond()
    pub const BONDING_DURATION: [u8; 4] = [0xc3, 0x22, 0x26, 0xf7]; // bondingDuration()
    pub const HISTORY_DEPTH: [u8; 4] = [0xfd, 0xad, 0x31, 0x4c]; // historyDepth()
    pub const VALIDATOR_COUNT: [u8; 4] = [0x0f, 0x43, 0xa6, 0x77]; // validatorCount()
    pub const CURRENT_ERA: [u8; 4] = [0x97, 0x36, 0x28, 0xf6]; // currentEra()
    pub const ACTIVE_ERA: [u8; 4] = [0xc2, 0xf1, 0x92, 0xcb]; // activeEra()
    pub const ERA_TOTAL_STAKE: [u8; 4] = [0xb9, 0xde, 0x57, 0x16]; // eraTotalStake(uint32)
    pub const ESTIMATED_BLOCK_REWARD: [u8; 4] = [0x1c, 0xf6, 0x5f, 0xb0]; // estimatedBlockReward()
    pub const LEDGER: [u8; 4] = [0xfb, 0xfa, 0x94, 0x1f]; // ledger(address)
    pub const UNLOCKING_CHUNKS: [u8; 4] = [0xbc, 0xa8, 0x7f, 0x59]; // unlockingChunks(address)
    pub const PAYEE: [u8; 4] = [0xe8, 0x05, 0x40, 0xae]; // payee(address)
    pub const VALIDATORS: [u8; 4] = [0xfa, 0x52, 0xc7, 0xd8]; // validators(address)
    pub const NOMINATORS: [u8; 4] = [0x09, 0x41, 0x85, 0xed]; // nominators(address)
    pub const ACTIVE_VALIDATORS: [u8; 4] = [0xd2, 0xd4, 0x9c, 0x4b]; // activeValidators()
}

pub struct StakingPrecompile<R>(PhantomData<R>);

impl<R> Precompile for StakingPrecompile<R>
where
    R: pallet_evm::Config<AccountProvider = pallet_evm::FrameSystemAccountProvider<R>>
        + pallet_staking::Config<CurrencyBalance = u128>
        + pallet_session::Config
        + pallet_balances::Config<Balance = u128>,
    R::RuntimeCall: Dispatchable<PostInfo = PostDispatchInfo>
        + GetDispatchInfo
        + From<pallet_staking::Call<R>>,
    <R::RuntimeCall as Dispatchable>::RuntimeOrigin: From<Option<pallet_evm::AccountIdOf<R>>>,
    <R as frame_system::Config>::AccountId: Into<H160> + Clone,
    <R as pallet_session::Config>::ValidatorId: Into<H160> + Clone,
{
    fn execute(handle: &mut impl PrecompileHandle) -> PrecompileResult {
        ensure_zero_value(handle)?;
        handle.record_cost(ENTRY_BASE_GAS)?;
        let input = handle.input();
        let selector = read_selector(input)?;
        let args = &input[4..];

        match selector {
            // ── State-changing ─────────────────────────────────────────
            selectors::BOND => {
                ensure_mutable_call(handle)?;
                ensure_min_args(args, 96)?;
                let value = read_u128(args, 0)?;
                let payee = decode_payee::<R>(read_u8(args, 32)?, read_h160(args, 64)?)?;
                let call = pallet_staking::Call::<R>::bond { value, payee };
                dispatch_call::<R>(handle, call.into(), "staking.bond failed")
            }
            selectors::BOND_EXTRA => {
                ensure_mutable_call(handle)?;
                ensure_min_args(args, 32)?;
                let max_additional = read_u128(args, 0)?;
                let call = pallet_staking::Call::<R>::bond_extra { max_additional };
                dispatch_call::<R>(handle, call.into(), "staking.bondExtra failed")
            }
            selectors::UNBOND => {
                ensure_mutable_call(handle)?;
                ensure_min_args(args, 32)?;
                let value = read_u128(args, 0)?;
                let call = pallet_staking::Call::<R>::unbond { value };
                dispatch_call::<R>(handle, call.into(), "staking.unbond failed")
            }
            selectors::REBOND => {
                ensure_mutable_call(handle)?;
                ensure_min_args(args, 32)?;
                let value = read_u128(args, 0)?;
                let call = pallet_staking::Call::<R>::rebond { value };
                dispatch_call::<R>(handle, call.into(), "staking.rebond failed")
            }
            selectors::WITHDRAW_UNBONDED => {
                ensure_mutable_call(handle)?;
                let caller = <R as pallet_evm::Config>::AddressMapping::into_account_id(
                    handle.context().caller,
                );
                // Resolve stash from ledger first so legacy controller != stash accounts are handled too.
                let stash = pallet_staking::Ledger::<R>::get(&caller)
                    .map(|l| l.stash)
                    .unwrap_or(caller);
                // Auto-read exact slashing spans count on-chain (matches SlashingSpans::iter().count()).
                let num_slashing_spans = match pallet_staking::SlashingSpans::<R>::get(&stash) {
                    None => 0u32,
                    Some(spans) => (spans.prior.len() as u32).saturating_add(1),
                };
                let call = pallet_staking::Call::<R>::withdraw_unbonded { num_slashing_spans };
                dispatch_call::<R>(handle, call.into(), "staking.withdrawUnbonded failed")
            }
            selectors::VALIDATE => {
                ensure_mutable_call(handle)?;
                ensure_min_args(args, 64)?;
                let commission_parts = read_u32(args, 0)?;
                if commission_parts > 1_000_000_000 {
                    return Err(revert("commission exceeds 100%"));
                }
                let blocked = read_bool(args, 32)?;
                let prefs = ValidatorPrefs {
                    commission: Perbill::from_parts(commission_parts),
                    blocked,
                };
                let call = pallet_staking::Call::<R>::validate { prefs };
                dispatch_call::<R>(handle, call.into(), "staking.validate failed")
            }
            selectors::NOMINATE => {
                ensure_mutable_call(handle)?;
                let max_noms = crate::MaxNominations::get() as usize;
                let addrs = read_address_array(args, 0, max_noms)?;
                if addrs.is_empty() {
                    return Err(revert("targets cannot be empty"));
                }
                let targets = addrs
                    .into_iter()
                    .map(|addr| {
                        let acct = <R as pallet_evm::Config>::AddressMapping::into_account_id(addr);
                        <R as frame_system::Config>::Lookup::unlookup(acct)
                    })
                    .collect();
                let call = pallet_staking::Call::<R>::nominate { targets };
                dispatch_call::<R>(handle, call.into(), "staking.nominate failed")
            }
            selectors::CHILL => {
                ensure_mutable_call(handle)?;
                let call = pallet_staking::Call::<R>::chill {};
                dispatch_call::<R>(handle, call.into(), "staking.chill failed")
            }
            selectors::SET_PAYEE => {
                ensure_mutable_call(handle)?;
                ensure_min_args(args, 64)?;
                let payee = decode_payee::<R>(read_u8(args, 0)?, read_h160(args, 32)?)?;
                let call = pallet_staking::Call::<R>::set_payee { payee };
                dispatch_call::<R>(handle, call.into(), "staking.setPayee failed")
            }
            selectors::PAYOUT_STAKERS => {
                ensure_mutable_call(handle)?;
                ensure_min_args(args, 64)?;
                let validator_addr = read_h160(args, 0)?;
                let era = read_u32(args, 32)?;
                let validator_stash =
                    <R as pallet_evm::Config>::AddressMapping::into_account_id(validator_addr);
                let call = pallet_staking::Call::<R>::payout_stakers {
                    validator_stash,
                    era,
                };
                dispatch_call::<R>(handle, call.into(), "staking.payoutStakers failed")
            }

            // ── Read-only views ────────────────────────────────────────
            selectors::MIN_VALIDATOR_BOND => {
                handle.record_cost(VIEW_BASE_GAS)?;
                let mut out = Vec::with_capacity(32);
                push_u128(&mut out, pallet_staking::MinValidatorBond::<R>::get());
                Ok(succeed(out))
            }
            selectors::MIN_NOMINATOR_BOND => {
                handle.record_cost(VIEW_BASE_GAS)?;
                let mut out = Vec::with_capacity(32);
                push_u128(&mut out, pallet_staking::MinNominatorBond::<R>::get());
                Ok(succeed(out))
            }
            selectors::BONDING_DURATION => {
                handle.record_cost(VIEW_BASE_GAS)?;
                let mut out = Vec::with_capacity(32);
                push_u32(
                    &mut out,
                    <R as pallet_staking::Config>::BondingDuration::get(),
                );
                Ok(succeed(out))
            }
            selectors::HISTORY_DEPTH => {
                handle.record_cost(VIEW_BASE_GAS)?;
                let mut out = Vec::with_capacity(32);
                push_u32(&mut out, <R as pallet_staking::Config>::HistoryDepth::get());
                Ok(succeed(out))
            }
            selectors::VALIDATOR_COUNT => {
                handle.record_cost(VIEW_BASE_GAS)?;
                let mut out = Vec::with_capacity(32);
                push_u32(&mut out, pallet_staking::ValidatorCount::<R>::get());
                Ok(succeed(out))
            }
            selectors::CURRENT_ERA => {
                handle.record_cost(VIEW_BASE_GAS)?;
                let mut out = Vec::with_capacity(32);
                push_u32(&mut out, pallet_staking::CurrentEra::<R>::get().unwrap_or(0));
                Ok(succeed(out))
            }
            selectors::ACTIVE_ERA => {
                handle.record_cost(VIEW_BASE_GAS)?;
                let (index, start) = match pallet_staking::ActiveEra::<R>::get() {
                    Some(info) => (info.index, info.start.unwrap_or(0)),
                    None => (0, 0),
                };
                let mut out = Vec::with_capacity(64);
                push_u32(&mut out, index);
                push_u64(&mut out, start);
                Ok(succeed(out))
            }
            selectors::ERA_TOTAL_STAKE => {
                ensure_min_args(args, 32)?;
                let era = read_u32(args, 0)?;
                handle.record_cost(VIEW_BASE_GAS)?;
                let mut out = Vec::with_capacity(32);
                push_u128(&mut out, pallet_staking::ErasTotalStake::<R>::get(era));
                Ok(succeed(out))
            }
            selectors::ESTIMATED_BLOCK_REWARD => {
                handle.record_cost(VIEW_BASE_GAS)?;
                let era = pallet_staking::ActiveEra::<R>::get()
                    .map(|e| e.index)
                    .or_else(pallet_staking::CurrentEra::<R>::get)
                    .unwrap_or(0);
                let total_staked = pallet_staking::ErasTotalStake::<R>::get(era);
                let total_issuance = pallet_balances::Pallet::<R>::total_issuance();
                let reward = crate::adaptive_block_reward(total_staked, total_issuance);
                let mut out = Vec::with_capacity(32);
                push_u128(&mut out, reward);
                Ok(succeed(out))
            }
            selectors::LEDGER => {
                ensure_min_args(args, 32)?;
                let addr = read_h160(args, 0)?;
                handle.record_cost(VIEW_BASE_GAS)?;
                let acct = <R as pallet_evm::Config>::AddressMapping::into_account_id(addr);
                let mut out = Vec::with_capacity(96);
                match pallet_staking::Ledger::<R>::get(&acct) {
                    Some(ledger) => {
                        push_bool(&mut out, true);
                        push_u128(&mut out, ledger.total);
                        push_u128(&mut out, ledger.active);
                    }
                    None => {
                        push_bool(&mut out, false);
                        push_u128(&mut out, 0);
                        push_u128(&mut out, 0);
                    }
                }
                Ok(succeed(out))
            }
            selectors::UNLOCKING_CHUNKS => {
                ensure_min_args(args, 32)?;
                let addr = read_h160(args, 0)?;
                handle.record_cost(VIEW_BASE_GAS)?;
                let acct = <R as pallet_evm::Config>::AddressMapping::into_account_id(addr);
                let chunks = pallet_staking::Ledger::<R>::get(&acct)
                    .map(|l| l.unlocking.into_inner())
                    .unwrap_or_default();
                let count = chunks.len();
                handle.record_cost(VIEW_PER_ITEM_GAS.saturating_mul(count as u64))?;
                // Return (uint256[] values, uint32[] eras)
                let values_offset = 64u64;
                let eras_offset = values_offset + 32 + (count as u64) * 32;
                let mut out = Vec::with_capacity(128 + count * 64);
                push_u64(&mut out, values_offset);
                push_u64(&mut out, eras_offset);
                push_u64(&mut out, count as u64);
                for c in &chunks {
                    push_u128(&mut out, c.value);
                }
                push_u64(&mut out, count as u64);
                for c in &chunks {
                    push_u32(&mut out, c.era);
                }
                Ok(succeed(out))
            }
            selectors::PAYEE => {
                ensure_min_args(args, 32)?;
                let addr = read_h160(args, 0)?;
                handle.record_cost(VIEW_BASE_GAS)?;
                let acct = <R as pallet_evm::Config>::AddressMapping::into_account_id(addr);
                let mut out = Vec::with_capacity(96);
                match pallet_staking::Payee::<R>::get(&acct) {
                    Some(dest) => {
                        push_bool(&mut out, true);
                        match dest {
                            RewardDestination::Staked => {
                                push_u8(&mut out, 0);
                                push_h160(&mut out, H160::zero());
                            }
                            RewardDestination::Stash => {
                                push_u8(&mut out, 1);
                                push_h160(&mut out, H160::zero());
                            }
                            RewardDestination::Account(a) => {
                                push_u8(&mut out, 2);
                                push_h160(&mut out, a.into());
                            }
                            RewardDestination::None => {
                                push_u8(&mut out, 3);
                                push_h160(&mut out, H160::zero());
                            }
                            #[allow(deprecated)]
                            RewardDestination::Controller => {
                                push_u8(&mut out, 1);
                                push_h160(&mut out, H160::zero());
                            }
                        }
                    }
                    None => {
                        push_bool(&mut out, false);
                        push_u8(&mut out, 0);
                        push_h160(&mut out, H160::zero());
                    }
                }
                Ok(succeed(out))
            }
            selectors::VALIDATORS => {
                ensure_min_args(args, 32)?;
                let addr = read_h160(args, 0)?;
                handle.record_cost(VIEW_BASE_GAS)?;
                let acct = <R as pallet_evm::Config>::AddressMapping::into_account_id(addr);
                let mut out = Vec::with_capacity(96);
                if pallet_staking::Validators::<R>::contains_key(&acct) {
                    let prefs = pallet_staking::Validators::<R>::get(&acct);
                    push_bool(&mut out, true);
                    push_u32(&mut out, prefs.commission.deconstruct());
                    push_bool(&mut out, prefs.blocked);
                } else {
                    push_bool(&mut out, false);
                    push_u32(&mut out, 0);
                    push_bool(&mut out, false);
                }
                Ok(succeed(out))
            }
            selectors::NOMINATORS => {
                ensure_min_args(args, 32)?;
                let addr = read_h160(args, 0)?;
                handle.record_cost(VIEW_BASE_GAS)?;
                let acct = <R as pallet_evm::Config>::AddressMapping::into_account_id(addr);
                let (is_nom, targets, submitted_in) = match pallet_staking::Nominators::<R>::get(&acct)
                {
                    Some(nom) => (
                        true,
                        nom.targets.into_inner(),
                        nom.submitted_in,
                    ),
                    None => (false, Vec::new(), 0),
                };
                handle.record_cost(VIEW_PER_ITEM_GAS.saturating_mul(targets.len() as u64))?;
                // Return (bool isNominator, address[] targets, uint32 submittedIn)
                let mut out = Vec::with_capacity(128 + targets.len() * 32);
                push_bool(&mut out, is_nom);
                push_u64(&mut out, 96); // dynamic targets offset
                push_u32(&mut out, submitted_in);
                push_u64(&mut out, targets.len() as u64);
                for t in targets {
                    push_h160(&mut out, t.into());
                }
                Ok(succeed(out))
            }
            selectors::ACTIVE_VALIDATORS => {
                handle.record_cost(VIEW_BASE_GAS)?;
                let validators = pallet_session::Validators::<R>::get();
                handle.record_cost(VIEW_PER_ITEM_GAS.saturating_mul(validators.len() as u64))?;
                let addrs: Vec<H160> = validators.into_iter().map(Into::into).collect();
                Ok(succeed(encode_address_array(&addrs)))
            }
            _ => Err(revert("unknown staking selector")),
        }
    }
}

fn decode_payee<R: pallet_evm::Config<AccountProvider = pallet_evm::FrameSystemAccountProvider<R>>>(
    kind: u8,
    account: H160,
) -> Result<RewardDestination<<R as frame_system::Config>::AccountId>, PrecompileFailure> {
    match kind {
        0 => Ok(RewardDestination::Staked),
        1 => Ok(RewardDestination::Stash),
        2 => {
            if account.is_zero() {
                return Err(revert("payee account cannot be zero"));
            }
            Ok(RewardDestination::Account(
                <R as pallet_evm::Config>::AddressMapping::into_account_id(account),
            ))
        }
        3 => Ok(RewardDestination::None),
        _ => Err(revert("invalid payee kind")),
    }
}
