//! Minimal `no_std` Ethereum ABI encoding, decoding, safety guards, and FRAME
//! dispatch helpers shared by TKS runtime precompiles.

use alloc::string::String;
use alloc::vec::Vec;
use fp_evm::{
    ExitError, ExitRevert, ExitSucceed, PrecompileFailure, PrecompileHandle, PrecompileOutput,
    PrecompileResult,
};
use frame_support::dispatch::{GetDispatchInfo, Pays, PostDispatchInfo};
use pallet_evm::{AddressMapping, GasWeightMapping};
use sp_core::H160;
use sp_runtime::traits::Dispatchable;

/// Solidity `Error(string)` selector: `keccak256("Error(string)")[0..4]`.
pub const ERROR_STRING_SELECTOR: [u8; 4] = [0x08, 0xc3, 0x79, 0xa0];

/// Base gas cost charged on every precompile entry (prevents free invalid-selector probing).
pub const ENTRY_BASE_GAS: u64 = 500;
/// Additional gas cost charged on read-only precompile view calls (total = 2,000 gas).
pub const VIEW_BASE_GAS: u64 = 1_500;
/// Gas cost charged per dynamic output element on view calls.
pub const VIEW_PER_ITEM_GAS: u64 = 500;

/// Build a standard Solidity `Error(string)` revert.
pub fn revert(msg: &str) -> PrecompileFailure {
    let bytes = msg.as_bytes();
    let padded_len = (bytes.len() + 31) & !31;
    let mut output = Vec::with_capacity(4 + 32 + 32 + padded_len);
    output.extend_from_slice(&ERROR_STRING_SELECTOR);
    push_u64(&mut output, 32);
    push_u64(&mut output, bytes.len() as u64);
    output.extend_from_slice(bytes);
    output.resize(4 + 32 + 32 + padded_len, 0);
    PrecompileFailure::Revert {
        exit_status: ExitRevert::Reverted,
        output,
    }
}

/// Build a successful precompile return value.
pub fn succeed(output: Vec<u8>) -> PrecompileOutput {
    PrecompileOutput {
        exit_status: ExitSucceed::Returned,
        output,
    }
}

/// Reject any call carrying native TKS `msg.value > 0`.
/// Prevents permanent fund loss at precompile addresses.
pub fn ensure_zero_value(handle: &impl PrecompileHandle) -> Result<(), PrecompileFailure> {
    if !handle.context().apparent_value.is_zero() {
        return Err(revert("msg.value must be zero"));
    }
    Ok(())
}

/// Enforce all safety guards for state-changing precompile calls:
/// - `msg.value == 0`
/// - not inside `STATICCALL`
/// - not inside `DELEGATECALL` / `CALLCODE` (context address must equal precompile address)
pub fn ensure_mutable_call(handle: &impl PrecompileHandle) -> Result<(), PrecompileFailure> {
    ensure_zero_value(handle)?;
    if handle.is_static() {
        return Err(revert("staticcall not allowed"));
    }
    if handle.context().address != handle.code_address() {
        return Err(revert("delegatecall not allowed"));
    }
    Ok(())
}

/// Read the 4-byte Solidity function selector.
pub fn read_selector(input: &[u8]) -> Result<[u8; 4], PrecompileFailure> {
    if input.len() < 4 {
        return Err(revert("input too short"));
    }
    let mut sel = [0u8; 4];
    sel.copy_from_slice(&input[..4]);
    Ok(sel)
}

/// Read a single 32-byte ABI word at byte `offset` within `args` (post-selector slice).
pub fn read_word<'a>(args: &'a [u8], offset: usize) -> Result<&'a [u8], PrecompileFailure> {
    let end = offset
        .checked_add(32)
        .ok_or_else(|| revert("abi offset overflow"))?;
    if end > args.len() {
        return Err(revert("abi input truncated"));
    }
    Ok(&args[offset..end])
}

/// Ensure the argument slice is at least `min_len` bytes long.
pub fn ensure_min_args(args: &[u8], min_len: usize) -> Result<(), PrecompileFailure> {
    if args.len() < min_len {
        return Err(revert("abi input truncated"));
    }
    Ok(())
}

/// Read a `uint256` word strictly bounded to `u128`.
pub fn read_u128(args: &[u8], offset: usize) -> Result<u128, PrecompileFailure> {
    let word = read_word(args, offset)?;
    if word[..16].iter().any(|&b| b != 0) {
        return Err(revert("uint256 exceeds u128"));
    }
    let mut buf = [0u8; 16];
    buf.copy_from_slice(&word[16..]);
    Ok(u128::from_be_bytes(buf))
}

/// Read a `uint32` word (upper 28 bytes must be zero).
pub fn read_u32(args: &[u8], offset: usize) -> Result<u32, PrecompileFailure> {
    let word = read_word(args, offset)?;
    if word[..28].iter().any(|&b| b != 0) {
        return Err(revert("invalid uint32"));
    }
    let mut buf = [0u8; 4];
    buf.copy_from_slice(&word[28..]);
    Ok(u32::from_be_bytes(buf))
}

/// Read a `uint8` word (upper 31 bytes must be zero).
pub fn read_u8(args: &[u8], offset: usize) -> Result<u8, PrecompileFailure> {
    let word = read_word(args, offset)?;
    if word[..31].iter().any(|&b| b != 0) {
        return Err(revert("invalid uint8"));
    }
    Ok(word[31])
}

/// Read a `bool` word (strictly `0` or `1`).
pub fn read_bool(args: &[u8], offset: usize) -> Result<bool, PrecompileFailure> {
    match read_u8(args, offset)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(revert("invalid bool")),
    }
}

/// Read an `address` word (upper 12 bytes must be zero).
pub fn read_h160(args: &[u8], offset: usize) -> Result<H160, PrecompileFailure> {
    let word = read_word(args, offset)?;
    if word[..12].iter().any(|&b| b != 0) {
        return Err(revert("invalid address"));
    }
    Ok(H160::from_slice(&word[12..]))
}

/// Read a `usize` offset/length word safely.
fn read_usize(args: &[u8], offset: usize) -> Result<usize, PrecompileFailure> {
    let word = read_word(args, offset)?;
    if word[..24].iter().any(|&b| b != 0) {
        return Err(revert("abi offset/length overflow"));
    }
    let mut buf = [0u8; 8];
    buf.copy_from_slice(&word[24..]);
    let val = u64::from_be_bytes(buf);
    usize::try_from(val).map_err(|_| revert("abi offset/length overflow"))
}

/// Read a dynamic `bytes` parameter whose offset word sits at `offset_pos` inside `args`.
pub fn read_bytes(
    args: &[u8],
    offset_pos: usize,
    max_len: usize,
) -> Result<Vec<u8>, PrecompileFailure> {
    let start = read_usize(args, offset_pos)?;
    let len = read_usize(args, start)?;
    if len > max_len {
        return Err(revert("bytes too long"));
    }
    let data_start = start
        .checked_add(32)
        .ok_or_else(|| revert("abi offset overflow"))?;
    let data_end = data_start
        .checked_add(len)
        .ok_or_else(|| revert("abi offset overflow"))?;
    if data_end > args.len() {
        return Err(revert("abi bytes truncated"));
    }
    Ok(args[data_start..data_end].to_vec())
}

/// Read a dynamic `address[]` parameter whose offset word sits at `offset_pos` inside `args`.
pub fn read_address_array(
    args: &[u8],
    offset_pos: usize,
    max_len: usize,
) -> Result<Vec<H160>, PrecompileFailure> {
    let start = read_usize(args, offset_pos)?;
    let len = read_usize(args, start)?;
    if len > max_len {
        return Err(revert("address array too long"));
    }
    let mut cursor = start
        .checked_add(32)
        .ok_or_else(|| revert("abi offset overflow"))?;
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        out.push(read_h160(args, cursor)?);
        cursor = cursor
            .checked_add(32)
            .ok_or_else(|| revert("abi offset overflow"))?;
    }
    Ok(out)
}

/// Encode a `u128` as a `uint256` word.
pub fn push_u128(out: &mut Vec<u8>, value: u128) {
    out.extend_from_slice(&[0u8; 16]);
    out.extend_from_slice(&value.to_be_bytes());
}

/// Encode a `u64` as a `uint64` / `uint256` word.
pub fn push_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&[0u8; 24]);
    out.extend_from_slice(&value.to_be_bytes());
}

/// Encode a `u32` as a `uint32` / `uint256` word.
pub fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&[0u8; 28]);
    out.extend_from_slice(&value.to_be_bytes());
}

/// Encode a `u8` as a `uint8` / `uint256` word.
pub fn push_u8(out: &mut Vec<u8>, value: u8) {
    out.extend_from_slice(&[0u8; 31]);
    out.push(value);
}

/// Encode a `bool` as a 32-byte word.
pub fn push_bool(out: &mut Vec<u8>, value: bool) {
    push_u8(out, if value { 1 } else { 0 });
}

/// Encode an `H160` as a left-padded 32-byte `address` word.
pub fn push_h160(out: &mut Vec<u8>, value: H160) {
    out.extend_from_slice(&[0u8; 12]);
    out.extend_from_slice(value.as_bytes());
}

/// Encode a single dynamic `bytes` return value.
pub fn encode_bytes(data: &[u8]) -> Vec<u8> {
    let padded_len = (data.len() + 31) & !31;
    let mut out = Vec::with_capacity(64 + padded_len);
    push_u64(&mut out, 32);
    push_u64(&mut out, data.len() as u64);
    out.extend_from_slice(data);
    out.resize(64 + padded_len, 0);
    out
}

/// Encode a single dynamic `address[]` return value.
pub fn encode_address_array(addrs: &[H160]) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + addrs.len() * 32);
    push_u64(&mut out, 32);
    push_u64(&mut out, addrs.len() as u64);
    for a in addrs {
        push_h160(&mut out, *a);
    }
    out
}

/// Dispatch a FRAME `RuntimeCall` on behalf of `handle.context().caller` with
/// accurate Frontier weight/gas accounting and standard Solidity revert messages.
pub fn dispatch_call<R>(
    handle: &mut impl PrecompileHandle,
    call: R::RuntimeCall,
    prefix: &str,
) -> PrecompileResult
where
    R: pallet_evm::Config,
    R::RuntimeCall: Dispatchable<PostInfo = PostDispatchInfo> + GetDispatchInfo,
    <R::RuntimeCall as Dispatchable>::RuntimeOrigin: From<Option<pallet_evm::AccountIdOf<R>>>,
{
    let info = call.get_dispatch_info();
    if let Some(gas_limit) = handle.gas_limit() {
        let valid_weight = info.total_weight().ref_time()
            <= R::GasWeightMapping::gas_to_weight(gas_limit, false).ref_time();
        if !valid_weight {
            return Err(PrecompileFailure::Error {
                exit_status: ExitError::OutOfGas,
            });
        }
    }

    handle.record_external_cost(
        Some(info.total_weight().ref_time()),
        Some(info.total_weight().proof_size()),
        None,
    )?;

    let origin = R::AddressMapping::into_account_id(handle.context().caller);
    match call.dispatch(Some(origin).into()) {
        Ok(post_info) => {
            if post_info.pays_fee(&info) == Pays::Yes {
                let actual_weight = post_info.actual_weight.unwrap_or(info.total_weight());
                let gas_cost = R::GasWeightMapping::weight_to_gas(actual_weight);
                handle.record_cost(gas_cost)?;
                handle.refund_external_cost(
                    Some(
                        info.total_weight()
                            .ref_time()
                            .saturating_sub(actual_weight.ref_time()),
                    ),
                    Some(
                        info.total_weight()
                            .proof_size()
                            .saturating_sub(actual_weight.proof_size()),
                    ),
                );
            }
            Ok(succeed(Vec::new()))
        }
        Err(e) => {
            let mut msg = String::from(prefix);
            msg.push_str(": ");
            msg.push_str(<&'static str>::from(e));
            Err(revert(&msg))
        }
    }
}
