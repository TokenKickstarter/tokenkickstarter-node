// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

/// @title TKS L1 Native Staking Precompile (0x0000000000000000000000000000000000000800)
/// @notice Exposes pallet-staking NPoS operations to MetaMask/EVM accounts (AccountId20).
/// @dev ALL calls MUST send msg.value == 0. Mutating calls revert under STATICCALL/DELEGATECALL.
///      payeeKind: 0 = Staked (compound), 1 = Stash, 2 = Account(payeeAccount), 3 = None.
interface IStakingPrecompile {
    // ── State-changing ─────────────────────────────────────────
    function bond(uint256 value, uint8 payeeKind, address payeeAccount) external;
    function bondExtra(uint256 maxAdditional) external;
    function unbond(uint256 value) external;
    function rebond(uint256 value) external;
    /// @notice Auto-reads num_slashing_spans from on-chain SlashingSpans storage.
    function withdrawUnbonded() external;
    /// @param commissionPerbill Perbill units (0..1_000_000_000; 10_000_000 = 1%).
    function validate(uint32 commissionPerbill, bool blocked) external;
    function nominate(address[] calldata targets) external;
    function chill() external;
    function setPayee(uint8 payeeKind, address payeeAccount) external;
    function payoutStakers(address validator, uint32 era) external;

    // ── Read-only views ────────────────────────────────────────
    function minValidatorBond() external view returns (uint256);
    function minNominatorBond() external view returns (uint256);
    /// @return Eras required to unbond (56 = 14 days at 6h eras).
    function bondingDuration() external view returns (uint32);
    /// @return Eras of claimable reward history (112 = 28 days at 6h eras).
    function historyDepth() external view returns (uint32);
    function validatorCount() external view returns (uint32);
    function currentEra() external view returns (uint32);
    function activeEra() external view returns (uint32 index, uint64 startMs);
    function eraTotalStake(uint32 era) external view returns (uint256);
    /// @return Current adaptive block reward in wei (0.0001 -> 2.0 TKS/block, 50% target).
    function estimatedBlockReward() external view returns (uint256);
    function ledger(address account) external view returns (bool exists, uint256 total, uint256 active);
    function unlockingChunks(address account) external view returns (uint256[] memory values, uint32[] memory eras);
    function payee(address account) external view returns (bool exists, uint8 kind, address payeeAccount);
    function validators(address account) external view returns (bool isValidator, uint32 commissionPerbill, bool blocked);
    function nominators(address account) external view returns (bool isNominator, address[] memory targets, uint32 submittedIn);
    function activeValidators() external view returns (address[] memory);
}

/// @title TKS L1 Session Precompile (0x0000000000000000000000000000000000000801)
/// @notice Exposes pallet-session key registration to MetaMask/EVM accounts.
/// @dev ALL calls MUST send msg.value == 0. `keys` must be exactly 64 bytes (Aura 32B + GRANDPA 32B)
///      and neither 32-byte half may be all zeros.
interface ISessionPrecompile {
    function setKeys(bytes calldata keys, bytes calldata proof) external;
    function purgeKeys() external;
    function nextKeys(address account) external view returns (bytes memory);
}
