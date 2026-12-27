//! Submit `sudo.sudo(staking.set_validator_count(new_count))` via 2-of-N multisig.

use codec::Encode;
use fp_account::AccountId20;
use frame_support::dispatch::GetDispatchInfo;
use pallet_multisig::Call as MultisigCall;
use pallet_staking::Call as StakingCall;
use pallet_sudo::Call as SudoCall;
use sp_core::{ecdsa, hashing::blake2_256};
use tks_runtime::{Hash, RuntimeCall};

use crate::extrinsic_sign::encode_signed_extrinsic;
use crate::genesis_util::multisig_account_id;
use crate::multisig_storage::wait_for_multisig_timepoint;
use crate::shard_setup_cmd::{
    fetch_account_nonce, fetch_genesis_hash, fetch_runtime_version, rpc_call,
};

#[derive(Debug, clap::Parser)]
pub struct MultisigSudoSetValidatorCountCmd {
    #[arg(long, default_value = "http://127.0.0.1:9944")]
    pub rpc_url: String,

    /// Target active validator count (current ElectionProvider MultiPhase MaxWinners is 50).
    #[arg(long)]
    pub count: u32,

    #[arg(long)]
    pub member1_seed_file: std::path::PathBuf,

    #[arg(long)]
    pub member2_seed_file: std::path::PathBuf,

    #[arg(long)]
    pub member3_seed_file: Option<std::path::PathBuf>,

    #[arg(long, default_value_t = 2)]
    pub threshold: u16,
}

impl MultisigSudoSetValidatorCountCmd {
    pub fn run(&self) -> sc_cli::Result<()> {
        if self.count == 0 || self.count > 5000 {
            return Err(sc_cli::Error::Input("count must be in 1..=5000".into()));
        }

        let (pair1, acc1) = crate::ecdsa_seed::load_ecdsa_from_seed_file(&self.member1_seed_file)?;
        let (pair2, acc2) = crate::ecdsa_seed::load_ecdsa_from_seed_file(&self.member2_seed_file)?;
        let acc3 = match &self.member3_seed_file {
            Some(path) => Some(crate::ecdsa_seed::load_ecdsa_from_seed_file(path)?.1),
            None => None,
        };

        let mut signers = vec![acc1, acc2];
        if let Some(a) = acc3 {
            signers.push(a);
        }
        signers.sort_by(|a, b| a.0.cmp(&b.0));

        let multisig_addr = multisig_account_id(&signers, self.threshold);
        println!("Multisig account: {multisig_addr:?}");

        let genesis_hash = fetch_genesis_hash(&self.rpc_url)?;
        let (spec_version, transaction_version) = fetch_runtime_version(&self.rpc_url)?;
        let inner = RuntimeCall::Sudo(SudoCall::sudo {
            call: Box::new(RuntimeCall::Staking(StakingCall::set_validator_count {
                new: self.count,
            })),
        });
        let call_hash: [u8; 32] = blake2_256(&inner.encode());
        let max_weight = inner.get_dispatch_info().call_weight.saturating_add(
            frame_support::weights::Weight::from_parts(500_000_000, 100_000),
        );

        let other_for = |who: AccountId20| -> Vec<AccountId20> {
            signers.iter().copied().filter(|a| *a != who).collect()
        };

        // Member 1: approve_as_multi (hash-only).
        let nonce1 = fetch_account_nonce(&self.rpc_url, acc1)?;
        let call1 = RuntimeCall::Multisig(MultisigCall::approve_as_multi {
            threshold: self.threshold,
            other_signatories: other_for(acc1),
            maybe_timepoint: None,
            call_hash,
            max_weight,
        });
        submit(
            &self.rpc_url,
            &pair1,
            acc1,
            call1,
            nonce1,
            genesis_hash,
            spec_version,
            transaction_version,
            "member1 approve_as_multi set_validator_count",
        )?;

        // Member 2: as_multi with full call bytes (reaches threshold & executes).
        let timepoint = wait_for_multisig_timepoint(&self.rpc_url, multisig_addr, &call_hash, 90)?;
        let nonce2 = fetch_account_nonce(&self.rpc_url, acc2)?;
        let call2 = RuntimeCall::Multisig(MultisigCall::as_multi {
            threshold: self.threshold,
            other_signatories: other_for(acc2),
            maybe_timepoint: Some(timepoint),
            call: Box::new(inner),
            max_weight,
        });
        submit(
            &self.rpc_url,
            &pair2,
            acc2,
            call2,
            nonce2,
            genesis_hash,
            spec_version,
            transaction_version,
            "member2 as_multi set_validator_count",
        )?;

        println!(
            "Multisig sudo set_validator_count({}) submitted.",
            self.count
        );
        Ok(())
    }
}

fn submit(
    url: &str,
    pair: &ecdsa::Pair,
    account: AccountId20,
    call: RuntimeCall,
    nonce: u32,
    genesis_hash: Hash,
    spec_version: u32,
    transaction_version: u32,
    label: &str,
) -> sc_cli::Result<()> {
    let ext = encode_signed_extrinsic(
        call,
        pair,
        account,
        nonce,
        genesis_hash,
        spec_version,
        transaction_version,
    )
    .map_err(|e| sc_cli::Error::Application(e.into()))?;
    let hex_ext = format!("0x{}", hex::encode(ext));
    let hash = rpc_call(url, "author_submitExtrinsic", serde_json::json!([hex_ext]))?;
    println!("{label}: {hash}");
    Ok(())
}
