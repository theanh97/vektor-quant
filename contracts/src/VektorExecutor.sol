// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {AerodromeV2Adapter} from "./adapters/AerodromeV2Adapter.sol";
import {UniswapV3Adapter} from "./adapters/UniswapV3Adapter.sol";
import {IAerodromeV2Callee} from "./interfaces/IAerodromeV2Pool.sol";
import {IUniswapV3SwapCallback} from "./interfaces/IUniswapV3Pool.sol";
import {PackedRouteLib} from "./libraries/PackedRouteLib.sol";
import {TransientLock} from "./libraries/TransientLock.sol";

/// @title VektorExecutor
/// @notice Zero-principal-risk atomic arbitrage executor for Base (Uniswap v3 & Aerodrome).
/// @dev Uses EIP-1153 transient storage for callback authorization and Yul packed route decoding.
contract VektorExecutor is IUniswapV3SwapCallback, IAerodromeV2Callee {
    // -------------------------------------------------------------------------
    // Storage
    // -------------------------------------------------------------------------

    /// @notice Cold wallet owner (Safe Multisig): withdraws profits, pauses, updates executor.
    address public owner;

    /// @notice Pending owner for safe 2-step ownership transfer.
    address public pendingOwner;

    /// @notice Hot wallet authorized to trigger atomic arbitrage executions.
    address public executor;

    /// @notice Emergency pause flag halting all arbitrage execution.
    bool public paused;

    // -------------------------------------------------------------------------
    // Events
    // -------------------------------------------------------------------------

    event OwnershipTransferStarted(address indexed previousOwner, address indexed newOwner);
    event OwnershipTransferred(address indexed previousOwner, address indexed newOwner);
    event ExecutorUpdated(address indexed previousExecutor, address indexed newExecutor);
    event Paused(address indexed account);
    event Unpaused(address indexed account);
    event TokensRescued(address indexed token, address indexed to, uint256 amount);
    event EthRescued(address indexed to, uint256 amount);
    event ArbExecuted(address indexed profitToken, uint256 amountIn, uint256 profit);

    // -------------------------------------------------------------------------
    // Custom Errors
    // -------------------------------------------------------------------------

    error Unauthorized();
    error ZeroAddress();
    error ZeroAmount();
    error ContractPaused();
    error InvalidCallbackCaller();
    error InvalidRoute();
    error UnsupportedDex(uint8 dexType);
    error InsufficientProfit(uint256 actualProfit, uint256 minProfit);
    error EthTransferFailed();

    // -------------------------------------------------------------------------
    // Modifiers
    // -------------------------------------------------------------------------

    modifier onlyOwner() {
        if (msg.sender != owner) revert Unauthorized();
        _;
    }

    modifier onlyExecutor() {
        if (msg.sender != executor) revert Unauthorized();
        _;
    }

    modifier whenNotPaused() {
        if (paused) revert ContractPaused();
        _;
    }

    // -------------------------------------------------------------------------
    // Constructor
    // -------------------------------------------------------------------------

    constructor(address initialOwner, address initialExecutor) {
        if (initialOwner == address(0) || initialExecutor == address(0)) revert ZeroAddress();
        owner = initialOwner;
        executor = initialExecutor;
        emit OwnershipTransferred(address(0), initialOwner);
        emit ExecutorUpdated(address(0), initialExecutor);
    }

    receive() external payable {}

    // -------------------------------------------------------------------------
    // Owner Governance & Emergency Controls
    // -------------------------------------------------------------------------

    function transferOwnership(address newOwner) external onlyOwner {
        if (newOwner == address(0)) revert ZeroAddress();
        pendingOwner = newOwner;
        emit OwnershipTransferStarted(owner, newOwner);
    }

    function acceptOwnership() external {
        if (msg.sender != pendingOwner) revert Unauthorized();
        address previousOwner = owner;
        owner = pendingOwner;
        pendingOwner = address(0);
        emit OwnershipTransferred(previousOwner, owner);
    }

    function setExecutor(address newExecutor) external onlyOwner {
        if (newExecutor == address(0)) revert ZeroAddress();
        address previousExecutor = executor;
        executor = newExecutor;
        emit ExecutorUpdated(previousExecutor, newExecutor);
    }

    function pause() external onlyOwner {
        paused = true;
        emit Paused(msg.sender);
    }

    function unpause() external onlyOwner {
        paused = false;
        emit Unpaused(msg.sender);
    }

    /// @notice Withdraw accumulated arbitrage profits or rescue stuck ERC20 tokens.
    function rescueTokens(address token, address to, uint256 amount) external onlyOwner {
        if (token == address(0) || to == address(0)) revert ZeroAddress();
        if (amount == 0) revert ZeroAmount();
        PackedRouteLib.safeTransfer(token, to, amount);
        emit TokensRescued(token, to, amount);
    }

    /// @notice Withdraw ETH held by the contract to the Safe Multisig owner.
    function rescueETH(address to, uint256 amount) external onlyOwner {
        if (to == address(0)) revert ZeroAddress();
        if (amount == 0) revert ZeroAmount();
        (bool ok,) = to.call{value: amount}("");
        if (!ok) revert EthTransferFailed();
        emit EthRescued(to, amount);
    }

    // -------------------------------------------------------------------------
    // Atomic Arbitrage Entry Points
    // -------------------------------------------------------------------------

    /// @notice Execute a zero-principal-risk flash-swap atomic arbitrage.
    /// @param flashPool        Pool providing the initial optimistic flash swap.
    /// @param flashDexType     0 = Uniswap v3, 1 = Aerodrome Slipstream CL, 2 = Aerodrome v2.
    /// @param flashTokenIn     Token owed back to `flashPool` (also the profit denomination token).
    /// @param zeroForOne       Swap direction on `flashPool` (true: token0 -> token1).
    /// @param amountIn         Exact input amount for `flashPool` (repaid at end of callback).
    /// @param minProfit        Minimum required net balance gain in `flashTokenIn` (reverts if unmet).
    /// @param packedSteps      62-byte-packed opposing route executed inside the flash callback.
    function executeFlashArb(
        address flashPool,
        uint8 flashDexType,
        address flashTokenIn,
        bool zeroForOne,
        uint256 amountIn,
        uint256 minProfit,
        bytes calldata packedSteps
    ) external onlyExecutor whenNotPaused returns (uint256 profit) {
        if (flashPool == address(0) || flashTokenIn == address(0)) revert ZeroAddress();
        if (amountIn == 0) revert ZeroAmount();
        if (packedSteps.length == 0 || packedSteps.length % PackedRouteLib.STEP_SIZE != 0) {
            revert InvalidRoute();
        }

        uint256 balanceBefore = PackedRouteLib.balanceOf(flashTokenIn, address(this));

        TransientLock.setExpectedPool(flashPool);

        if (
            flashDexType == PackedRouteLib.DEX_UNISWAP_V3
                || flashDexType == PackedRouteLib.DEX_AERODROME_CL
        ) {
            bytes memory cbData = abi.encode(false, flashTokenIn, packedSteps);
            UniswapV3Adapter.swapExactIn(flashPool, zeroForOne, amountIn, cbData);
        } else if (flashDexType == PackedRouteLib.DEX_AERODROME_V2) {
            bytes memory cbData = abi.encode(flashTokenIn, amountIn, packedSteps);
            AerodromeV2Adapter.initiateFlashSwap(
                flashPool, flashTokenIn, zeroForOne, amountIn, cbData
            );
        } else {
            TransientLock.clearExpectedPool();
            revert UnsupportedDex(flashDexType);
        }

        TransientLock.clearExpectedPool();

        uint256 balanceAfter = PackedRouteLib.balanceOf(flashTokenIn, address(this));
        profit = balanceAfter > balanceBefore ? balanceAfter - balanceBefore : 0;
        if (profit < minProfit) revert InsufficientProfit(profit, minProfit);

        emit ArbExecuted(flashTokenIn, amountIn, profit);
    }

    /// @notice Execute a multi-hop atomic arbitrage funded by tokens already held in this contract.
    function executeFundedArb(
        address profitToken,
        uint256 amountIn,
        uint256 minProfit,
        bytes calldata packedSteps
    ) external onlyExecutor whenNotPaused returns (uint256 profit) {
        if (profitToken == address(0)) revert ZeroAddress();
        if (amountIn == 0) revert ZeroAmount();
        if (packedSteps.length == 0 || packedSteps.length % PackedRouteLib.STEP_SIZE != 0) {
            revert InvalidRoute();
        }

        uint256 balanceBefore = PackedRouteLib.balanceOf(profitToken, address(this));

        _executePackedStepsCalldata(packedSteps, amountIn);

        uint256 balanceAfter = PackedRouteLib.balanceOf(profitToken, address(this));
        profit = balanceAfter > balanceBefore ? balanceAfter - balanceBefore : 0;
        if (profit < minProfit) revert InsufficientProfit(profit, minProfit);

        emit ArbExecuted(profitToken, amountIn, profit);
    }

    // -------------------------------------------------------------------------
    // Flash Swap Callbacks
    // -------------------------------------------------------------------------

    /// @inheritdoc IUniswapV3SwapCallback
    function uniswapV3SwapCallback(
        int256 amount0Delta,
        int256 amount1Delta,
        bytes calldata data
    ) external override {
        if (msg.sender != TransientLock.getExpectedPool()) revert InvalidCallbackCaller();
        TransientLock.clearExpectedPool();

        (bool isNestedPayOnly, address payToken, bytes memory packedSteps) =
            abi.decode(data, (bool, address, bytes));

        uint256 amountOwed = amount0Delta > 0 ? uint256(amount0Delta) : uint256(amount1Delta);

        if (isNestedPayOnly) {
            PackedRouteLib.safeTransfer(payToken, msg.sender, amountOwed);
            return;
        }

        uint256 receivedAmount =
            amount0Delta < 0 ? uint256(-amount0Delta) : uint256(-amount1Delta);

        _executePackedStepsMemory(packedSteps, receivedAmount);

        PackedRouteLib.safeTransfer(payToken, msg.sender, amountOwed);
    }

    /// @inheritdoc IAerodromeV2Callee
    function hook(address sender, uint256 amount0, uint256 amount1, bytes calldata data)
        external
        override
    {
        if (msg.sender != TransientLock.getExpectedPool() || sender != address(this)) {
            revert InvalidCallbackCaller();
        }
        TransientLock.clearExpectedPool();

        (address repayToken, uint256 amountOwed, bytes memory packedSteps) =
            abi.decode(data, (address, uint256, bytes));

        uint256 receivedAmount = amount0 > 0 ? amount0 : amount1;

        _executePackedStepsMemory(packedSteps, receivedAmount);

        PackedRouteLib.safeTransfer(repayToken, msg.sender, amountOwed);
    }

    // -------------------------------------------------------------------------
    // Internal Route Execution
    // -------------------------------------------------------------------------

    function _executePackedStepsCalldata(bytes calldata packedSteps, uint256 amountIn)
        internal
        returns (uint256 currentAmount)
    {
        uint256 numSteps = packedSteps.length / PackedRouteLib.STEP_SIZE;
        currentAmount = amountIn;

        for (uint256 i = 0; i < numSteps;) {
            (uint8 dexType, address pool, address tokenIn,, bool zeroForOne) =
                PackedRouteLib.decodeStep(packedSteps, i);
            currentAmount = _executeSingleHop(dexType, pool, tokenIn, zeroForOne, currentAmount);
            unchecked {
                ++i;
            }
        }
    }

    function _executePackedStepsMemory(bytes memory packedSteps, uint256 amountIn)
        internal
        returns (uint256 currentAmount)
    {
        uint256 numSteps = packedSteps.length / PackedRouteLib.STEP_SIZE;
        currentAmount = amountIn;

        for (uint256 i = 0; i < numSteps;) {
            (uint8 dexType, address pool, address tokenIn,, bool zeroForOne) =
                PackedRouteLib.decodeStepMemory(packedSteps, i);
            currentAmount = _executeSingleHop(dexType, pool, tokenIn, zeroForOne, currentAmount);
            unchecked {
                ++i;
            }
        }
    }

    function _executeSingleHop(
        uint8 dexType,
        address pool,
        address tokenIn,
        bool zeroForOne,
        uint256 amountIn
    ) internal returns (uint256 amountOut) {
        if (
            dexType == PackedRouteLib.DEX_UNISWAP_V3 || dexType == PackedRouteLib.DEX_AERODROME_CL
        ) {
            TransientLock.setExpectedPool(pool);
            bytes memory nestedCb = abi.encode(true, tokenIn, bytes(""));
            amountOut = UniswapV3Adapter.swapExactIn(pool, zeroForOne, amountIn, nestedCb);
            TransientLock.clearExpectedPool();
        } else if (dexType == PackedRouteLib.DEX_AERODROME_V2) {
            amountOut = AerodromeV2Adapter.swapExactIn(pool, tokenIn, zeroForOne, amountIn);
        } else {
            revert UnsupportedDex(dexType);
        }
    }
}
