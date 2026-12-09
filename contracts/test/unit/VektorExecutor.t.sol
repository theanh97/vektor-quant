// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {VektorExecutor} from "../../src/VektorExecutor.sol";
import {PackedRouteLib} from "../../src/libraries/PackedRouteLib.sol";
import {MockAeroV2Pool, MockERC20, MockUniV3Pool} from "../mocks/MockDex.sol";

contract VektorExecutorUnitTest is Test {
    address internal safeOwner = makeAddr("safeOwner");
    address internal hotExecutor = makeAddr("hotExecutor");
    address internal attacker = makeAddr("attacker");

    MockERC20 internal weth;
    MockERC20 internal usdc;
    MockUniV3Pool internal uniV3Pool;
    MockUniV3Pool internal aeroClPool;
    MockAeroV2Pool internal aeroV2Pool;
    VektorExecutor internal vektor;

    function setUp() public {
        weth = new MockERC20("Wrapped Ether", "WETH", 18);
        usdc = new MockERC20("USD Coin", "USDC", 6);

        // UniV3 prices WETH at 3,000 USDC (raw price1Per0 = 3000 * 1e6 / 1e18 * 1e18 = 3000e6)
        uniV3Pool = new MockUniV3Pool(address(weth), address(usdc), 500, 3_000e6);
        // Aero Slipstream CL prices WETH at 3,030 USDC (+1.0% dislocation)
        aeroClPool = new MockUniV3Pool(address(weth), address(usdc), 123, 3_030e6);
        // Aero v2 prices WETH at 3,045 USDC (+1.5% dislocation)
        aeroV2Pool = new MockAeroV2Pool(address(weth), address(usdc), 30, 3_045e6);

        weth.mint(address(uniV3Pool), 1_000 ether);
        usdc.mint(address(uniV3Pool), 3_000_000e6);

        weth.mint(address(aeroClPool), 1_000 ether);
        usdc.mint(address(aeroClPool), 3_000_000e6);

        weth.mint(address(aeroV2Pool), 1_000 ether);
        usdc.mint(address(aeroV2Pool), 3_000_000e6);
        aeroV2Pool.sync();

        vektor = new VektorExecutor(safeOwner, hotExecutor);
    }

    // -------------------------------------------------------------------------
    // Access Control & Emergency Rescue
    // -------------------------------------------------------------------------

    function test_OnlyExecutorCanExecute() public {
        bytes memory route = PackedRouteLib.encodeStep(
            PackedRouteLib.DEX_AERODROME_V2, address(aeroV2Pool), address(usdc), address(weth), false
        );
        vm.prank(attacker);
        vm.expectRevert(VektorExecutor.Unauthorized.selector);
        vektor.executeFlashArb(
            address(uniV3Pool),
            PackedRouteLib.DEX_UNISWAP_V3,
            address(weth),
            true,
            1 ether,
            0,
            route
        );
    }

    function test_TwoStepOwnershipTransfer() public {
        address newOwner = makeAddr("newSafeOwner");
        vm.prank(safeOwner);
        vektor.transferOwnership(newOwner);
        assertEq(vektor.pendingOwner(), newOwner);
        assertEq(vektor.owner(), safeOwner);

        vm.prank(attacker);
        vm.expectRevert(VektorExecutor.Unauthorized.selector);
        vektor.acceptOwnership();

        vm.prank(newOwner);
        vektor.acceptOwnership();
        assertEq(vektor.owner(), newOwner);
        assertEq(vektor.pendingOwner(), address(0));
    }

    function test_PauseHaltsExecutionAndOwnerRescuesFunds() public {
        vm.prank(safeOwner);
        vektor.pause();

        bytes memory route = PackedRouteLib.encodeStep(
            PackedRouteLib.DEX_AERODROME_V2, address(aeroV2Pool), address(usdc), address(weth), false
        );
        vm.prank(hotExecutor);
        vm.expectRevert(VektorExecutor.ContractPaused.selector);
        vektor.executeFlashArb(
            address(uniV3Pool),
            PackedRouteLib.DEX_UNISWAP_V3,
            address(weth),
            true,
            1 ether,
            0,
            route
        );

        // Rescue ERC20 & ETH
        weth.mint(address(vektor), 2 ether);
        vm.deal(address(vektor), 1 ether);

        vm.prank(attacker);
        vm.expectRevert(VektorExecutor.Unauthorized.selector);
        vektor.rescueTokens(address(weth), attacker, 1 ether);

        vm.prank(safeOwner);
        vektor.rescueTokens(address(weth), safeOwner, 2 ether);
        assertEq(weth.balanceOf(safeOwner), 2 ether);

        vm.prank(safeOwner);
        vektor.rescueETH(safeOwner, 1 ether);
        assertEq(safeOwner.balance, 1 ether);
    }

    // -------------------------------------------------------------------------
    // Callback Security (TransientLock)
    // -------------------------------------------------------------------------

    function test_RevertOnUnauthorizedUniswapV3Callback() public {
        vm.prank(attacker);
        vm.expectRevert(VektorExecutor.InvalidCallbackCaller.selector);
        vektor.uniswapV3SwapCallback(1 ether, -3000e6, "");
    }

    function test_RevertOnUnauthorizedAerodromeHook() public {
        vm.prank(attacker);
        vm.expectRevert(VektorExecutor.InvalidCallbackCaller.selector);
        vektor.hook(address(vektor), 0, 3000e6, "");
    }

    // -------------------------------------------------------------------------
    // Atomic Flash Arbitrage Execution Paths
    // -------------------------------------------------------------------------

    function test_FlashArb_AeroV2ToUniV3_ZeroPrincipalProfit() public {
        // Sell 1 WETH at 3,045 USDC on AeroV2 (flash), buy back WETH at 3,000 USDC on UniV3
        bytes memory opposingStep = PackedRouteLib.encodeStep(
            PackedRouteLib.DEX_UNISWAP_V3, address(uniV3Pool), address(usdc), address(weth), false
        );

        assertEq(weth.balanceOf(address(vektor)), 0);

        vm.prank(hotExecutor);
        uint256 profit = vektor.executeFlashArb(
            address(aeroV2Pool),
            PackedRouteLib.DEX_AERODROME_V2,
            address(weth),
            true,
            1 ether,
            0.01 ether,
            opposingStep
        );

        assertGt(profit, 0.01 ether);
        assertEq(weth.balanceOf(address(vektor)), profit);
    }

    function test_FlashArb_AeroSlipstreamCLToUniV3_NestedV3Callbacks() public {
        // Sell 2 WETH at 3,030 USDC on Aero Slipstream CL (flash), buy back at 3,000 USDC on UniV3
        bytes memory opposingStep = PackedRouteLib.encodeStep(
            PackedRouteLib.DEX_UNISWAP_V3, address(uniV3Pool), address(usdc), address(weth), false
        );

        vm.prank(hotExecutor);
        uint256 profit = vektor.executeFlashArb(
            address(aeroClPool),
            PackedRouteLib.DEX_AERODROME_CL,
            address(weth),
            true,
            2 ether,
            0.015 ether,
            opposingStep
        );

        assertGt(profit, 0.015 ether);
        assertEq(weth.balanceOf(address(vektor)), profit);
    }

    function test_FlashArb_RevertsAtomicallyWhenProfitBelowMinProfit() public {
        bytes memory opposingStep = PackedRouteLib.encodeStep(
            PackedRouteLib.DEX_UNISWAP_V3, address(uniV3Pool), address(usdc), address(weth), false
        );

        vm.prank(hotExecutor);
        vm.expectRevert(); // InsufficientProfit
        vektor.executeFlashArb(
            address(aeroClPool),
            PackedRouteLib.DEX_AERODROME_CL,
            address(weth),
            true,
            1 ether,
            0.5 ether, // Unrealistically high minProfit forces atomic revert
            opposingStep
        );

        assertEq(weth.balanceOf(address(vektor)), 0);
    }

    function test_FundedArb_MultiHopExecution() public {
        weth.mint(address(vektor), 1 ether);

        bytes memory route = bytes.concat(
            PackedRouteLib.encodeStep(
                PackedRouteLib.DEX_AERODROME_V2,
                address(aeroV2Pool),
                address(weth),
                address(usdc),
                true
            ),
            PackedRouteLib.encodeStep(
                PackedRouteLib.DEX_UNISWAP_V3,
                address(uniV3Pool),
                address(usdc),
                address(weth),
                false
            )
        );

        vm.prank(hotExecutor);
        uint256 profit = vektor.executeFundedArb(address(weth), 1 ether, 0.01 ether, route);
        assertGt(profit, 0.01 ether);
        assertEq(weth.balanceOf(address(vektor)), 1 ether + profit);
    }
}
