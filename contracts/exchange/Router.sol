// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import "./Addresses.sol";
import {Path} from "./Path.sol";

/// @dev The lowest and the highest price, which leave a swap no limit.
uint160 constant LOWEST = 4295128740;
uint160 constant HIGHEST = 1461446703485210103287273052203988822378723970341;

/// @dev What so much brings in a symmetrical pool, after its fee of 0.29%.
function symmetricalOut(uint256 amountIn, uint256 reserveIn, uint256 reserveOut) pure returns (uint256) {
    amountIn *= 9971;
    return amountIn * reserveOut / (reserveIn * 10000 + amountIn);
}

/// @dev What so much costs there, rounded up.
function symmetricalIn(uint256 amountOut, uint256 reserveIn, uint256 reserveOut) pure returns (uint256) {
    return reserveIn * amountOut * 10000 / ((reserveOut - amountOut) * 9971) + 1;
}

/// @dev A symmetrical pool and its reserves, as seen by a swap from `a` to `b`.
function symmetricalPool(address a, address b) view returns (address pool, uint256 reserveA, uint256 reserveB) {
    pool = ISymmetricalFactory(SYMMETRICAL).getPair(a, b);
    if (pool == address(0)) revert NoPool();
    (reserveA, reserveB, ) = ISymmetricalPool(pool).getReserves();
    if (a > b) (reserveA, reserveB) = (reserveB, reserveA);
}

function asymmetricalPool(address a, address b, uint24 fee) view returns (address pool) {
    pool = IAsymmetricalFactory(ASYMMETRICAL).getPool(a, b, fee);
    if (pool == address(0)) revert NoPool();
}

error NoPool();
/// @dev The pool has too little for this swap.
error NoLiquidity();

/// @title Swaps through any of the exchange's pools, both kinds in one swap.
/// @notice Genesis places this contract at 0x000000000000000000000000000000000000094C.
/// Here the zero address stands for YIN itself, which the router wraps and
/// unwraps. It keeps nothing between calls. Before it can take a token, the
/// owner has to approve it. A Yin transaction can do both at once.
contract YinRouter {
    using Path for bytes;

    /// @dev One way that a part of the swap takes, and how much of it.
    struct Part {
        uint256 amount;
        bytes path;
    }

    struct Swap {
        address tokenIn;
        address tokenOut;
        Part[] parts;
        uint256 limit;
        address to;
        uint256 deadline;
    }

    /// @dev For adding, the amounts are the most to put in. For taking out, they
    /// say nothing.
    struct Liquidity {
        address tokenA;
        address tokenB;
        uint256 amountA;
        uint256 amountB;
        uint256 leastA;
        uint256 leastB;
        address to;
        uint256 deadline;
    }

    /// @dev What the router tells itself for when an asymmetrical pool asks for its tokens.
    struct Due {
        address tokenIn;
        address tokenOut;
        uint24 fee;
        address payer;
        /// The pools before this one, if they still have to make what is due.
        bytes rest;
    }

    error TooLate();
    error Busy();
    error WrongAmount();
    error WrongTokens();
    error NotAPool();
    /// @notice The price has moved: the swap would give this much, or cost it.
    error PriceMoved(uint256 amount);

    /// @dev Slots of transient storage, which a transaction forgets.
    uint256 private constant LOCK = 0;
    uint256 private constant SPENT = 1;

    modifier guard(uint256 deadline) {
        if (block.timestamp > deadline) revert TooLate();
        if (_load(LOCK) != 0) revert Busy();
        _store(LOCK, 1);
        _;
        _store(LOCK, 0);
    }

    receive() external payable {
        if (msg.sender != WYIN) revert WrongTokens();
    }

    /// @notice Swaps exactly the amounts of the parts, for at least `limit` in all.
    function swapIn(Swap calldata s) external payable guard(s.deadline) returns (uint256 amount) {
        (address payer, address receiver) = _open(s);
        address b = s.tokenOut == address(0) ? WYIN : s.tokenOut;
        uint256 had = IERC20(b).balanceOf(receiver);
        uint256 all;
        for (uint256 i = 0; i < s.parts.length; i++) {
            _check(s, s.parts[i].path);
            all += s.parts[i].amount;
            _swapIn(s.parts[i].path, s.parts[i].amount, payer, receiver);
        }
        if (s.tokenIn == address(0) && all != msg.value) revert WrongAmount();
        amount = IERC20(b).balanceOf(receiver) - had;
        if (amount < s.limit) revert PriceMoved(amount);
        if (s.tokenOut == address(0)) unwrapTo(s.to, amount);
    }

    /// @notice Swaps for exactly the amounts of the parts, and pays at most `limit`
    /// in all. If YIN pays, what is left of it comes back.
    function swapOut(Swap calldata s) external payable guard(s.deadline) returns (uint256 amount) {
        (address payer, address receiver) = _open(s);
        _store(SPENT, 0);
        uint256 all;
        for (uint256 i = 0; i < s.parts.length; i++) {
            _check(s, s.parts[i].path);
            all += s.parts[i].amount;
            _swapOut(s.parts[i].path, s.parts[i].amount, payer, receiver);
        }
        amount = _load(SPENT);
        if (amount > s.limit) revert PriceMoved(amount);
        if (s.tokenOut == address(0)) unwrapTo(s.to, all);
        if (s.tokenIn == address(0)) unwrapTo(msg.sender, msg.value - amount);
    }

    /// @dev The pool asks for what it is owed.
    function uniswapV3SwapCallback(int256 amount0, int256 amount1, bytes calldata data) external {
        Due memory due = abi.decode(data, (Due));
        if (msg.sender != asymmetricalPool(due.tokenIn, due.tokenOut, due.fee)) revert NotAPool();
        uint256 amount = uint256(amount0 > 0 ? amount0 : amount1);
        if (due.rest.length != 0) _swapOut(due.rest, amount, due.payer, msg.sender);
        else _pay(due.tokenIn, due.payer, msg.sender, amount);
    }

    /// @notice Adds to a symmetrical pool, and makes the pool if there is none.
    /// Takes as much of both as the price allows.
    function addLiquidity(Liquidity calldata l)
        external
        payable
        guard(l.deadline)
        returns (uint256 amountA, uint256 amountB, uint256 liquidity)
    {
        if (msg.value != (l.tokenA == address(0) ? l.amountA : l.tokenB == address(0) ? l.amountB : 0)) {
            revert WrongAmount();
        }
        (address a, address b) = _tokens(l.tokenA, l.tokenB);
        if (ISymmetricalFactory(SYMMETRICAL).getPair(a, b) == address(0)) {
            ISymmetricalFactory(SYMMETRICAL).createPair(a, b);
        }
        (address pool, uint256 reserveA, uint256 reserveB) = symmetricalPool(a, b);
        (amountA, amountB) = (l.amountA, l.amountB);
        if (reserveA != 0) {
            uint256 fitting = amountA * reserveB / reserveA;
            if (fitting <= amountB) amountB = fitting;
            else amountA = amountB * reserveA / reserveB;
        }
        _least(l, amountA, amountB);
        _add(l.tokenA, pool, amountA);
        _add(l.tokenB, pool, amountB);
        liquidity = ISymmetricalPool(pool).mint(l.to);
        sendYin(msg.sender, address(this).balance);
    }

    /// @notice Takes liquidity out of a symmetrical pool. The caller has to
    /// approve the pool's token, which stands for the liquidity.
    function removeLiquidity(uint256 liquidity, Liquidity calldata l)
        external
        guard(l.deadline)
        returns (uint256 amountA, uint256 amountB)
    {
        (address a, address b) = _tokens(l.tokenA, l.tokenB);
        (address pool, , ) = symmetricalPool(a, b);
        takeToken(pool, msg.sender, pool, liquidity);
        (amountA, amountB) = ISymmetricalPool(pool).burn(address(this));
        if (a > b) (amountA, amountB) = (amountB, amountA);
        _least(l, amountA, amountB);
        _give(l.tokenA, l.to);
        _give(l.tokenB, l.to);
    }

    function _least(Liquidity calldata l, uint256 amountA, uint256 amountB) private pure {
        if (amountA < l.leastA) revert PriceMoved(amountA);
        if (amountB < l.leastB) revert PriceMoved(amountB);
    }

    /// @dev Sends all that is here, since the router keeps nothing.
    function _give(address token, address to) private {
        if (token == address(0)) unwrapTo(to, IERC20(WYIN).balanceOf(address(this)));
        else sendToken(token, to, IERC20(token).balanceOf(address(this)));
    }

    function _tokens(address tokenA, address tokenB) private pure returns (address a, address b) {
        a = tokenA == address(0) ? WYIN : tokenA;
        b = tokenB == address(0) ? WYIN : tokenB;
        if (a == b) revert WrongTokens();
    }

    function _add(address token, address pool, uint256 amount) private {
        if (token != address(0)) return takeToken(token, msg.sender, pool, amount);
        IWrappedYin(WYIN).deposit{value: amount}();
        sendToken(WYIN, pool, amount);
    }

    /// @dev Wraps YIN that came with the call. Says who pays the first pools, and
    /// to whom the last ones pay.
    function _open(Swap calldata s) private returns (address payer, address receiver) {
        _tokens(s.tokenIn, s.tokenOut);
        payer = msg.sender;
        if (s.tokenIn == address(0)) {
            IWrappedYin(WYIN).deposit{value: msg.value}();
            payer = address(this);
        } else if (msg.value != 0) {
            revert WrongAmount();
        }
        receiver = s.tokenOut == address(0) ? address(this) : s.to;
    }

    function _check(Swap calldata s, bytes memory path) private pure {
        (address a, address b) = _tokens(s.tokenIn, s.tokenOut);
        (address from, , ) = path.pool(0);
        (, , address to) = path.pool(path.pools() - 1);
        if (from != a || to != b) revert WrongTokens();
    }

    function _pay(address token, address payer, address to, uint256 amount) private {
        _store(SPENT, _load(SPENT) + amount);
        if (payer == address(this)) sendToken(token, to, amount);
        else takeToken(token, payer, to, amount);
    }

    /// @dev From the first pool to the last. Symmetrical pools get their tokens
    /// before they are asked, and the others when they ask.
    function _swapIn(bytes memory path, uint256 amount, address payer, address receiver) private {
        uint256 count = path.pools();
        for (uint256 i = 0; i < count; i++) {
            (address a, uint24 fee, address b) = path.pool(i);
            address to = i + 1 == count ? receiver : _entrance(path, i + 1);
            if (fee == 0) {
                (address pool, uint256 reserveA, uint256 reserveB) = symmetricalPool(a, b);
                if (i == 0) _pay(a, payer, pool, amount);
                // Some tokens keep a part of what is sent.
                amount = symmetricalOut(IERC20(a).balanceOf(pool) - reserveA, reserveA, reserveB);
                ISymmetricalPool(pool).swap(a < b ? 0 : amount, a < b ? amount : 0, to, "");
            } else {
                Due memory due = Due(a, b, fee, i == 0 ? payer : address(this), "");
                (uint256 paid, uint256 got) = _asymmetrical(due, to, _signed(amount));
                if (paid != amount) revert NoLiquidity();
                amount = got;
            }
        }
    }

    /// @dev Where the tokens for a pool have to be when its turn comes.
    function _entrance(bytes memory path, uint256 i) private view returns (address pool) {
        (address a, uint24 fee, address b) = path.pool(i);
        if (fee != 0) return address(this);
        (pool, , ) = symmetricalPool(a, b);
    }

    /// @dev From the last pool to the first: each one says what the one before has
    /// to make.
    function _swapOut(bytes memory path, uint256 amount, address payer, address receiver) private {
        uint256 last = path.pools() - 1;
        (address a, uint24 fee, address b) = path.pool(last);
        if (fee == 0) {
            (address pool, uint256 reserveA, uint256 reserveB) = symmetricalPool(a, b);
            if (amount >= reserveB) revert NoLiquidity();
            uint256 cost = symmetricalIn(amount, reserveA, reserveB);
            if (last == 0) _pay(a, payer, pool, cost);
            else _swapOut(path.before(), cost, payer, pool);
            ISymmetricalPool(pool).swap(a < b ? 0 : amount, a < b ? amount : 0, receiver, "");
        } else {
            Due memory due = Due(a, b, fee, payer, last == 0 ? bytes("") : path.before());
            (, uint256 got) = _asymmetrical(due, receiver, -_signed(amount));
            if (got != amount) revert NoLiquidity();
        }
    }

    function _asymmetrical(Due memory due, address to, int256 amount) private returns (uint256 paid, uint256 got) {
        bool up = due.tokenIn > due.tokenOut;
        address pool = asymmetricalPool(due.tokenIn, due.tokenOut, due.fee);
        (int256 d0, int256 d1) = IAsymmetricalPool(pool).swap(to, !up, amount, up ? HIGHEST : LOWEST, abi.encode(due));
        (paid, got) = up ? (uint256(d1), uint256(-d0)) : (uint256(d0), uint256(-d1));
    }

    function _signed(uint256 amount) private pure returns (int256) {
        if (amount == 0 || amount > uint256(type(int256).max)) revert WrongAmount();
        return int256(amount);
    }

    function _load(uint256 slot) private view returns (uint256 v) {
        assembly ("memory-safe") {
            v := tload(slot)
        }
    }

    function _store(uint256 slot, uint256 v) private {
        assembly ("memory-safe") {
            tstore(slot, v)
        }
    }
}
