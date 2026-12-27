//! Comprehensive unit tests for `spec_version 414`:
//! - Verified Solidity selectors (`keccak256(sig)[0..4]`)
//! - Adaptive `0.0001 -> 2.0 TKS/block` reward curve & overflow safety
//! - `BondingDuration` / `SlashDeferDuration` / `HistoryDepth` invariants
//! - `msg.value == 0`, `staticcall`, `delegatecall`, and ABI bounds guards
//! - Full `StakingPrecompile` (`0x0800`) and `SessionPrecompile` (`0x0801`) lifecycles

use super::*;
use crate::precompile_abi::{
    push_bool, push_h160, push_u128, push_u32, push_u64, push_u8, ERROR_STRING_SELECTOR,
};
use crate::session_precompile;
use crate::staking_precompile;
use fp_evm::{
    Context, ExitError, ExitReason, ExitRevert, ExitSucceed, PrecompileFailure, PrecompileHandle,
    PrecompileSet, Transfer,
};
use pallet_staking::EraPayout;
use sp_core::{H160, H256, U256};
use sp_runtime::BuildStorage;

const STAKING_ADDR: H160 = H160([
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x08, 0x00,
]);
const SESSION_ADDR: H160 = H160([
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x08, 0x01,
]);

const ALICE: H160 = H160([0x11; 20]);
const BOB: H160 = H160([0x22; 20]);
const CHARLIE: H160 = H160([0x33; 20]);

struct TestHandle {
    code_address: H160,
    input: Vec<u8>,
    context: Context,
    is_static: bool,
    gas_limit: u64,
    gas_used: u64,
}

impl TestHandle {
    fn new(code_address: H160, caller: H160, input: Vec<u8>) -> Self {
        Self {
            code_address,
            input,
            context: Context {
                address: code_address,
                caller,
                apparent_value: U256::zero(),
            },
            is_static: false,
            gas_limit: 50_000_000,
            gas_used: 0,
        }
    }

    fn with_value(mut self, value: U256) -> Self {
        self.context.apparent_value = value;
        self
    }

    fn with_static(mut self, is_static: bool) -> Self {
        self.is_static = is_static;
        self
    }

    fn with_delegate(mut self, context_addr: H160) -> Self {
        self.context.address = context_addr;
        self
    }
}

impl PrecompileHandle for TestHandle {
    fn call(
        &mut self,
        _address: H160,
        _transfer: Option<Transfer>,
        _input: Vec<u8>,
        _target_gas: Option<u64>,
        _is_static: bool,
        _context: &Context,
    ) -> (ExitReason, Vec<u8>) {
        (
            ExitReason::Error(ExitError::Other("unexpected subcall".into())),
            vec![],
        )
    }

    fn record_cost(&mut self, cost: u64) -> Result<(), ExitError> {
        self.gas_used = self.gas_used.saturating_add(cost);
        if self.gas_used > self.gas_limit {
            Err(ExitError::OutOfGas)
        } else {
            Ok(())
        }
    }

    fn remaining_gas(&self) -> u64 {
        self.gas_limit.saturating_sub(self.gas_used)
    }

    fn log(&mut self, _address: H160, _topics: Vec<H256>, _data: Vec<u8>) -> Result<(), ExitError> {
        Ok(())
    }

    fn code_address(&self) -> H160 {
        self.code_address
    }

    fn input(&self) -> &[u8] {
        &self.input
    }

    fn context(&self) -> &Context {
        &self.context
    }

    fn is_static(&self) -> bool {
        self.is_static
    }

    fn gas_limit(&self) -> Option<u64> {
        Some(self.gas_limit)
    }

    fn record_external_cost(
        &mut self,
        _ref_time: Option<u64>,
        _proof_size: Option<u64>,
        _storage_growth: Option<u64>,
    ) -> Result<(), ExitError> {
        Ok(())
    }

    fn refund_external_cost(&mut self, _ref_time: Option<u64>, _proof_size: Option<u64>) {}

    fn origin(&self) -> H160 {
        self.context.caller
    }

    fn is_contract_being_constructed(&self, _address: H160) -> bool {
        false
    }
}

fn selector(sig: &str) -> [u8; 4] {
    let hash = sp_core::hashing::keccak_256(sig.as_bytes());
    [hash[0], hash[1], hash[2], hash[3]]
}

fn encode_call(sel: [u8; 4], args: &[u8]) -> Vec<u8> {
    let mut data = Vec::with_capacity(4 + args.len());
    data.extend_from_slice(&sel);
    data.extend_from_slice(args);
    data
}

fn encode_bytes_arg_pair(first: &[u8], second: &[u8]) -> Vec<u8> {
    let first_padded = (first.len() + 31) & !31;
    let second_padded = (second.len() + 31) & !31;
    let mut out = Vec::with_capacity(64 + 32 + first_padded + 32 + second_padded);
    push_u64(&mut out, 64);
    push_u64(&mut out, (64 + 32 + first_padded) as u64);
    push_u64(&mut out, first.len() as u64);
    out.extend_from_slice(first);
    out.resize(64 + 32 + first_padded, 0);
    push_u64(&mut out, second.len() as u64);
    out.extend_from_slice(second);
    out.resize(64 + 32 + first_padded + 32 + second_padded, 0);
    out
}

fn encode_addr_array_arg(addrs: &[H160]) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + addrs.len() * 32);
    push_u64(&mut out, 32);
    push_u64(&mut out, addrs.len() as u64);
    for a in addrs {
        push_h160(&mut out, *a);
    }
    out
}

fn decode_revert_string(err: PrecompileFailure) -> String {
    match err {
        PrecompileFailure::Revert {
            exit_status: ExitRevert::Reverted,
            output,
        } => {
            assert!(output.len() >= 68, "revert output too short");
            assert_eq!(&output[0..4], &ERROR_STRING_SELECTOR);
            let len = u64::from_be_bytes(output[60..68].try_into().unwrap()) as usize;
            String::from_utf8(output[68..68 + len].to_vec()).unwrap()
        }
        other => panic!("expected Revert, got {other:?}"),
    }
}

fn new_test_ext() -> sp_io::TestExternalities {
    let mut storage = frame_system::GenesisConfig::<Runtime>::default()
        .build_storage()
        .unwrap();

    pallet_balances::GenesisConfig::<Runtime> {
        balances: vec![
            (AccountId::from(ALICE), 500_000 * TKS),
            (AccountId::from(BOB), 500_000 * TKS),
            (AccountId::from(CHARLIE), 10_000 * TKS),
        ],
        dev_accounts: None,
    }
    .assimilate_storage(&mut storage)
    .unwrap();

    pallet_staking::GenesisConfig::<Runtime> {
        validator_count: 10,
        minimum_validator_count: 1,
        min_validator_bond: MinValidatorBond::get(),
        min_nominator_bond: MinNominatorBond::get(),
        ..Default::default()
    }
    .assimilate_storage(&mut storage)
    .unwrap();

    pallet_adaptive_gas::GenesisConfig::<Runtime>::default()
        .assimilate_storage(&mut storage)
        .unwrap();

    let mut ext = sp_io::TestExternalities::new(storage);
    ext.execute_with(|| {
        System::set_block_number(1);
        pallet_staking::ActiveEra::<Runtime>::put(pallet_staking::ActiveEraInfo {
            index: 1,
            start: Some(1_700_000_000_000),
        });
        pallet_staking::CurrentEra::<Runtime>::put(1);
    });
    ext
}

fn exec(handle: &mut TestHandle) -> fp_evm::PrecompileResult {
    FrontierPrecompiles::<Runtime>::new()
        .execute(handle)
        .expect("precompile address must match")
}

fn read_u128_word(bytes: &[u8], offset: usize) -> u128 {
    u128::from_be_bytes(bytes[offset + 16..offset + 32].try_into().unwrap())
}

fn read_u32_word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes(bytes[offset + 28..offset + 32].try_into().unwrap())
}

fn read_bool_word(bytes: &[u8], offset: usize) -> bool {
    bytes[offset + 31] == 1
}

#[test]
fn selectors_match_keccak256() {
    use staking_precompile::selectors as st;
    assert_eq!(st::BOND, selector("bond(uint256,uint8,address)"));
    assert_eq!(st::BOND_EXTRA, selector("bondExtra(uint256)"));
    assert_eq!(st::UNBOND, selector("unbond(uint256)"));
    assert_eq!(st::REBOND, selector("rebond(uint256)"));
    assert_eq!(st::WITHDRAW_UNBONDED, selector("withdrawUnbonded()"));
    assert_eq!(st::VALIDATE, selector("validate(uint32,bool)"));
    assert_eq!(st::NOMINATE, selector("nominate(address[])"));
    assert_eq!(st::CHILL, selector("chill()"));
    assert_eq!(st::SET_PAYEE, selector("setPayee(uint8,address)"));
    assert_eq!(
        st::PAYOUT_STAKERS,
        selector("payoutStakers(address,uint32)")
    );

    assert_eq!(st::MIN_VALIDATOR_BOND, selector("minValidatorBond()"));
    assert_eq!(st::MIN_NOMINATOR_BOND, selector("minNominatorBond()"));
    assert_eq!(st::BONDING_DURATION, selector("bondingDuration()"));
    assert_eq!(st::HISTORY_DEPTH, selector("historyDepth()"));
    assert_eq!(st::VALIDATOR_COUNT, selector("validatorCount()"));
    assert_eq!(st::CURRENT_ERA, selector("currentEra()"));
    assert_eq!(st::ACTIVE_ERA, selector("activeEra()"));
    assert_eq!(st::ERA_TOTAL_STAKE, selector("eraTotalStake(uint32)"));
    assert_eq!(
        st::ESTIMATED_BLOCK_REWARD,
        selector("estimatedBlockReward()")
    );
    assert_eq!(st::LEDGER, selector("ledger(address)"));
    assert_eq!(st::UNLOCKING_CHUNKS, selector("unlockingChunks(address)"));
    assert_eq!(st::PAYEE, selector("payee(address)"));
    assert_eq!(st::VALIDATORS, selector("validators(address)"));
    assert_eq!(st::NOMINATORS, selector("nominators(address)"));
    assert_eq!(st::ACTIVE_VALIDATORS, selector("activeValidators()"));

    assert_eq!(
        session_precompile::selectors::SET_KEYS,
        selector("setKeys(bytes,bytes)")
    );
    assert_eq!(
        session_precompile::selectors::PURGE_KEYS,
        selector("purgeKeys()")
    );
    assert_eq!(
        session_precompile::selectors::NEXT_KEYS,
        selector("nextKeys(address)")
    );
    assert_eq!(ERROR_STRING_SELECTOR, selector("Error(string)"));
}

#[test]
fn runtime_version_and_staking_invariants() {
    assert_eq!(VERSION.spec_version, 414);
    assert_eq!(BondingDuration::get(), 56);
    assert_eq!(SlashDeferDuration::get(), 52);
    assert!(SlashDeferDuration::get() < BondingDuration::get());
    assert_eq!(HistoryDepth::get(), 112);
    assert!(HistoryDepth::get() >= BondingDuration::get());

    let used = FrontierPrecompiles::<Runtime>::used_addresses();
    assert!(used.contains(&STAKING_ADDR));
    assert!(used.contains(&SESSION_ADDR));
}

#[test]
fn adaptive_block_reward_curve_and_safety() {
    let supply = 1_000_000_000 * TKS;
    assert_eq!(adaptive_block_reward(0, supply), MIN_BLOCK_REWARD);
    assert_eq!(adaptive_block_reward(0, 0), MIN_BLOCK_REWARD);
    assert_eq!(adaptive_block_reward(100 * TKS, 0), MIN_BLOCK_REWARD);

    // 0.02% staked (200K TKS) -> ~0.0009 TKS/block
    let r_002 = adaptive_block_reward(200_000 * TKS, supply);
    assert!(
        r_002 > MIN_BLOCK_REWARD && r_002 < TKS / 1_000,
        "r_002={r_002}"
    );

    // 25% staked (half of 50% target) -> midpoint (~1.00005 TKS/block)
    let r_25 = adaptive_block_reward(250_000_000 * TKS, supply);
    let mid = (MIN_BLOCK_REWARD + MAX_BLOCK_REWARD) / 2;
    assert!(r_25.abs_diff(mid) <= 1, "r_25={r_25} mid={mid}");

    // 50% and 75% staked -> clamped at 2.0 TKS/block
    assert_eq!(
        adaptive_block_reward(500_000_000 * TKS, supply),
        MAX_BLOCK_REWARD
    );
    assert_eq!(
        adaptive_block_reward(750_000_000 * TKS, supply),
        MAX_BLOCK_REWARD
    );

    // Extreme values must never overflow
    assert_eq!(
        adaptive_block_reward(u128::MAX, u128::MAX),
        MAX_BLOCK_REWARD
    );

    // 6-hour era = 21,600 blocks at 2.0 TKS/block -> 43,200 TKS (80/20 split)
    let (stakers, treasury) =
        TksEraPayout::era_payout(500_000_000 * TKS, supply, 6 * 60 * 60 * 1_000);
    assert_eq!(stakers + treasury, 43_200 * TKS);
    assert_eq!(stakers, 34_560 * TKS);
    assert_eq!(treasury, 8_640 * TKS);

    // Extreme era duration stays exact and never overflows or panics
    let (s, t) = TksEraPayout::era_payout(supply, supply, u64::MAX);
    let expected = ((u64::MAX / MILLISECS_PER_BLOCK) as u128) * MAX_BLOCK_REWARD;
    assert_eq!(s.saturating_add(t), expected);
}

#[test]
fn rejects_nonzero_value_staticcall_and_delegatecall() {
    new_test_ext().execute_with(|| {
        // msg.value > 0 rejected on both mutating and read-only calls on 0x0800 & 0x0801
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::MIN_VALIDATOR_BOND, &[]),
        )
        .with_value(U256::from(1));
        assert_eq!(
            decode_revert_string(exec(&mut h).unwrap_err()),
            "msg.value must be zero"
        );

        let mut h = TestHandle::new(
            SESSION_ADDR,
            ALICE,
            encode_call(session_precompile::selectors::PURGE_KEYS, &[]),
        )
        .with_value(U256::from(1));
        assert_eq!(
            decode_revert_string(exec(&mut h).unwrap_err()),
            "msg.value must be zero"
        );

        // staticcall rejected on mutating calls
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::CHILL, &[]),
        )
        .with_static(true);
        assert_eq!(
            decode_revert_string(exec(&mut h).unwrap_err()),
            "staticcall not allowed"
        );

        let mut h = TestHandle::new(
            SESSION_ADDR,
            ALICE,
            encode_call(session_precompile::selectors::PURGE_KEYS, &[]),
        )
        .with_static(true);
        assert_eq!(
            decode_revert_string(exec(&mut h).unwrap_err()),
            "staticcall not allowed"
        );

        // delegatecall rejected on mutating calls
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::CHILL, &[]),
        )
        .with_delegate(BOB);
        assert_eq!(
            decode_revert_string(exec(&mut h).unwrap_err()),
            "delegatecall not allowed"
        );

        // staticcall allowed on read-only view
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::BONDING_DURATION, &[]),
        )
        .with_static(true);
        let out = exec(&mut h).unwrap();
        assert_eq!(out.exit_status, ExitSucceed::Returned);
        assert_eq!(read_u32_word(&out.output, 0), 56);
    });
}

#[test]
fn session_precompile_validates_and_stores_keys() {
    new_test_ext().execute_with(|| {
        // Wrong length (32 bytes instead of 64)
        let args = encode_bytes_arg_pair(&[1u8; 32], &[0u8]);
        let mut h = TestHandle::new(
            SESSION_ADDR,
            ALICE,
            encode_call(session_precompile::selectors::SET_KEYS, &args),
        );
        assert_eq!(
            decode_revert_string(exec(&mut h).unwrap_err()),
            "session keys must be 64 bytes"
        );

        // All-zero keys rejected
        let args = encode_bytes_arg_pair(&[0u8; 64], &[0u8]);
        let mut h = TestHandle::new(
            SESSION_ADDR,
            ALICE,
            encode_call(session_precompile::selectors::SET_KEYS, &args),
        );
        assert_eq!(
            decode_revert_string(exec(&mut h).unwrap_err()),
            "session keys cannot be all zero"
        );

        // Half-zero GRANDPA key rejected
        let mut half_zero = [0u8; 64];
        half_zero[..32].fill(0xAA);
        let args = encode_bytes_arg_pair(&half_zero, &[0u8]);
        let mut h = TestHandle::new(
            SESSION_ADDR,
            ALICE,
            encode_call(session_precompile::selectors::SET_KEYS, &args),
        );
        assert_eq!(
            decode_revert_string(exec(&mut h).unwrap_err()),
            "session keys cannot be all zero"
        );

        // Valid 64-byte Aura + GRANDPA keys succeed and read back via nextKeys
        let mut valid_keys = [0u8; 64];
        valid_keys[..32].fill(0x12);
        valid_keys[32..].fill(0x34);
        let args = encode_bytes_arg_pair(&valid_keys, &[0u8]);
        let mut h = TestHandle::new(
            SESSION_ADDR,
            ALICE,
            encode_call(session_precompile::selectors::SET_KEYS, &args),
        );
        assert!(exec(&mut h).is_ok());

        let mut next_arg = Vec::new();
        push_h160(&mut next_arg, ALICE);
        let mut h = TestHandle::new(
            SESSION_ADDR,
            ALICE,
            encode_call(session_precompile::selectors::NEXT_KEYS, &next_arg),
        );
        let out = exec(&mut h).unwrap().output;
        assert_eq!(read_u32_word(&out, 32), 64);
        assert_eq!(&out[64..128], &valid_keys);

        // purgeKeys clears nextKeys
        let mut h = TestHandle::new(
            SESSION_ADDR,
            ALICE,
            encode_call(session_precompile::selectors::PURGE_KEYS, &[]),
        );
        assert!(exec(&mut h).is_ok());
        let mut h = TestHandle::new(
            SESSION_ADDR,
            ALICE,
            encode_call(session_precompile::selectors::NEXT_KEYS, &next_arg),
        );
        let out = exec(&mut h).unwrap().output;
        assert_eq!(read_u32_word(&out, 32), 0);
    });
}

#[test]
fn staking_precompile_full_lifecycle_and_views() {
    new_test_ext().execute_with(|| {
        // Alice bonds 150,000 TKS (Staked)
        let mut args = Vec::new();
        push_u128(&mut args, 150_000 * TKS);
        push_u8(&mut args, 0); // Staked
        push_h160(&mut args, H160::zero());
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::BOND, &args),
        );
        assert!(exec(&mut h).is_ok());

        // bondExtra +20,000 TKS -> total 170,000 TKS
        let mut args = Vec::new();
        push_u128(&mut args, 20_000 * TKS);
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::BOND_EXTRA, &args),
        );
        assert!(exec(&mut h).is_ok());

        // setPayee -> Account(BOB)
        let mut args = Vec::new();
        push_u8(&mut args, 2);
        push_h160(&mut args, BOB);
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::SET_PAYEE, &args),
        );
        assert!(exec(&mut h).is_ok());

        // Reject zero Account payee
        let mut args = Vec::new();
        push_u8(&mut args, 2);
        push_h160(&mut args, H160::zero());
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::SET_PAYEE, &args),
        );
        assert_eq!(
            decode_revert_string(exec(&mut h).unwrap_err()),
            "payee account cannot be zero"
        );

        // Read payee back
        let mut addr_arg = Vec::new();
        push_h160(&mut addr_arg, ALICE);
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::PAYEE, &addr_arg),
        );
        let out = exec(&mut h).unwrap().output;
        assert!(read_bool_word(&out, 0));
        assert_eq!(out[63], 2);
        assert_eq!(H160::from_slice(&out[76..96]), BOB);

        // Alice sets commission > 100% -> rejected
        let mut args = Vec::new();
        push_u32(&mut args, 1_000_000_001);
        push_bool(&mut args, false);
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::VALIDATE, &args),
        );
        assert_eq!(
            decode_revert_string(exec(&mut h).unwrap_err()),
            "commission exceeds 100%"
        );

        // Alice sets session keys and calls validate(5%, false)
        let mut valid_keys = [0u8; 64];
        valid_keys[..32].fill(0x55);
        valid_keys[32..].fill(0x66);
        let key_args = encode_bytes_arg_pair(&valid_keys, &[0u8]);
        let mut h = TestHandle::new(
            SESSION_ADDR,
            ALICE,
            encode_call(session_precompile::selectors::SET_KEYS, &key_args),
        );
        assert!(exec(&mut h).is_ok());

        let mut args = Vec::new();
        push_u32(&mut args, 50_000_000); // 5% in Perbill
        push_bool(&mut args, false);
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::VALIDATE, &args),
        );
        assert!(exec(&mut h).is_ok());

        // validators(ALICE) view
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::VALIDATORS, &addr_arg),
        );
        let out = exec(&mut h).unwrap().output;
        assert!(read_bool_word(&out, 0));
        assert_eq!(read_u32_word(&out, 32), 50_000_000);
        assert!(!read_bool_word(&out, 64));

        // Charlie bonds 2,000 TKS and nominates Alice
        let mut args = Vec::new();
        push_u128(&mut args, 2_000 * TKS);
        push_u8(&mut args, 0);
        push_h160(&mut args, H160::zero());
        let mut h = TestHandle::new(
            STAKING_ADDR,
            CHARLIE,
            encode_call(staking_precompile::selectors::BOND, &args),
        );
        assert!(exec(&mut h).is_ok());

        let nom_args = encode_addr_array_arg(&[ALICE]);
        let mut h = TestHandle::new(
            STAKING_ADDR,
            CHARLIE,
            encode_call(staking_precompile::selectors::NOMINATE, &nom_args),
        );
        assert!(exec(&mut h).is_ok());

        // Empty nominate rejected
        let empty_nom = encode_addr_array_arg(&[]);
        let mut h = TestHandle::new(
            STAKING_ADDR,
            CHARLIE,
            encode_call(staking_precompile::selectors::NOMINATE, &empty_nom),
        );
        assert_eq!(
            decode_revert_string(exec(&mut h).unwrap_err()),
            "targets cannot be empty"
        );

        // nominators(CHARLIE) view
        let mut charlie_arg = Vec::new();
        push_h160(&mut charlie_arg, CHARLIE);
        let mut h = TestHandle::new(
            STAKING_ADDR,
            CHARLIE,
            encode_call(staking_precompile::selectors::NOMINATORS, &charlie_arg),
        );
        let out = exec(&mut h).unwrap().output;
        assert!(read_bool_word(&out, 0));
        assert_eq!(read_u32_word(&out, 64), 1); // submitted_in = era 1
        assert_eq!(read_u32_word(&out, 96), 1); // 1 target
        assert_eq!(H160::from_slice(&out[140..160]), ALICE);

        // Charlie chills, unbonds 500 TKS, checks unlockingChunks, rebonds 200 TKS,
        // advances 56 eras (14 days), and calls withdrawUnbonded() (0 args, auto-reads SlashingSpans).
        let mut h = TestHandle::new(
            STAKING_ADDR,
            CHARLIE,
            encode_call(staking_precompile::selectors::CHILL, &[]),
        );
        assert!(exec(&mut h).is_ok());

        let mut args = Vec::new();
        push_u128(&mut args, 500 * TKS);
        let mut h = TestHandle::new(
            STAKING_ADDR,
            CHARLIE,
            encode_call(staking_precompile::selectors::UNBOND, &args),
        );
        assert!(exec(&mut h).is_ok());

        let mut h = TestHandle::new(
            STAKING_ADDR,
            CHARLIE,
            encode_call(
                staking_precompile::selectors::UNLOCKING_CHUNKS,
                &charlie_arg,
            ),
        );
        let out = exec(&mut h).unwrap().output;
        assert_eq!(read_u32_word(&out, 64), 1);
        assert_eq!(read_u128_word(&out, 96), 500 * TKS);
        assert_eq!(read_u32_word(&out, 128), 1);
        assert_eq!(read_u32_word(&out, 160), 1 + 56); // unlock era = 57

        let mut args = Vec::new();
        push_u128(&mut args, 200 * TKS);
        let mut h = TestHandle::new(
            STAKING_ADDR,
            CHARLIE,
            encode_call(staking_precompile::selectors::REBOND, &args),
        );
        assert!(exec(&mut h).is_ok());

        // Advance past era 57 and test withdrawUnbonded() auto-reading SlashingSpans
        pallet_staking::CurrentEra::<Runtime>::put(57);
        pallet_staking::SlashingSpans::<Runtime>::insert(
            AccountId::from(CHARLIE),
            pallet_staking::slashing::SlashingSpans {
                span_index: 2,
                last_start: 10,
                last_nonzero_slash: 0,
                prior: vec![5, 5], // 3 total spans -> must match (prior.len() + 1)
            },
        );
        let mut h = TestHandle::new(
            STAKING_ADDR,
            CHARLIE,
            encode_call(staking_precompile::selectors::WITHDRAW_UNBONDED, &[]),
        );
        assert!(exec(&mut h).is_ok());

        let mut h = TestHandle::new(
            STAKING_ADDR,
            CHARLIE,
            encode_call(staking_precompile::selectors::LEDGER, &charlie_arg),
        );
        let out = exec(&mut h).unwrap().output;
        assert!(read_bool_word(&out, 0));
        assert_eq!(read_u128_word(&out, 32), 1_700 * TKS);
        assert_eq!(read_u128_word(&out, 64), 1_700 * TKS);

        // Read-only chain parameter views
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::HISTORY_DEPTH, &[]),
        );
        assert_eq!(read_u32_word(&exec(&mut h).unwrap().output, 0), 112);

        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::MIN_VALIDATOR_BOND, &[]),
        );
        assert_eq!(
            read_u128_word(&exec(&mut h).unwrap().output, 0),
            100_000 * TKS
        );

        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::MIN_NOMINATOR_BOND, &[]),
        );
        assert_eq!(
            read_u128_word(&exec(&mut h).unwrap().output, 0),
            1_000 * TKS
        );

        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::ESTIMATED_BLOCK_REWARD, &[]),
        );
        assert_eq!(
            read_u128_word(&exec(&mut h).unwrap().output, 0),
            MIN_BLOCK_REWARD
        );

        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::ACTIVE_ERA, &[]),
        );
        let out = exec(&mut h).unwrap().output;
        assert_eq!(read_u32_word(&out, 0), 1);

        // activeValidators() view returns seeded session validators
        pallet_session::Validators::<Runtime>::put(vec![
            AccountId::from(ALICE),
            AccountId::from(BOB),
        ]);
        let mut h = TestHandle::new(
            STAKING_ADDR,
            ALICE,
            encode_call(staking_precompile::selectors::ACTIVE_VALIDATORS, &[]),
        );
        let out = exec(&mut h).unwrap().output;
        assert_eq!(read_u32_word(&out, 32), 2);
        assert_eq!(H160::from_slice(&out[76..96]), ALICE);
        assert_eq!(H160::from_slice(&out[108..128]), BOB);

        // payoutStakers surfaces clean revert when era has no exposure
        let mut payout_args = Vec::new();
        push_h160(&mut payout_args, ALICE);
        push_u32(&mut payout_args, 0);
        let mut h = TestHandle::new(
            STAKING_ADDR,
            CHARLIE,
            encode_call(staking_precompile::selectors::PAYOUT_STAKERS, &payout_args),
        );
        let err_msg = decode_revert_string(exec(&mut h).unwrap_err());
        assert!(
            err_msg.starts_with("staking.payoutStakers failed: "),
            "unexpected revert: {err_msg}"
        );
    });
}
