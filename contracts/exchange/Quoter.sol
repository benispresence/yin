// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import "./Addresses.sol";
import {Path} from "./Path.sol";
import {
    HIGHEST,
    LOWEST,
    NoLiquidity,
    asymmetricalPool,
    symmetricalIn,
    symmetricalOut,
    symmetricalPool
} from "./Router.sol";

/// @title Says what a swap would give or cost, without doing it.
/// @notice Genesis places this contract at 0x000000000000000000000000000000000000094e.
/// Ask it with eth_call, since it costs much gas. The answer has an amount for
/// each token of the path.
contract YinQuoter {
    using Path for bytes;

    /// @notice What `amount` of the first token brings, pool by pool.
    function quoteIn(bytes memory path, uint256 amount) external returns (uint256[] memory amounts) {
        uint256 count = path.pools();
        amounts = new uint256[](count + 1);
        amounts[0] = amount;
        for (uint256 i = 0; i < count; i++) {
            (address a, uint24 fee, address b) = path.pool(i);
            if (fee == 0) {
                (, uint256 reserveA, uint256 reserveB) = symmetricalPool(a, b);
                if (reserveA == 0) revert NoLiquidity();
                amounts[i + 1] = symmetricalOut(amounts[i], reserveA, reserveB);
            } else {
                uint256 paid;
                (paid, amounts[i + 1]) = _try(a, b, fee, int256(amounts[i]));
                if (paid != amounts[i]) revert NoLiquidity();
            }
            if (amounts[i + 1] == 0) revert NoLiquidity();
        }
    }

    /// @notice What `amount` of the last token costs, pool by pool.
    function quoteOut(bytes memory path, uint256 amount) external returns (uint256[] memory amounts) {
        uint256 count = path.pools();
        amounts = new uint256[](count + 1);
        amounts[count] = amount;
        for (uint256 i = count; i > 0; i--) {
            (address a, uint24 fee, address b) = path.pool(i - 1);
            if (fee == 0) {
                (, uint256 reserveA, uint256 reserveB) = symmetricalPool(a, b);
                if (amounts[i] >= reserveB) revert NoLiquidity();
                amounts[i - 1] = symmetricalIn(amounts[i], reserveA, reserveB);
            } else {
                uint256 got;
                (amounts[i - 1], got) = _try(a, b, fee, -int256(amounts[i]));
                if (got != amounts[i]) revert NoLiquidity();
            }
        }
    }

    /// @dev Swaps until the pool asks for its tokens, and then undoes it all.
    function _try(address a, address b, uint24 fee, int256 amount) private returns (uint256 paid, uint256 got) {
        address pool = asymmetricalPool(a, b, fee);
        try IAsymmetricalPool(pool).swap(address(this), a < b, amount, a < b ? LOWEST : HIGHEST, "") {}
        catch (bytes memory why) {
            if (why.length != 64) revert NoLiquidity();
            (int256 d0, int256 d1) = abi.decode(why, (int256, int256));
            (paid, got) = a < b ? (uint256(d0), uint256(-d1)) : (uint256(d1), uint256(-d0));
        }
    }

    function uniswapV3SwapCallback(int256 amount0, int256 amount1, bytes calldata) external pure {
        assembly ("memory-safe") {
            mstore(0, amount0)
            mstore(32, amount1)
            revert(0, 64)
        }
    }
}
