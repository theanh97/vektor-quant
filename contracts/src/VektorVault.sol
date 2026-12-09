// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {IERC20} from "./interfaces/IERC20.sol";
import {INonfungiblePositionManager} from "./interfaces/INonfungiblePositionManager.sol";
import {PackedRouteLib} from "./libraries/PackedRouteLib.sol";

/// @title VektorVault
/// @notice Isolated on-chain custody vault for Active Liquidity Market-Making (Phase 5).
/// @dev Strictly separated from `VektorExecutor` so inventory-bearing LP capital never commingles
///      with zero-principal atomic arbitrage execution. The `rebalancer` hot wallet can only mint,
///      collect, and rebalance LP positions back into this vault; only the Safe Multisig `owner`
///      can withdraw capital or accrued fees.
contract VektorVault {
    // -------------------------------------------------------------------------
    // Storage
    // -------------------------------------------------------------------------

    address public owner;
    address public pendingOwner;
    address public rebalancer;
    bool public paused;

    INonfungiblePositionManager public immutable POSITION_MANAGER;
    address public immutable TOKEN0;
    address public immutable TOKEN1;
    uint24 public immutable POOL_FEE;

    uint256 public activeTokenId;
    uint128 public activeLiquidity;
    int24 public activeTickLower;
    int24 public activeTickUpper;

    // -------------------------------------------------------------------------
    // Events
    // -------------------------------------------------------------------------

    event OwnershipTransferStarted(address indexed previousOwner, address indexed newOwner);
    event OwnershipTransferred(address indexed previousOwner, address indexed newOwner);
    event RebalancerUpdated(address indexed previousRebalancer, address indexed newRebalancer);
    event Paused(address indexed account);
    event Unpaused(address indexed account);
    event PositionOpened(
        uint256 indexed tokenId, int24 tickLower, int24 tickUpper, uint128 liquidity
    );
    event PositionClosed(uint256 indexed tokenId, uint256 amount0, uint256 amount1);
    event FeesCollected(uint256 indexed tokenId, uint256 amount0, uint256 amount1);
    event CapitalWithdrawn(address indexed token, address indexed to, uint256 amount);

    // -------------------------------------------------------------------------
    // Custom Errors
    // -------------------------------------------------------------------------

    error Unauthorized();
    error ZeroAddress();
    error ZeroAmount();
    error ContractPaused();
    error InvalidTickRange();
    error PositionAlreadyActive();
    error NoActivePosition();

    // -------------------------------------------------------------------------
    // Modifiers
    // -------------------------------------------------------------------------

    modifier onlyOwner() {
        if (msg.sender != owner) revert Unauthorized();
        _;
    }

    modifier onlyRebalancer() {
        if (msg.sender != rebalancer) revert Unauthorized();
        _;
    }

    modifier whenNotPaused() {
        if (paused) revert ContractPaused();
        _;
    }

    // -------------------------------------------------------------------------
    // Constructor
    // -------------------------------------------------------------------------

    constructor(
        address initialOwner,
        address initialRebalancer,
        address positionManager,
        address token0,
        address token1,
        uint24 poolFee
    ) {
        if (
            initialOwner == address(0) || initialRebalancer == address(0)
                || positionManager == address(0) || token0 == address(0) || token1 == address(0)
        ) {
            revert ZeroAddress();
        }
        owner = initialOwner;
        rebalancer = initialRebalancer;
        POSITION_MANAGER = INonfungiblePositionManager(positionManager);
        TOKEN0 = token0;
        TOKEN1 = token1;
        POOL_FEE = poolFee;

        emit OwnershipTransferred(address(0), initialOwner);
        emit RebalancerUpdated(address(0), initialRebalancer);
    }

    // -------------------------------------------------------------------------
    // Owner Governance & Custody Controls (Safe Multisig)
    // -------------------------------------------------------------------------

    function transferOwnership(address newOwner) external onlyOwner {
        if (newOwner == address(0)) revert ZeroAddress();
        pendingOwner = newOwner;
        emit OwnershipTransferStarted(owner, newOwner);
    }

    function acceptOwnership() external {
        if (msg.sender != pendingOwner) revert Unauthorized();
        address prev = owner;
        owner = pendingOwner;
        pendingOwner = address(0);
        emit OwnershipTransferred(prev, owner);
    }

    function setRebalancer(address newRebalancer) external onlyOwner {
        if (newRebalancer == address(0)) revert ZeroAddress();
        address prev = rebalancer;
        rebalancer = newRebalancer;
        emit RebalancerUpdated(prev, newRebalancer);
    }

    function pause() external onlyOwner {
        paused = true;
        emit Paused(msg.sender);
    }

    function unpause() external onlyOwner {
        paused = false;
        emit Unpaused(msg.sender);
    }

    /// @notice Withdraw idle capital or accrued LP fees exclusively to Safe Multisig.
    function withdrawToken(address token, address to, uint256 amount) external onlyOwner {
        if (token == address(0) || to == address(0)) revert ZeroAddress();
        if (amount == 0) revert ZeroAmount();
        PackedRouteLib.safeTransfer(token, to, amount);
        emit CapitalWithdrawn(token, to, amount);
    }

    // -------------------------------------------------------------------------
    // Automated Active LP Management (Rebalancer Hot Wallet)
    // -------------------------------------------------------------------------

    function openPosition(
        int24 tickLower,
        int24 tickUpper,
        uint256 amount0Desired,
        uint256 amount1Desired,
        uint256 amount0Min,
        uint256 amount1Min
    ) external onlyRebalancer whenNotPaused returns (uint256 tokenId, uint128 liquidity) {
        if (activeTokenId != 0) revert PositionAlreadyActive();
        if (tickLower >= tickUpper) revert InvalidTickRange();

        _approveIfNeeded(TOKEN0, amount0Desired);
        _approveIfNeeded(TOKEN1, amount1Desired);

        (tokenId, liquidity,,) = POSITION_MANAGER.mint(
            INonfungiblePositionManager.MintParams({
                token0: TOKEN0,
                token1: TOKEN1,
                fee: POOL_FEE,
                tickLower: tickLower,
                tickUpper: tickUpper,
                amount0Desired: amount0Desired,
                amount1Desired: amount1Desired,
                amount0Min: amount0Min,
                amount1Min: amount1Min,
                recipient: address(this),
                deadline: block.timestamp
            })
        );

        activeTokenId = tokenId;
        activeLiquidity = liquidity;
        activeTickLower = tickLower;
        activeTickUpper = tickUpper;

        emit PositionOpened(tokenId, tickLower, tickUpper, liquidity);
    }

    function collectFees()
        external
        onlyRebalancer
        whenNotPaused
        returns (uint256 amount0, uint256 amount1)
    {
        if (activeTokenId == 0) revert NoActivePosition();
        (amount0, amount1) = POSITION_MANAGER.collect(
            INonfungiblePositionManager.CollectParams({
                tokenId: activeTokenId,
                recipient: address(this),
                amount0Max: type(uint128).max,
                amount1Max: type(uint128).max
            })
        );
        emit FeesCollected(activeTokenId, amount0, amount1);
    }

    function closePosition(uint256 amount0Min, uint256 amount1Min)
        public
        onlyRebalancer
        whenNotPaused
        returns (uint256 amount0, uint256 amount1)
    {
        uint256 tokenId = activeTokenId;
        if (tokenId == 0) revert NoActivePosition();

        if (activeLiquidity > 0) {
            POSITION_MANAGER.decreaseLiquidity(
                INonfungiblePositionManager.DecreaseLiquidityParams({
                    tokenId: tokenId,
                    liquidity: activeLiquidity,
                    amount0Min: amount0Min,
                    amount1Min: amount1Min,
                    deadline: block.timestamp
                })
            );
        }

        (amount0, amount1) = POSITION_MANAGER.collect(
            INonfungiblePositionManager.CollectParams({
                tokenId: tokenId,
                recipient: address(this),
                amount0Max: type(uint128).max,
                amount1Max: type(uint128).max
            })
        );

        POSITION_MANAGER.burn(tokenId);

        activeTokenId = 0;
        activeLiquidity = 0;
        activeTickLower = 0;
        activeTickUpper = 0;

        emit PositionClosed(tokenId, amount0, amount1);
    }

    /// @notice Atomically close the current LP position and re-deploy into a new volatility range.
    function rebalancePosition(
        int24 newTickLower,
        int24 newTickUpper,
        uint256 closeAmount0Min,
        uint256 closeAmount1Min,
        uint256 mintAmount0Min,
        uint256 mintAmount1Min
    ) external onlyRebalancer whenNotPaused returns (uint256 newTokenId, uint128 newLiquidity) {
        if (newTickLower >= newTickUpper) revert InvalidTickRange();
        if (activeTokenId != 0) {
            closePosition(closeAmount0Min, closeAmount1Min);
        }

        uint256 bal0 = PackedRouteLib.balanceOf(TOKEN0, address(this));
        uint256 bal1 = PackedRouteLib.balanceOf(TOKEN1, address(this));

        _approveIfNeeded(TOKEN0, bal0);
        _approveIfNeeded(TOKEN1, bal1);

        (newTokenId, newLiquidity,,) = POSITION_MANAGER.mint(
            INonfungiblePositionManager.MintParams({
                token0: TOKEN0,
                token1: TOKEN1,
                fee: POOL_FEE,
                tickLower: newTickLower,
                tickUpper: newTickUpper,
                amount0Desired: bal0,
                amount1Desired: bal1,
                amount0Min: mintAmount0Min,
                amount1Min: mintAmount1Min,
                recipient: address(this),
                deadline: block.timestamp
            })
        );

        activeTokenId = newTokenId;
        activeLiquidity = newLiquidity;
        activeTickLower = newTickLower;
        activeTickUpper = newTickUpper;

        emit PositionOpened(newTokenId, newTickLower, newTickUpper, newLiquidity);
    }

    function _approveIfNeeded(address token, uint256 amount) internal {
        if (amount > 0) {
            require(IERC20(token).approve(address(POSITION_MANAGER), amount), "APPROVE_FAIL");
        }
    }
}
