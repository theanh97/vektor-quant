// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Script, console2} from "forge-std/Script.sol";
import {VektorExecutor} from "../src/VektorExecutor.sol";

/// @title DeployVektorExecutor
/// @notice Foundry deployment script for VektorExecutor on Base (Chain ID 8453).
contract DeployVektorExecutor is Script {
    function run() external returns (VektorExecutor deployed) {
        address safeOwner = vm.envAddress("SAFE_OWNER_ADDRESS");
        address hotExecutor = vm.envAddress("EXECUTOR_ADDRESS");

        vm.startBroadcast();
        deployed = new VektorExecutor(safeOwner, hotExecutor);
        vm.stopBroadcast();

        console2.log("VektorExecutor deployed at:", address(deployed));
        console2.log("Safe Owner               :", safeOwner);
        console2.log("Hot Executor             :", hotExecutor);
    }
}
