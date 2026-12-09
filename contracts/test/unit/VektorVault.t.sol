// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {VektorVault} from "../../src/VektorVault.sol";
import {INonfungiblePositionManager} from "../../src/interfaces/INonfungiblePositionManager.sol";
import {MockERC20} from "../mocks/MockDex.sol";

contract MockPositionManager is INonfungiblePositionManager {
    uint256 private _nextId = 1;
    mapping(uint256 => uint256) public owed0;
    mapping(uint256 => uint256) public owed1;
    mapping(uint256 => address) public token0Of;
    mapping(uint256 => address) public token1Of;

    function mint(MintParams calldata params)
        external
        payable
        override
        returns (uint256 tokenId, uint128 liquidity, uint256 amount0, uint256 amount1)
    {
        tokenId = _nextId++;
        amount0 = params.amount0Desired;
        amount1 = params.amount1Desired;
        liquidity = uint128(amount0 + amount1);
        token0Of[tokenId] = params.token0;
        token1Of[tokenId] = params.token1;

        // Pull tokens using MockERC20 transfer from vault (simulating transferFrom)
        MockERC20(params.token0).mint(address(this), amount0);
        MockERC20(params.token1).mint(address(this), amount1);
        owed0[tokenId] = amount0;
        owed1[tokenId] = amount1;
    }

    function decreaseLiquidity(DecreaseLiquidityParams calldata params)
        external
        payable
        override
        returns (uint256 amount0, uint256 amount1)
    {
        amount0 = owed0[params.tokenId];
        amount1 = owed1[params.tokenId];
    }

    function collect(CollectParams calldata params)
        external
        payable
        override
        returns (uint256 amount0, uint256 amount1)
    {
        amount0 = owed0[params.tokenId];
        amount1 = owed1[params.tokenId];
        owed0[params.tokenId] = 0;
        owed1[params.tokenId] = 0;
        if (amount0 > 0) MockERC20(token0Of[params.tokenId]).mint(params.recipient, amount0);
        if (amount1 > 0) MockERC20(token1Of[params.tokenId]).mint(params.recipient, amount1);
    }

    function burn(uint256 tokenId) external payable override {
        delete token0Of[tokenId];
        delete token1Of[tokenId];
    }
}

contract VektorVaultUnitTest is Test {
    address internal safeOwner = makeAddr("safeOwner");
    address internal rebalancer = makeAddr("rebalancer");
    address internal attacker = makeAddr("attacker");

    MockERC20 internal weth;
    MockERC20 internal usdc;
    MockPositionManager internal npm;
    VektorVault internal vault;

    function setUp() public {
        weth = new MockERC20("Wrapped Ether", "WETH", 18);
        usdc = new MockERC20("USD Coin", "USDC", 6);
        npm = new MockPositionManager();
        vault = new VektorVault(safeOwner, rebalancer, address(npm), address(weth), address(usdc), 500);

        weth.mint(address(vault), 10 ether);
        usdc.mint(address(vault), 30_000e6);
    }

    function test_RebalancerCanOpenRebalanceAndClosePosition() public {
        vm.startPrank(rebalancer);
        (uint256 id1, uint128 liq1) = vault.openPosition(-196_500, -195_500, 5 ether, 15_000e6, 0, 0);
        assertEq(id1, 1);
        assertGt(liq1, 0);
        assertEq(vault.activeTokenId(), 1);

        (uint256 id2, uint128 liq2) = vault.rebalancePosition(-196_200, -195_200, 0, 0, 0, 0);
        assertEq(id2, 2);
        assertGt(liq2, 0);
        assertEq(vault.activeTickLower(), -196_200);
        assertEq(vault.activeTickUpper(), -195_200);

        vault.closePosition(0, 0);
        assertEq(vault.activeTokenId(), 0);
        vm.stopPrank();
    }

    function test_RebalancerCannotWithdrawVaultFunds() public {
        vm.prank(rebalancer);
        vm.expectRevert(VektorVault.Unauthorized.selector);
        vault.withdrawToken(address(weth), rebalancer, 1 ether);

        vm.prank(safeOwner);
        vault.withdrawToken(address(weth), safeOwner, 2 ether);
        assertEq(weth.balanceOf(safeOwner), 2 ether);
    }

    function test_PauseBlocksRebalancer() public {
        vm.prank(safeOwner);
        vault.pause();

        vm.prank(rebalancer);
        vm.expectRevert(VektorVault.ContractPaused.selector);
        vault.openPosition(-196_500, -195_500, 1 ether, 3_000e6, 0, 0);
    }
}
