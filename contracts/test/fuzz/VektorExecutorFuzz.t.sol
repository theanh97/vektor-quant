// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {VektorExecutor} from "../../src/VektorExecutor.sol";
import {PackedRouteLib} from "../../src/libraries/PackedRouteLib.sol";
import {MockERC20, MockUniV3Pool} from "../mocks/MockDex.sol";

contract VektorExecutorFuzzTest is Test {
    address internal safeOwner = makeAddr("safeOwner");
    address internal hotExecutor = makeAddr("hotExecutor");

    MockERC20 internal weth;
    MockERC20 internal usdc;
    MockUniV3Pool internal cheapPool;
    MockUniV3Pool internal richPool;
    VektorExecutor internal vektor;

    function setUp() public {
        weth = new MockERC20("Wrapped Ether", "WETH", 18);
        usdc = new MockERC20("USD Coin", "USDC", 6);

        cheapPool = new MockUniV3Pool(address(weth), address(usdc), 500, 3_000e6);
        richPool = new MockUniV3Pool(address(weth), address(usdc), 123, 3_040e6);

        weth.mint(address(cheapPool), 10_000 ether);
        usdc.mint(address(cheapPool), 30_000_000e6);
        weth.mint(address(richPool), 10_000 ether);
        usdc.mint(address(richPool), 30_000_000e6);

        vektor = new VektorExecutor(safeOwner, hotExecutor);
    }

    /// @notice Zero-principal-risk invariant: executor WETH balance never decreases.
    function testFuzz_FlashArbNeverLosesPrincipal(uint96 rawAmountIn, uint96 rawMinProfit) public {
        uint256 amountIn = bound(uint256(rawAmountIn), 0.01 ether, 50 ether);
        uint256 minProfit = bound(uint256(rawMinProfit), 0, 5 ether);

        bytes memory opposingStep = PackedRouteLib.encodeStep(
            PackedRouteLib.DEX_UNISWAP_V3, address(cheapPool), address(usdc), address(weth), false
        );

        uint256 balBefore = weth.balanceOf(address(vektor));

        vm.prank(hotExecutor);
        try vektor.executeFlashArb(
            address(richPool),
            PackedRouteLib.DEX_AERODROME_CL,
            address(weth),
            true,
            amountIn,
            minProfit,
            opposingStep
        ) returns (uint256 profit) {
            assertGe(profit, minProfit);
            assertEq(weth.balanceOf(address(vektor)), balBefore + profit);
        } catch {
            assertEq(weth.balanceOf(address(vektor)), balBefore);
        }
    }

    /// @notice PackedRouteLib encode/decode round-trip fuzz test.
    function testFuzz_PackedRouteEncodeDecodeRoundTrip(
        uint8 dexType,
        address pool,
        address tokenIn,
        address tokenOut,
        bool zeroForOne
    ) public pure {
        bytes memory encoded =
            PackedRouteLib.encodeStep(dexType, pool, tokenIn, tokenOut, zeroForOne);
        assertEq(encoded.length, PackedRouteLib.STEP_SIZE);

        (uint8 d, address p, address tIn, address tOut, bool zfo) =
            PackedRouteLib.decodeStepMemory(encoded, 0);

        assertEq(d, dexType);
        assertEq(p, pool);
        assertEq(tIn, tokenIn);
        assertEq(tOut, tokenOut);
        assertEq(zfo, zeroForOne);
    }
}
