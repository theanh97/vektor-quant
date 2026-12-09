// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @title EIP-1153 Transient Storage Callback Guard
/// @notice Authorizes the single active flash-swap pool expected to call back into VektorExecutor.
library TransientLock {
    /// @dev keccak256("vektor.executor.expectedCallbackPool") - 1
    bytes32 private constant CALLBACK_POOL_SLOT =
        0x4b7433754292135a40328e0b2e13c0e36cf9114021365445f64e6f14a23a5e01;

    function setExpectedPool(address pool) internal {
        assembly ("memory-safe") {
            tstore(CALLBACK_POOL_SLOT, pool)
        }
    }

    function getExpectedPool() internal view returns (address pool) {
        assembly ("memory-safe") {
            pool := tload(CALLBACK_POOL_SLOT)
        }
    }

    function clearExpectedPool() internal {
        assembly ("memory-safe") {
            tstore(CALLBACK_POOL_SLOT, 0)
        }
    }
}
