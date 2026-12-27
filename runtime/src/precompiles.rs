//! EVM Precompiled contracts for TKS chain.
//!
//! Provides standard Ethereum precompiles (ecrecover, sha256, ripemd160, identity, modexp),
//! sha3fips / ecrecover public key, plus native Staking (`0x0800`) and Session (`0x0801`).

use core::marker::PhantomData;
use frame_support::dispatch::{GetDispatchInfo, PostDispatchInfo};
use pallet_evm::{
    IsPrecompileResult, Precompile, PrecompileHandle, PrecompileResult, PrecompileSet,
};
use sp_core::H160;
use sp_runtime::traits::Dispatchable;

use pallet_evm_precompile_modexp::Modexp;
use pallet_evm_precompile_sha3fips::Sha3FIPS256;
use pallet_evm_precompile_simple::{ECRecover, ECRecoverPublicKey, Identity, Ripemd160, Sha256};

use crate::session_precompile::{SessionPrecompile, SESSION_PRECOMPILE_ADDRESS};
use crate::staking_precompile::{StakingPrecompile, STAKING_PRECOMPILE_ADDRESS};

pub struct FrontierPrecompiles<R>(PhantomData<R>);

impl<R> FrontierPrecompiles<R>
where
    R: pallet_evm::Config,
{
    pub fn new() -> Self {
        Self(Default::default())
    }
    pub fn used_addresses() -> [H160; 9] {
        [
            hash(1),                          // ECRecover
            hash(2),                          // Sha256
            hash(3),                          // Ripemd160
            hash(4),                          // Identity
            hash(5),                          // Modexp
            hash(1024),                       // Sha3FIPS256
            hash(1025),                       // ECRecoverPublicKey
            hash(STAKING_PRECOMPILE_ADDRESS), // Staking (0x0800)
            hash(SESSION_PRECOMPILE_ADDRESS), // Session (0x0801)
        ]
    }
}

impl<R> PrecompileSet for FrontierPrecompiles<R>
where
    R: pallet_evm::Config<AccountProvider = pallet_evm::FrameSystemAccountProvider<R>>
        + frame_system::Config
        + pallet_staking::Config<CurrencyBalance = u128>
        + pallet_session::Config<ValidatorId = <R as frame_system::Config>::AccountId>
        + pallet_balances::Config<Balance = u128>,
    R::RuntimeCall: Dispatchable<PostInfo = PostDispatchInfo>
        + GetDispatchInfo
        + From<pallet_staking::Call<R>>
        + From<pallet_session::Call<R>>,
    <R::RuntimeCall as Dispatchable>::RuntimeOrigin: From<Option<pallet_evm::AccountIdOf<R>>>,
    <R as frame_system::Config>::AccountId: Into<H160> + Clone,
{
    fn execute(&self, handle: &mut impl PrecompileHandle) -> Option<PrecompileResult> {
        match handle.code_address() {
            // Ethereum precompiles
            a if a == hash(1) => Some(ECRecover::execute(handle)),
            a if a == hash(2) => Some(Sha256::execute(handle)),
            a if a == hash(3) => Some(Ripemd160::execute(handle)),
            a if a == hash(4) => Some(Identity::execute(handle)),
            a if a == hash(5) => Some(Modexp::execute(handle)),
            // Non-standard
            a if a == hash(1024) => Some(Sha3FIPS256::<R, ()>::execute(handle)),
            a if a == hash(1025) => Some(ECRecoverPublicKey::execute(handle)),
            // TKS native staking & session precompiles
            a if a == hash(STAKING_PRECOMPILE_ADDRESS) => {
                Some(StakingPrecompile::<R>::execute(handle))
            }
            a if a == hash(SESSION_PRECOMPILE_ADDRESS) => {
                Some(SessionPrecompile::<R>::execute(handle))
            }
            _ => None,
        }
    }

    fn is_precompile(&self, address: H160, _gas: u64) -> IsPrecompileResult {
        IsPrecompileResult::Answer {
            is_precompile: Self::used_addresses().contains(&address),
            extra_cost: 0,
        }
    }
}

fn hash(a: u64) -> H160 {
    H160::from_low_u64_be(a)
}
