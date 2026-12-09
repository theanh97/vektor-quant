// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {VektorExecutor} from "../../src/VektorExecutor.sol";
import {IERC20} from "../../src/interfaces/IERC20.sol";
import {IOPGasPriceOracle} from "../../src/interfaces/IOPGasPriceOracle.sol";
import {IUniswapV3Pool, IUniswapV3SwapCallback} from "../../src/interfaces/IUniswapV3Pool.sol";
import {PackedRouteLib} from "../../src/libraries/PackedRouteLib.sol";

/// @notice Helper contract to induce a realistic whale dislocation on a Base Mainnet fork.
contract ForkWhaleSwapper is IUniswapV3SwapCallback {
    function pushPoolPriceUp(address pool, address usdc, uint256 usdcAmountIn) external {
        IUniswapV3Pool(pool).swap(
            address(this),
            false, // USDC -> WETH pushes WETH price UP on this pool
            int256(usdcAmountIn),
            1461446703485210103287273052203988822378723970341,
            abi.encode(usdc)
        );
    }

    function uniswapV3SwapCallback(int256, int256 amount1Delta, bytes calldata data)
        external
        override
    {
        address usdc = abi.decode(data, (address));
        require(IERC20(usdc).transfer(msg.sender, uint256(amount1Delta)), "WHALE_PAY_FAIL");
    }
}

/// @title BaseMainnetForkTest
/// @notice End-to-end Base Mainnet fork tests against live Uniswap v3 & Aerodrome Slipstream pools.
/// @dev Run with: forge test --match-path test/fork/BaseMainnetFork.t.sol --fork-url https://base-rpc.publicnode.com -vvv
contract BaseMainnetForkTest is Test {
    address internal constant WETH_BASE = 0x4200000000000000000000000000000000000006;
    address internal constant USDC_BASE = 0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913;
    address internal constant UNIV3_WETH_USDC_500 = 0xd0b53D9277642d899DF5C87A3966A349A798F224;
    address internal constant AERO_CL_WETH_USDC = 0xb2cc224c1c9feE385f8ad6a55b4d94E92359DC59;
    address internal constant OP_GAS_ORACLE = 0x420000000000000000000000000000000000000F;

    address internal safeOwner = makeAddr("safeOwner");
    address internal hotExecutor = makeAddr("hotExecutor");

    function testFork_BaseGasPriceOracleIsReadable() public view {
        if (block.chainid != 8453) return; // Skip gracefully when running offline unit tests

        uint256 l1Fee = IOPGasPriceOracle(OP_GAS_ORACLE).getL1Fee(new bytes(240));
        assertGt(l1Fee, 0);
    }

    function testFork_LiveAtomicFlashArb_AerodromeSlipstreamVsUniswapV3() public {
        if (block.chainid != 8453) return; // Skip gracefully when running offline unit tests

        VektorExecutor vektor = new VektorExecutor(safeOwner, hotExecutor);
        ForkWhaleSwapper whale = new ForkWhaleSwapper();

        // Simulate a $3M USDC market buy on Aerodrome Slipstream CL, pushing WETH price up
        deal(USDC_BASE, address(whale), 3_000_000e6);
        whale.pushPoolPriceUp(AERO_CL_WETH_USDC, USDC_BASE, 3_000_000e6);

        // Now VektorExecutor executes a 0-principal Flash Swap:
        // 1) Sell 5 WETH on overpriced Aerodrome Slipstream CL -> receives USDC
        // 2) Buy back WETH on cheaper Uniswap v3 0.05% -> repays 5 WETH + keeps net profit
        bytes memory opposingStep = PackedRouteLib.encodeStep(
            PackedRouteLib.DEX_UNISWAP_V3,
            UNIV3_WETH_USDC_500,
            USDC_BASE,
            WETH_BASE,
            false
        );

        assertEq(IERC20(WETH_BASE).balanceOf(address(vektor)), 0);

        vm.prank(hotExecutor);
        uint256 profit = vektor.executeFlashArb(
            AERO_CL_WETH_USDC,
            PackedRouteLib.DEX_AERODROME_CL,
            WETH_BASE,
            true,
            5 ether,
            0.001 ether,
            opposingStep
        );

        assertGt(profit, 0.001 ether);
        assertEq(IERC20(WETH_BASE).balanceOf(address(vektor)), profit);
    }
}
