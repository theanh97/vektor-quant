// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {IAerodromeV2Pool} from "../interfaces/IAerodromeV2Pool.sol";
import {PackedRouteLib} from "../libraries/PackedRouteLib.sol";

/// @title AerodromeV2Adapter
/// @notice Execution helpers for Aerodrome v2 Classic pools (Volatile & Stable).
library AerodromeV2Adapter {
    error ZeroSwapOutput();

    /// @notice Execute a funded exact-input swap on an Aerodrome v2 pool.
    function swapExactIn(address pool, address tokenIn, bool zeroForOne, uint256 amountIn)
        internal
        returns (uint256 amountOut)
    {
        amountOut = IAerodromeV2Pool(pool).getAmountOut(amountIn, tokenIn);
        if (amountOut == 0) revert ZeroSwapOutput();

        PackedRouteLib.safeTransfer(tokenIn, pool, amountIn);
        (uint256 amount0Out, uint256 amount1Out) =
            zeroForOne ? (uint256(0), amountOut) : (amountOut, uint256(0));
        IAerodromeV2Pool(pool).swap(amount0Out, amount1Out, address(this), "");
    }

    /// @notice Initiate an optimistic flash swap on an Aerodrome v2 pool (triggers `hook`).
    function initiateFlashSwap(
        address pool,
        address tokenIn,
        bool zeroForOne,
        uint256 amountIn,
        bytes memory callbackData
    ) internal returns (uint256 amountOut) {
        amountOut = IAerodromeV2Pool(pool).getAmountOut(amountIn, tokenIn);
        if (amountOut == 0) revert ZeroSwapOutput();

        (uint256 amount0Out, uint256 amount1Out) =
            zeroForOne ? (uint256(0), amountOut) : (amountOut, uint256(0));
        IAerodromeV2Pool(pool).swap(amount0Out, amount1Out, address(this), callbackData);
    }
}
