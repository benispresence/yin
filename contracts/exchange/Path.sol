// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

/// @dev The way of a swap: a token (20 bytes), then for each pool its fee (3
/// bytes) and the token that comes out. The fee is in millionths, and 0 stands
/// for the symmetrical pool. With other fees this is Uniswap v3's path.
library Path {
    uint256 private constant STEP = 23;

    error BadPath();

    function pools(bytes memory path) internal pure returns (uint256 count) {
        if (path.length < 20 + STEP || (path.length - 20) % STEP != 0) revert BadPath();
        return (path.length - 20) / STEP;
    }

    /// @dev What goes into pool `i`, its fee, and what comes out.
    function pool(bytes memory path, uint256 i) internal pure returns (address a, uint24 fee, address b) {
        uint256 at = i * STEP;
        if (path.length < at + 20 + STEP) revert BadPath();
        assembly ("memory-safe") {
            let word := add(add(path, 32), at)
            a := shr(96, mload(word))
            fee := shr(232, mload(add(word, 20)))
            b := shr(96, mload(add(word, 23)))
        }
    }

    /// @dev The path without its last pool.
    function before(bytes memory path) internal pure returns (bytes memory out) {
        out = new bytes(path.length - STEP);
        assembly ("memory-safe") {
            mcopy(add(out, 32), add(path, 32), mload(out))
        }
    }
}
