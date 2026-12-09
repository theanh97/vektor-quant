// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @title Aerodrome v2 Classic Pool Interface (Volatile & Stable)
interface IAerodromeV2Pool {
    function token0() external view returns (address);
    function token1() external view returns (address);
    function stable() external view returns (bool);
    function getReserves()
        external
        view
        returns (uint256 reserve0, uint256 reserve1, uint256 blockTimestampLast);

    function getAmountOut(uint256 amountIn, address tokenIn) external view returns (uint256);

    function swap(uint256 amount0Out, uint256 amount1Out, address to, bytes calldata data) external;
}

/// @title Aerodrome v2 Flash Swap Callback
interface IAerodromeV2Callee {
    function hook(address sender, uint256 amount0, uint256 amount1, bytes calldata data) external;
}
