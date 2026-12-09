// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @title PackedRouteLib
/// @notice Gas-optimized Yul utilities for packed multi-hop route decoding and safe ERC20 calls.
library PackedRouteLib {
    uint8 internal constant DEX_UNISWAP_V3 = 0;
    uint8 internal constant DEX_AERODROME_CL = 1;
    uint8 internal constant DEX_AERODROME_V2 = 2;

    /// @dev Packed step layout (62 bytes per hop):
    ///      [0]      uint8   dexType
    ///      [1..21]  address pool
    ///      [21..41] address tokenIn
    ///      [41..61] address tokenOut
    ///      [61]     uint8   zeroForOne (0 = false, 1 = true)
    uint256 internal constant STEP_SIZE = 62;

    error InvalidRoute();
    error TransferFailed();

    /// @notice Decode a single 62-byte swap step directly from calldata using Yul.
    function decodeStep(bytes calldata route, uint256 stepIndex)
        internal
        pure
        returns (
            uint8 dexType,
            address pool,
            address tokenIn,
            address tokenOut,
            bool zeroForOne
        )
    {
        uint256 offset = stepIndex * STEP_SIZE;
        if (offset + STEP_SIZE > route.length) revert InvalidRoute();

        assembly ("memory-safe") {
            let ptr := add(route.offset, offset)
            dexType := byte(0, calldataload(ptr))
            pool := shr(96, calldataload(add(ptr, 1)))
            tokenIn := shr(96, calldataload(add(ptr, 21)))
            tokenOut := shr(96, calldataload(add(ptr, 41)))
            zeroForOne := iszero(iszero(byte(0, calldataload(add(ptr, 61)))))
        }
    }

    /// @notice Decode a single 62-byte swap step from memory (used inside flash callbacks).
    function decodeStepMemory(bytes memory route, uint256 stepIndex)
        internal
        pure
        returns (
            uint8 dexType,
            address pool,
            address tokenIn,
            address tokenOut,
            bool zeroForOne
        )
    {
        uint256 offset = stepIndex * STEP_SIZE;
        if (offset + STEP_SIZE > route.length) revert InvalidRoute();

        assembly ("memory-safe") {
            let ptr := add(add(route, 32), offset)
            dexType := byte(0, mload(ptr))
            pool := shr(96, mload(add(ptr, 1)))
            tokenIn := shr(96, mload(add(ptr, 21)))
            tokenOut := shr(96, mload(add(ptr, 41)))
            zeroForOne := iszero(iszero(byte(0, mload(add(ptr, 61)))))
        }
    }

    /// @notice Encode a single swap step into the 62-byte packed representation.
    function encodeStep(
        uint8 dexType,
        address pool,
        address tokenIn,
        address tokenOut,
        bool zeroForOne
    ) internal pure returns (bytes memory) {
        return abi.encodePacked(dexType, pool, tokenIn, tokenOut, zeroForOne ? uint8(1) : uint8(0));
    }

    /// @notice Gas-optimized ERC20 transfer in Yul supporting both bool-returning and void tokens.
    function safeTransfer(address token, address to, uint256 amount) internal {
        assembly ("memory-safe") {
            let freePtr := mload(0x40)
            // transfer(address,uint256) selector = 0xa9059cbb
            mstore(freePtr, 0xa9059cbb00000000000000000000000000000000000000000000000000000000)
            mstore(add(freePtr, 4), to)
            mstore(add(freePtr, 36), amount)

            let success := call(gas(), token, 0, freePtr, 68, 0x00, 32)
            let ok := and(
                success,
                or(iszero(returndatasize()), and(gt(returndatasize(), 31), eq(mload(0x00), 1)))
            )
            if iszero(ok) {
                // TransferFailed() selector = 0x90b8ec18
                mstore(0x00, 0x90b8ec1800000000000000000000000000000000000000000000000000000000)
                revert(0x00, 4)
            }
        }
    }

    /// @notice Gas-optimized ERC20 balanceOf staticcall in Yul.
    function balanceOf(address token, address account) internal view returns (uint256 bal) {
        assembly ("memory-safe") {
            let freePtr := mload(0x40)
            // balanceOf(address) selector = 0x70a08231
            mstore(freePtr, 0x70a0823100000000000000000000000000000000000000000000000000000000)
            mstore(add(freePtr, 4), account)

            let success := staticcall(gas(), token, freePtr, 36, 0x00, 32)
            if or(iszero(success), lt(returndatasize(), 32)) {
                revert(0, 0)
            }
            bal := mload(0x00)
        }
    }
}
