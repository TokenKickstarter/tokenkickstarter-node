//! Frontier EVM precompile exposing `pallet-session` at `0x...0801`.
//!
//! Safety guarantees:
//! - Rejects `msg.value > 0` on EVERY call.
//! - Rejects `STATICCALL` and `DELEGATECALL`/`CALLCODE` on mutating calls.
//! - `setKeys` enforces exact 64-byte Aura (32B) + GRANDPA (32B) key length and
//!   rejects all-zero keys (full key or either 32-byte half).
//! - Caps ownership proof size to 256 bytes to bound calldata decoding.

use alloc::vec::Vec;
use codec::{Decode, Encode};
use core::marker::PhantomData;
use fp_evm::{Precompile, PrecompileHandle, PrecompileResult};
use frame_support::dispatch::{GetDispatchInfo, PostDispatchInfo};
use pallet_evm::AddressMapping;
use sp_runtime::traits::Dispatchable;

use crate::precompile_abi::{
    dispatch_call, encode_bytes, ensure_min_args, ensure_mutable_call, ensure_zero_value,
    read_bytes, read_h160, read_selector, revert, succeed, ENTRY_BASE_GAS, VIEW_BASE_GAS,
};

/// Precompile address: `0x0000000000000000000000000000000000000801`.
pub const SESSION_PRECOMPILE_ADDRESS: u64 = 0x0801;

/// Exact byte length of TKS `SessionKeys` (Aura 32B + GRANDPA 32B).
pub const SESSION_KEYS_LEN: usize = 64;
/// Defensive maximum size for ownership proof bytes passed to `setKeys`.
pub const MAX_PROOF_LEN: usize = 256;

/// Verified Solidity selectors (`keccak256(sig)[0..4]`).
pub mod selectors {
    pub const SET_KEYS: [u8; 4] = [0x25, 0x0e, 0x0e, 0x9f]; // setKeys(bytes,bytes)
    pub const PURGE_KEYS: [u8; 4] = [0xc8, 0x58, 0x72, 0x97]; // purgeKeys()
    pub const NEXT_KEYS: [u8; 4] = [0xc2, 0x04, 0x54, 0xfc]; // nextKeys(address)
}

pub struct SessionPrecompile<R>(PhantomData<R>);

impl<R> Precompile for SessionPrecompile<R>
where
    R: pallet_evm::Config<AccountProvider = pallet_evm::FrameSystemAccountProvider<R>>
        + pallet_session::Config<ValidatorId = <R as frame_system::Config>::AccountId>,
    R::RuntimeCall: Dispatchable<PostInfo = PostDispatchInfo>
        + GetDispatchInfo
        + From<pallet_session::Call<R>>,
    <R::RuntimeCall as Dispatchable>::RuntimeOrigin: From<Option<pallet_evm::AccountIdOf<R>>>,
{
    fn execute(handle: &mut impl PrecompileHandle) -> PrecompileResult {
        ensure_zero_value(handle)?;
        handle.record_cost(ENTRY_BASE_GAS)?;
        let input = handle.input();
        let selector = read_selector(input)?;
        let args = &input[4..];

        match selector {
            selectors::SET_KEYS => {
                ensure_mutable_call(handle)?;
                ensure_min_args(args, 64)?;
                let keys_bytes = read_bytes(args, 0, SESSION_KEYS_LEN)?;
                let proof = read_bytes(args, 32, MAX_PROOF_LEN)?;

                if keys_bytes.len() != SESSION_KEYS_LEN {
                    return Err(revert("session keys must be 64 bytes"));
                }
                if keys_bytes[..32].iter().all(|&b| b == 0)
                    || keys_bytes[32..64].iter().all(|&b| b == 0)
                {
                    return Err(revert("session keys cannot be all zero"));
                }

                let keys = <R as pallet_session::Config>::Keys::decode(&mut &keys_bytes[..])
                    .map_err(|_| revert("invalid session keys encoding"))?;

                let call = pallet_session::Call::<R>::set_keys { keys, proof };
                dispatch_call::<R>(handle, call.into(), "session.setKeys failed")
            }
            selectors::PURGE_KEYS => {
                ensure_mutable_call(handle)?;
                let call = pallet_session::Call::<R>::purge_keys {};
                dispatch_call::<R>(handle, call.into(), "session.purgeKeys failed")
            }
            selectors::NEXT_KEYS => {
                ensure_min_args(args, 32)?;
                let addr = read_h160(args, 0)?;
                handle.record_cost(VIEW_BASE_GAS)?;
                let acct = <R as pallet_evm::Config>::AddressMapping::into_account_id(addr);
                let raw: Vec<u8> = pallet_session::NextKeys::<R>::get(&acct)
                    .map(|k| k.encode())
                    .unwrap_or_default();
                Ok(succeed(encode_bytes(&raw)))
            }
            _ => Err(revert("unknown session selector")),
        }
    }
}
