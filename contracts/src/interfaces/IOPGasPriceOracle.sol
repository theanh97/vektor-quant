// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @title OP Stack GasPriceOracle Predeploy (0x420000000000000000000000000000000000000F)
interface IOPGasPriceOracle {
    function getL1Fee(bytes memory _data) external view returns (uint256);
    function l1BaseFee() external view returns (uint256);
    function blobBaseFee() external view returns (uint256);
    function baseFeeScalar() external view returns (uint32);
    function blobBaseFeeScalar() external view returns (uint32);
}
