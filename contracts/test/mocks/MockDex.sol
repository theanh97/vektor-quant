// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {IAerodromeV2Callee, IAerodromeV2Pool} from "../../src/interfaces/IAerodromeV2Pool.sol";
import {IERC20} from "../../src/interfaces/IERC20.sol";
import {IUniswapV3Pool, IUniswapV3SwapCallback} from "../../src/interfaces/IUniswapV3Pool.sol";

contract MockERC20 is IERC20 {
    string public name;
    string public symbol;
    uint8 public decimals;
    mapping(address => uint256) public override balanceOf;
    mapping(address => mapping(address => uint256)) public allowance;

    constructor(string memory _name, string memory _symbol, uint8 _decimals) {
        name = _name;
        symbol = _symbol;
        decimals = _decimals;
    }

    function mint(address to, uint256 amount) external {
        balanceOf[to] += amount;
    }

    function transfer(address to, uint256 amount) external override returns (bool) {
        require(balanceOf[msg.sender] >= amount, "INSUFFICIENT_BAL");
        balanceOf[msg.sender] -= amount;
        balanceOf[to] += amount;
        return true;
    }

    function approve(address spender, uint256 amount) external override returns (bool) {
        allowance[msg.sender][spender] = amount;
        return true;
    }
}

/// @notice Deterministic mock Uniswap v3 / Slipstream CL pool with configurable spot price (1e18).
contract MockUniV3Pool is IUniswapV3Pool {
    address public override token0;
    address public override token1;
    uint24 public override fee;
    uint128 public override liquidity = 1e24;
    /// @dev Price of 1 token0 in token1 scaled by 1e18 (raw units).
    uint256 public price1Per0Wad;

    constructor(address _token0, address _token1, uint24 _fee, uint256 _price1Per0Wad) {
        token0 = _token0;
        token1 = _token1;
        fee = _fee;
        price1Per0Wad = _price1Per0Wad;
    }

    function setPrice(uint256 _price1Per0Wad) external {
        price1Per0Wad = _price1Per0Wad;
    }

    function swap(
        address recipient,
        bool zeroForOne,
        int256 amountSpecified,
        uint160,
        bytes calldata data
    ) external override returns (int256 amount0, int256 amount1) {
        require(amountSpecified > 0, "EXACT_IN_ONLY");
        uint256 amountIn = uint256(amountSpecified);
        uint256 amountInAfterFee = (amountIn * (1_000_000 - fee)) / 1_000_000;

        if (zeroForOne) {
            uint256 amountOut = (amountInAfterFee * price1Per0Wad) / 1e18;
            uint256 balBefore = IERC20(token0).balanceOf(address(this));
            require(IERC20(token1).transfer(recipient, amountOut), "OUT_TRANSFER_FAIL");
            amount0 = int256(amountIn);
            amount1 = -int256(amountOut);
            IUniswapV3SwapCallback(msg.sender).uniswapV3SwapCallback(amount0, amount1, data);
            require(IERC20(token0).balanceOf(address(this)) >= balBefore + amountIn, "UNPAID_0");
        } else {
            uint256 amountOut = (amountInAfterFee * 1e18) / price1Per0Wad;
            uint256 balBefore = IERC20(token1).balanceOf(address(this));
            require(IERC20(token0).transfer(recipient, amountOut), "OUT_TRANSFER_FAIL");
            amount0 = -int256(amountOut);
            amount1 = int256(amountIn);
            IUniswapV3SwapCallback(msg.sender).uniswapV3SwapCallback(amount0, amount1, data);
            require(IERC20(token1).balanceOf(address(this)) >= balBefore + amountIn, "UNPAID_1");
        }
    }
}

/// @notice Deterministic mock Aerodrome v2 Classic pool supporting both funded swaps and `hook`.
contract MockAeroV2Pool is IAerodromeV2Pool {
    address public override token0;
    address public override token1;
    bool public override stable;
    uint256 public feeBps;
    /// @dev Price of 1 token0 in token1 scaled by 1e18 (raw units).
    uint256 public price1Per0Wad;
    uint256 private _lastBal0;
    uint256 private _lastBal1;

    constructor(address _token0, address _token1, uint256 _feeBps, uint256 _price1Per0Wad) {
        token0 = _token0;
        token1 = _token1;
        feeBps = _feeBps;
        price1Per0Wad = _price1Per0Wad;
    }

    function sync() external {
        _lastBal0 = IERC20(token0).balanceOf(address(this));
        _lastBal1 = IERC20(token1).balanceOf(address(this));
    }

    function getReserves() external view override returns (uint256, uint256, uint256) {
        return (_lastBal0, _lastBal1, block.timestamp);
    }

    function getAmountOut(uint256 amountIn, address tokenIn)
        public
        view
        override
        returns (uint256)
    {
        uint256 inAfterFee = (amountIn * (10_000 - feeBps)) / 10_000;
        if (tokenIn == token0) {
            return (inAfterFee * price1Per0Wad) / 1e18;
        }
        return (inAfterFee * 1e18) / price1Per0Wad;
    }

    function swap(uint256 amount0Out, uint256 amount1Out, address to, bytes calldata data)
        external
        override
    {
        if (amount0Out > 0) require(IERC20(token0).transfer(to, amount0Out), "OUT0_FAIL");
        if (amount1Out > 0) require(IERC20(token1).transfer(to, amount1Out), "OUT1_FAIL");

        if (data.length > 0) {
            IAerodromeV2Callee(to).hook(msg.sender, amount0Out, amount1Out, data);
        }

        uint256 bal0 = IERC20(token0).balanceOf(address(this));
        uint256 bal1 = IERC20(token1).balanceOf(address(this));
        uint256 in0 = bal0 > _lastBal0 - amount0Out ? bal0 - (_lastBal0 - amount0Out) : 0;
        uint256 in1 = bal1 > _lastBal1 - amount1Out ? bal1 - (_lastBal1 - amount1Out) : 0;

        if (amount1Out > 0) {
            require(getAmountOut(in0, token0) >= amount1Out, "INSUFFICIENT_IN0");
        }
        if (amount0Out > 0) {
            require(getAmountOut(in1, token1) >= amount0Out, "INSUFFICIENT_IN1");
        }

        _lastBal0 = bal0;
        _lastBal1 = bal1;
    }
}
