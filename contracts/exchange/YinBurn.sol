// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import "./Addresses.sol";

/// @title What is sent here is burned.
/// @notice Genesis places this contract at 0x0000000000000000000000000000000000000948.
/// After the transactions of every block, the client calls `work` and then takes
/// all YIN of this contract out of the world. No transaction has to do that.
///
/// The exchange sends a part of each swap's fee here. Pools with YIN send YIN.
/// Pools without it send the token that came in, and `work` sells it for YIN in
/// the token's symmetrical pool with YIN. If there is none, the tokens wait.
/// Anyone can burn YIN by sending it here, other exchanges too.
///
/// No sale is worth manipulating: each one is at most a 5000th of the pool's
/// tokens, and there is none while the price is more than 5% below its average.
/// To move the price that far costs more than the sale could bring
/// (docs/EXCHANGE.md). A sale also has to burn more than its gas would cost.
contract YinBurn {
    /// @dev Who calls when the client does.
    address private constant CLIENT = 0xffffFFFfFFffffffffffffffFfFFFfffFFFfFFfE;
    /// @dev The most tokens that a block sells, and the gas that each sale can use.
    uint256 public constant SALES = 4;
    uint256 public constant SALE_GAS = 300_000;
    /// @dev One sale takes at most this part of the pool's tokens.
    uint256 public constant PART = 5000;
    /// @dev The average price is that of so many seconds, or of up to a day.
    uint256 public constant WINDOW = 1800;
    uint256 public constant LONGEST = 86400;

    /// @dev What a token was worth in its pool, in YIN times 2^112.
    struct Price {
        uint256 sum; // the pool's own sum of prices at `time`
        uint224 average; // until `time`, or 0 if it isn't known yet
        uint32 time;
    }

    /// @notice All YIN that this contract has burned.
    uint256 public burned;
    uint256 private first;
    uint256 private next;
    mapping(uint256 place => address) private queue;
    /// @notice Whether a token is in the queue of those to sell.
    mapping(address token => bool) public waiting;
    mapping(address token => Price) public prices;

    error NotAllowed();

    receive() external payable {}

    /// @notice Puts a token in the queue. The pools do that with each swap. Anyone
    /// can do it for tokens that came here in another way.
    function note(address token) public {
        if (waiting[token] || token == WYIN) return;
        waiting[token] = true;
        queue[next++] = token;
    }

    /// @notice The client calls this after the transactions of every block.
    function work() external {
        if (msg.sender != CLIENT) revert NotAllowed();
        // A token that has more to sell waits for the next block.
        uint256 end = next;
        for (uint256 i = 0; i < SALES && first < end; i++) {
            address token = queue[first];
            delete queue[first++];
            waiting[token] = false;
            try this.sell{gas: SALE_GAS}(token) returns (bool more) {
                if (more) note(token);
            } catch {}
        }
        uint256 wrapped = IWrappedYin(WYIN).balanceOf(address(this));
        if (wrapped != 0) IWrappedYin(WYIN).withdraw(wrapped);
        if (address(this).balance != 0) burned += address(this).balance;
    }

    /// @dev Only `work` can call this. It is a call so that a token that fails
    /// stops nothing else. Returns whether the token has to come back.
    function sell(address token) external returns (bool again) {
        if (msg.sender != address(this)) revert NotAllowed();
        address pool = ISymmetricalFactory(SYMMETRICAL).getPair(WYIN, token);
        if (pool == address(0)) return false;
        (uint256 yin, uint256 tokens, uint32 last) = ISymmetricalPool(pool).getReserves();
        uint256 amount = IERC20(token).balanceOf(address(this));
        if (amount > tokens / PART) (amount, again) = (tokens / PART, true);
        if (_value(amount, tokens, yin) <= SALE_GAS * block.basefee) return false;
        uint256 price = (yin << 112) / tokens;
        uint256 average = _average(token, pool, price, last);
        if (average == 0 || price < average * 95 / 100) return true;
        sendToken(token, pool, amount);
        // Some tokens keep a part of what is sent.
        uint256 out = _value(IERC20(token).balanceOf(pool) - tokens, tokens, yin);
        if (out <= SALE_GAS * block.basefee) revert NotAllowed();
        ISymmetricalPool(pool).swap(out, 0, address(this), "");
    }

    /// @dev The average price of the time before this block, or 0 as long as it
    /// isn't known. What happens in this block doesn't count, since the pool adds
    /// a price to its sum only when time passes.
    function _average(address token, address pool, uint256 price, uint32 last) private returns (uint256) {
        uint256 sum = ISymmetricalPool(pool).price1CumulativeLast();
        unchecked {
            // The pool's sum and its time overflow by design.
            sum += price * (uint32(block.timestamp) - last);
        }
        Price memory p = prices[token];
        unchecked {
            uint256 passed = uint32(block.timestamp) - p.time;
            if (passed < WINDOW) return p.average;
            // No price is 2^224 or more, so no average is.
            p.average = passed <= LONGEST ? uint224((sum - p.sum) / passed) : 0;
        }
        prices[token] = Price(sum, p.average, uint32(block.timestamp));
        return p.average;
    }

    function _value(uint256 amount, uint256 tokens, uint256 yin) private pure returns (uint256) {
        if (tokens == 0) return 0;
        amount *= 9971;
        return amount * yin / (tokens * 10000 + amount);
    }
}
