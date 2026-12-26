// SPDX-License-Identifier: GPL-2.0-or-later
pragma solidity 0.8.26;

import {AsymmetricalPool} from "./AsymmetricalPool.sol";
import {WYIN} from "./Addresses.sol";

/// @title Makes the asymmetrical pools, up to four for each pair of tokens.
/// @notice Genesis places this contract at 0x000000000000000000000000000000000000094b.
/// It does what Uniswap v3's factory does, but nobody owns it, and its four fees
/// can't change.
contract AsymmetricalFactory {
    struct Parameters {
        address factory;
        address token0;
        address token1;
        uint24 fee;
        int24 tickSpacing;
    }

    struct Listed {
        address token0;
        uint24 fee;
        address token1;
        address pool;
    }

    // The client reads slots 0 and 1 for its pages.
    mapping(address a => mapping(address b => mapping(uint24 fee => address pool))) public getPool;
    Listed[] public allPools;
    /// @dev What a new pool asks for while it is made.
    Parameters public parameters;

    event PoolCreated(
        address indexed token0, address indexed token1, uint24 indexed fee, int24 tickSpacing, address pool
    );

    error NotAllowed();
    error Exists();

    function allPoolsLength() external view returns (uint256) {
        return allPools.length;
    }

    /// @notice The fees, in millionths, and how far apart the prices are that a range can have.
    function feeAmountTickSpacing(uint24 fee) public pure returns (int24) {
        if (fee == 100) return 1;
        if (fee == 500) return 10;
        if (fee == 3000) return 60;
        if (fee == 10000) return 200;
        return 0;
    }

    function createPool(address a, address b, uint24 fee) external returns (address pool) {
        (address t0, address t1) = a < b ? (a, b) : (b, a);
        int24 tickSpacing = feeAmountTickSpacing(fee);
        if (t0 == address(0) || t0 == t1 || t1 == WYIN || tickSpacing == 0) revert NotAllowed();
        if (getPool[t0][t1][fee] != address(0)) revert Exists();
        parameters = Parameters(address(this), t0, t1, fee, tickSpacing);
        pool = address(new AsymmetricalPool{salt: keccak256(abi.encode(t0, t1, fee))}());
        delete parameters;
        getPool[t0][t1][fee] = pool;
        getPool[t1][t0][fee] = pool;
        allPools.push(Listed(t0, fee, t1, pool));
        emit PoolCreated(t0, t1, fee, tickSpacing, pool);
    }
}
