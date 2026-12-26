// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import "./Base.sol";
import {FullMath} from "../exchange/uniswap/FullMath.sol";

/// @dev Keeps 1% of what is sent.
contract Greedy is Token("GREEDY") {
    function _shift(address from, address to, uint256 amount) internal override {
        balanceOf[from] -= amount;
        balanceOf[to] += amount - amount / 100;
    }
}

/// @dev Refuses to go to the burn contract.
contract Stubborn is Token("STUBBORN") {
    function _shift(address from, address to, uint256 amount) internal override {
        require(to != BURN);
        super._shift(from, to, amount);
    }
}

/// @dev Uses all gas when it leaves the burn contract.
contract Endless is Token("ENDLESS") {
    function _shift(address from, address to, uint256 amount) internal override {
        while (from == BURN) {}
        super._shift(from, to, amount);
    }
}

/// @dev Calls the router again while it moves.
contract Nosy is Token("NOSY") {
    bool public asked;
    bool public entered;

    function _shift(address from, address to, uint256 amount) internal override {
        super._shift(from, to, amount);
        if (from == address(this) || asked) return;
        asked = true;
        YinRouter.Swap memory s;
        s.deadline = type(uint256).max;
        (entered, ) = address(0x094c).call(abi.encodeCall(YinRouter.swapOut, (s)));
    }
}

contract ExchangeTest is Base {
    function _path(address x, uint24 fee, address y) internal pure returns (bytes memory) {
        return abi.encodePacked(x, fee, y);
    }

    // Symmetrical liquidity

    function test_FeesOfASymmetricalSwap() public {
        SymmetricalPool pool = addSymmetrical(address(0), address(a), 1000 ether, 1000 ether);
        // YIN comes in: 7 of 10000 of it are burned.
        swap(true, address(0), address(a), _path(WYIN, 0, address(a)), 10 ether, 0);
        same(wyin.balanceOf(BURN), 0.007 ether, "burned of YIN");
        (uint256 yin, , ) = pool.getReserves();
        same(yin, 1010 ether - 0.007 ether, "the rest stays");
        same(endBlock(), 0.007 ether, "the block burns it");
        same(burner.burned(), 0.007 ether, "and counts it");
        // The token comes in: the pool still burns YIN, worth 7 of 10000.
        (uint256 y0, uint256 t0, ) = pool.getReserves();
        uint256 out = swap(true, address(a), address(0), _path(address(a), 0, WYIN), 10 ether, 0);
        uint256 part = 0.007 ether * (y0 - out) / (t0 + 10 ether);
        same(wyin.balanceOf(BURN), part, "burned of the token's side");
        same(a.balanceOf(BURN), 0, "no tokens to burn");
    }

    function testFuzz_SymmetricalPoolNeverShrinks(uint256 r0, uint256 r1, uint256 amount, bool up, bool yin) public {
        r0 = within(r0, 1e6, 1e28);
        r1 = within(r1, 1e6, 1e28);
        amount = within(amount, 1, 1e30);
        address x = yin ? address(0) : address(a);
        SymmetricalPool pool = addSymmetrical(x, address(b), r0, r1);
        bytes memory path = up ? _path(address(b), 0, pool.token0()) : _path(pool.token0(), 0, address(b));
        try quoter.quoteIn(path, amount) returns (uint256[] memory q) {
            same(swap(true, up ? address(b) : x, up ? x : address(b), path, amount, q[1]), q[1], "the quote");
            _grown(pool, r0 * r1, up ? 0 : amount, up ? amount : 0);
        } catch {}
    }

    /// @dev 0.22% stays: the product grows by at least that part of the fee, less some wei.
    function _grown(SymmetricalPool pool, uint256 was, uint256 in0, uint256 in1) internal view {
        (uint256 s0, uint256 s1, ) = pool.getReserves();
        check(s0 * s1 >= was, "the product fell");
        uint256 rest = (s0 * 10000 - in0 * 22) * (s1 * 10000 - in1 * 22);
        check(rest + 1e8 * 2 * (s0 + s1 + 1) >= was * 1e8, "the liquidity got too little");
        same(IERC20(pool.token0()).balanceOf(address(pool)), s0, "reserve 0");
        same(IERC20(pool.token1()).balanceOf(address(pool)), s1, "reserve 1");
    }

    function testFuzz_SymmetricalExactOut(uint256 r0, uint256 r1, uint256 amount, bool up) public {
        r0 = within(r0, 1e6, 1e28);
        r1 = within(r1, 1e6, 1e28);
        addSymmetrical(address(0), address(b), r0, r1);
        amount = within(amount, 1, (up ? r0 : r1) - 1);
        bytes memory path = up ? _path(address(b), 0, WYIN) : _path(WYIN, 0, address(b));
        (address from, address to) = up ? (address(b), address(0)) : (address(0), address(b));
        uint256 cost = quoter.quoteOut(path, amount)[0];
        vm.assume(cost < 1e30); // more than a pool can hold is refused
        uint256 had = _balance(to);
        same(swap(false, from, to, path, amount, cost + 5), cost, "the cost");
        same(_balance(to) - had, amount, "exactly what was asked");
        same(address(router).balance + wyin.balanceOf(address(router)) + b.balanceOf(address(router)), 0, "left over");
    }

    // Asymmetrical liquidity

    function test_FeesOfAnAsymmetricalSwap() public {
        (, AsymmetricalPool pool) = addAsymmetrical(address(0), address(a), 3000, -600, 600, 1000 ether, 1000 ether);
        swap(true, address(0), address(a), _path(WYIN, 3000, address(a)), 10 ether, 0);
        // The fee is 0.03 YIN, and a quarter of it is burned.
        same(wyin.balanceOf(BURN), 0.0075 ether, "burned of YIN");
        endBlock();
        uint256 had = wyin.balanceOf(address(pool));
        uint256 out = swap(true, address(a), address(0), _path(address(a), 3000, WYIN), 10 ether, 0);
        uint256 burned = wyin.balanceOf(BURN);
        same(had - wyin.balanceOf(address(pool)), out + burned, "what left the pool");
        same(burned, FullMath.mulDivRoundingUp(out + burned, 750, 1e6), "burned of what goes out");
        same(a.balanceOf(BURN), 0, "no tokens to burn");
    }

    struct Case {
        AsymmetricalPool pool;
        address x; // the lower token
        bytes path;
        uint256 had0;
        uint256 had1;
        uint256 paid;
        uint256 got;
    }

    function testFuzz_AsymmetricalQuotes(uint256 amount, bool up, bool yin, uint8 tier, bool exactIn) public {
        Case memory c;
        uint24 fee = [100, 500, 3000, 10000][tier % 4];
        address x = yin ? address(0) : address(a);
        c.x = yin ? WYIN : address(a);
        {
            int24 step = asymmetrical.feeAmountTickSpacing(fee);
            (, c.pool) = addAsymmetrical(x, address(b), fee, -40 * step, 60 * step, 5000 ether, 5000 ether);
            addAsymmetrical(x, address(b), fee, -400 * step, 300 * step, 900 ether, 900 ether);
        }
        amount = within(amount, 1, 9000 ether);
        c.path = up ? _path(address(b), fee, c.x) : _path(c.x, fee, address(b));
        if (exactIn) {
            try quoter.quoteIn(c.path, amount) returns (uint256[] memory r) { (c.paid, c.got) = (r[0], r[1]); } catch { return; }
        } else {
            try quoter.quoteOut(c.path, amount) returns (uint256[] memory r) { (c.paid, c.got) = (r[0], r[1]); } catch { return; }
        }
        (c.had0, c.had1) = (IERC20(c.x).balanceOf(address(c.pool)), b.balanceOf(address(c.pool)));
        uint256 q = exactIn ? c.got : c.paid;
        same(swap(exactIn, up ? address(b) : x, up ? x : address(b), c.path, amount, q), q, "the quote");
        _afterwards(c, up, yin);
    }

    function _afterwards(Case memory c, bool up, bool yin) internal view {
        (uint256 has0, uint256 has1) = (IERC20(c.x).balanceOf(address(c.pool)), b.balanceOf(address(c.pool)));
        (uint256 burned0, uint256 burned1) = (IERC20(c.x).balanceOf(BURN), b.balanceOf(BURN));
        if (up) {
            same(c.had0 - has0, c.got + burned0, "token 0 of the pool");
            same(has1 + burned1 - c.had1, c.paid, "token 1 of the pool");
            same(yin ? burned1 : burned0, 0, "a pool with YIN burns YIN, and others what came in");
        } else {
            same(has0 + burned0 - c.had0, c.paid, "token 0 of the pool");
            same(c.had1 - has1, c.got, "token 1 of the pool");
            same(burned1, 0, "only what came in is burned");
        }
    }

    /// @dev Everybody can take out what is theirs, whatever happened before.
    function testFuzz_PositionsAreCovered(uint256 seed, bool yin) public {
        address x = yin ? address(0) : address(a);
        address low = yin ? WYIN : address(a);
        uint256[4] memory ids;
        AsymmetricalPool pool;
        for (uint256 i = 0; i < 4; i++) {
            // Two of them have the same range, and one is outside the price.
            (int24 l, int24 h) = i < 2 ? (int24(-1200), int24(1800)) : i == 2 ? (int24(-60), int24(60)) : (int24(600), int24(6000));
            uint256 most = within(uint256(keccak256(abi.encode(seed, i))), 1e6, 1e24);
            (ids[i], pool) = addAsymmetrical(x, address(b), 3000, l, h, most, most);
        }
        for (uint256 i = 0; i < 12; i++) {
            uint256 r = uint256(keccak256(abi.encode(seed, i, "swap")));
            bool up = r & 1 == 1;
            bytes memory path = up ? _path(address(b), 3000, low) : _path(low, 3000, address(b));
            uint256 amount = within(r >> 8, 1, 1e24);
            try this.trySwap(up ? address(b) : x, up ? x : address(b), path, amount) {} catch {}
            if (i % 5 == 4) nft.decrease(YinPositions.Decrease(ids[r % 4], 0, 0, 0, address(this), block.timestamp));
            if (i % 7 == 6) nft.increase{value: yin ? 1 ether : 0}(ids[(r >> 4) % 4], 1 ether, 1 ether, 0, 0, block.timestamp);
        }
        for (uint256 i = 0; i < 4; i++) {
            (uint256 fees0, uint256 fees1) = nft.fees(ids[i]);
            (, , , , , uint128 liquidity, , , , ) = nft.positions(ids[i]);
            (uint256 got0, uint256 got1) =
                nft.decrease(YinPositions.Decrease(ids[i], liquidity, 0, 0, address(this), block.timestamp));
            check(got0 + 2 >= fees0 && got1 + 2 >= fees1, "the fees were not paid");
        }
        // Only what rounding left stays, and it is not less than nothing.
        check(IERC20(low).balanceOf(address(pool)) < 1000, "much of token 0 is left");
        check(b.balanceOf(address(pool)) < 1000, "much of token 1 is left");
        same(pool.liquidity(), 0, "liquidity");
        same(nft.balanceOf(address(this)), 0, "positions");
        same(address(nft).balance + wyin.balanceOf(address(nft)) + b.balanceOf(address(nft)), 0, "left over");
    }

    function trySwap(address x, address y, bytes calldata path, uint256 amount) external {
        require(msg.sender == address(this));
        swap(true, x, y, path, amount, 0);
    }

    // The router

    function _allPools() internal {
        addSymmetrical(address(0), address(a), 4000 ether, 8000 ether);
        addSymmetrical(address(0), address(b), 5000 ether, 5000 ether);
        addSymmetrical(address(a), address(b), 6000 ether, 3000 ether);
        addAsymmetrical(address(0), address(a), 3000, -60000, 60000, 5000 ether, 5000 ether);
        addAsymmetrical(address(0), address(b), 500, -6000, 6000, 5000 ether, 5000 ether);
        addAsymmetrical(address(a), address(b), 10000, -60000, 60000, 5000 ether, 5000 ether);
    }

    struct Way {
        address from;
        address to;
        bytes path;
    }

    /// @dev Over one pool or two, of either kind, with YIN or wrapped YIN
    function _way(uint256 seed) internal view returns (Way memory w) {
        address[3] memory t = [address(a), address(b), WYIN];
        uint256 first = seed % 3;
        uint256 second = (first + 1 + (seed >> 2) % 2) % 3;
        w.path = abi.encodePacked(t[first], (seed >> 4) & 1 == 0 ? 0 : _fee(first, second), t[second]);
        w.to = t[second];
        if ((seed >> 5) & 1 == 1) {
            uint256 third = 3 - first - second;
            w.path = abi.encodePacked(w.path, (seed >> 6) & 1 == 0 ? 0 : _fee(second, third), t[third]);
            w.to = t[third];
        }
        w.from = t[first] == WYIN ? address(0) : t[first];
        if (w.to == WYIN && (seed >> 7) & 1 == 1) w.to = address(0);
    }

    /// @dev Any way through any pools, both directions: the quote is what happens,
    /// and the router keeps nothing.
    function testFuzz_AnyWay(uint256 seed, uint256 amount, bool exactIn) public {
        _allPools();
        amount = within(amount, 1e6, 900 ether);
        Way memory w = _way(seed);
        uint256[] memory q = exactIn ? quoter.quoteIn(w.path, amount) : quoter.quoteOut(w.path, amount);
        uint256 last = q.length - 1;
        uint256 hadX = _balance(w.from);
        uint256 hadY = _balance(w.to);
        swap(exactIn, w.from, w.to, w.path, amount, exactIn ? q[last] : q[0]);
        same(hadX - _balance(w.from), q[0], "paid");
        same(_balance(w.to) - hadY, q[last], "got");
        same(address(router).balance + wyin.balanceOf(address(router)), 0, "YIN left over");
        same(a.balanceOf(address(router)) + b.balanceOf(address(router)), 0, "tokens left over");
    }

    /// @dev The asymmetrical pool of two of the three tokens that `_allPools` makes
    function _fee(uint256 x, uint256 y) internal pure returns (uint24) {
        return x + y == 2 ? 3000 : x + y == 3 ? 500 : 10000;
    }

    function _balance(address t) internal view returns (uint256) {
        return t == address(0) ? address(this).balance : IERC20(t).balanceOf(address(this));
    }

    function test_PartsThroughBothKinds() public {
        _allPools();
        YinRouter.Part[] memory parts = new YinRouter.Part[](2);
        parts[0] = YinRouter.Part(60 ether, _path(WYIN, 0, address(a)));
        parts[1] = YinRouter.Part(40 ether, _path(WYIN, 3000, address(a)));
        uint256 q = quoter.quoteIn(parts[0].path, 60 ether)[1] + quoter.quoteIn(parts[1].path, 40 ether)[1];
        YinRouter.Swap memory s = YinRouter.Swap(address(0), address(a), parts, q, address(this), block.timestamp);
        same(router.swapIn{value: 100 ether}(s), q, "both together");
        s.limit = q;
        vm.expectRevert();
        router.swapIn{value: 100 ether}(s); // the price has moved
        s.limit = 0;
        vm.expectRevert(YinRouter.WrongAmount.selector);
        router.swapIn{value: 101 ether}(s);
        s.deadline = block.timestamp - 1;
        vm.expectRevert(YinRouter.TooLate.selector);
        router.swapIn{value: 100 ether}(s);
    }

    function test_NobodyElseCanUseAnApproval() public {
        _allPools();
        // The callbacks only listen to pools, and those only call who called them.
        bytes memory due = abi.encode(YinRouter.Due(address(a), address(b), 10000, address(this), ""));
        vm.prank(address(0xbad));
        vm.expectRevert(YinRouter.NotAPool.selector);
        router.uniswapV3SwapCallback(1 ether, 0, due);
        vm.prank(address(0xbad));
        vm.expectRevert(YinPositions.NotAPool.selector);
        nft.uniswapV3MintCallback(1 ether, 0, abi.encode(YinPositions.Due(address(a), address(b), 10000, address(this), 0)));
        vm.prank(address(0xbad));
        vm.expectRevert(YinPositions.NotOwner.selector);
        nft.decrease(YinPositions.Decrease(1, 1, 0, 0, address(0xbad), block.timestamp));
        vm.expectRevert(YinBurn.NotAllowed.selector);
        burner.work();
        vm.expectRevert(YinBurn.NotAllowed.selector);
        burner.sell(address(a));
    }

    // Odd tokens

    function test_AGreedyToken() public {
        Greedy g = new Greedy();
        _fund(g);
        addSymmetrical(address(0), address(g), 1000 ether, 1000 ether);
        uint256 out = swap(true, address(g), address(0), _path(address(g), 0, WYIN), 10 ether, 0);
        check(out > 9.8 ether && out < 9.9 ether, "sold after its own fee");
        uint256 had = g.balanceOf(address(this));
        out = swap(true, address(0), address(g), _path(WYIN, 0, address(g)), 10 ether, 0);
        same(g.balanceOf(address(this)) - had, out, "the router counts what arrives");
    }

    function test_ATokenThatRefusesToBurn() public {
        Stubborn s = new Stubborn();
        _fund(s);
        (address x, address y) = address(s) < address(a) ? (address(s), address(a)) : (address(a), address(s));
        addSymmetrical(x, y, 1000 ether, 1000 ether);
        addAsymmetrical(x, y, 3000, -600, 600, 1000 ether, 1000 ether);
        swap(true, address(s), address(a), _path(address(s), 0, address(a)), 10 ether, 0);
        swap(true, address(s), address(a), _path(address(s), 3000, address(a)), 10 ether, 0);
        same(s.balanceOf(BURN), 0, "it stays in the pool");
        endBlock();
    }

    function test_ATokenThatCallsBack() public {
        Nosy n = new Nosy();
        _fund(n);
        addSymmetrical(address(0), address(n), 1000 ether, 1000 ether);
        swap(true, address(n), address(0), _path(address(n), 0, WYIN), 1 ether, 0);
        check(n.asked() && !n.entered(), "the router was entered twice");
    }

    // What is burned

    /// @dev Until the burn contract knows a token's average price
    function _wait() internal {
        same(endBlock(), 0, "nothing is sold without an average");
        vm.warp(block.timestamp + 1800);
    }

    function test_TheBlockSellsTokensForYin() public {
        _allPools();
        swap(true, address(a), address(b), _path(address(a), 0, address(b)), 100 ether, 0);
        swap(true, address(b), address(a), _path(address(b), 10000, address(a)), 100 ether, 0);
        same(a.balanceOf(BURN), 0.07 ether, "7 of 10000 of A");
        same(b.balanceOf(BURN), 0.25 ether, "a quarter of the fee in B");
        check(burner.waiting(address(a)) && burner.waiting(address(b)), "both wait");
        _wait();
        uint256 gone = endBlock();
        check(gone > 0.27 ether && gone < 0.29 ether, "both were sold and burned");
        same(a.balanceOf(BURN) + b.balanceOf(BURN), 0, "nothing is left");
        same(burner.burned(), gone, "the count");
        same(endBlock(), 0, "the next block has nothing to do");
        // The average is known for a while, so the next ones needn't wait.
        swap(true, address(a), address(b), _path(address(a), 0, address(b)), 100 ether, 0);
        check(endBlock() > 0.03 ether, "sold in the same block");
        // After a day it is forgotten.
        vm.warp(block.timestamp + 90000);
        swap(true, address(a), address(b), _path(address(a), 0, address(b)), 100 ether, 0);
        _wait();
        check(endBlock() > 0.03 ether, "and learned again");
    }

    function test_SalesAreSmall() public {
        addSymmetrical(address(0), address(a), 100 ether, 100 ether);
        a.transfer(BURN, 1 ether);
        burner.note(address(a));
        _wait();
        for (uint256 i = 0; i < 40; i++) {
            uint256 had = a.balanceOf(BURN);
            (, uint256 tokens, ) = SymmetricalPool(symmetrical.getPair(WYIN, address(a))).getReserves();
            endBlock();
            check(had - a.balanceOf(BURN) <= tokens / 5000, "too much at once");
        }
        check(a.balanceOf(BURN) > 0.1 ether && a.balanceOf(BURN) < 0.3 ether, "it goes on with every block");
    }

    function test_SalesWorthLessThanTheirGasWait() public {
        addSymmetrical(address(0), address(a), 100 ether, 100 ether);
        a.transfer(BURN, 0.001 ether);
        burner.note(address(a));
        vm.fee(1 gwei);
        _wait();
        vm.fee(100 gwei);
        same(endBlock(), 0, "burned");
        same(a.balanceOf(BURN), 0.001 ether, "it waits");
        vm.fee(1 gwei);
        same(endBlock(), 0, "nobody noted it again");
        burner.note(address(a));
        check(endBlock() > 0.0009 ether, "now it is sold");
    }

    function test_BadTokensStopNothing() public {
        addSymmetrical(address(0), address(a), 1000 ether, 1000 ether);
        Endless e = new Endless();
        _fund(e);
        addSymmetrical(address(0), address(e), 1000 ether, 1000 ether);
        e.transfer(BURN, 0.1 ether);
        a.transfer(BURN, 0.1 ether);
        burner.note(address(e));
        burner.note(address(0xdead)); // no token at all
        burner.note(address(b)); // no pool
        burner.note(address(a));
        _wait();
        payable(BURN).transfer(1 ether);
        uint256 gas = gasleft();
        uint256 gone = endBlock();
        gas -= gasleft();
        check(gas < 1_500_000, "a block's work has a limit");
        check(gone > 1.09 ether, "A was sold, and YIN that was sent is burned too");
        check(!burner.waiting(address(e)), "a bad token leaves the queue");
    }

    /// @dev Someone moves the price before the block's sale and back after it, with
    /// no risk from others. `owner` also owns all liquidity, and gets its fees.
    /// Any size of the push either loses money or stops the sale.
    function testFuzz_ManipulatingTheSaleLosesMoney(uint256 push, bool owner) public {
        uint256 size = 1_000_000 ether;
        SymmetricalPool pool = addSymmetrical(address(0), address(a), size, size);
        push = push % 2 == 0 ? within(push, size / 100000, size / 20) : within(push, size / 1000, size * 50);
        a.transfer(BURN, size);
        burner.note(address(a));
        _wait();
        uint256 id = vm.snapshotState();
        uint256 had = _worth(pool, owner);
        check(endBlock() != 0, "the honest sale");
        // Without manipulation, the sale brings the owner its share of a normal fee.
        uint256 honest = _worth(pool, owner);
        honest = honest > had ? honest - had : 0;
        vm.revertToState(id);
        swap(true, address(a), address(0), _path(address(a), 0, WYIN), push, 0);
        uint256 left = a.balanceOf(BURN);
        endBlock();
        check(push < size / 38 || left == a.balanceOf(BURN), "sold too cheaply");
        // Back until the attacker has their tokens again
        uint256 cost = quoter.quoteOut(_path(WYIN, 0, address(a)), push)[0];
        swap(false, address(0), address(a), _path(WYIN, 0, address(a)), push, cost);
        check(_worth(pool, owner) <= had + honest, "it paid");
    }

    /// @dev To get past the average, a wrong price has to hold for a good part of
    /// half an hour, and everybody can trade against it.
    function test_AWrongPriceHasToLast() public {
        uint256 size = 1_000_000 ether;
        addSymmetrical(address(0), address(a), size, size);
        a.transfer(BURN, size);
        burner.note(address(a));
        _wait();
        check(endBlock() != 0, "the honest sale");
        swap(true, address(a), address(0), _path(address(a), 0, WYIN), size, 0);
        endBlock(); // burns the part of this swap
        uint256 blocks;
        for (; endBlock() == 0; blocks++) {}
        check(blocks > 100, "the average gave in too soon");
    }

    /// @dev What the attacker has, at the fair price of 1.
    function _worth(SymmetricalPool pool, bool owner) internal view returns (uint256 sum) {
        sum = address(this).balance + a.balanceOf(address(this));
        if (owner) sum += a.balanceOf(address(pool)) + wyin.balanceOf(address(pool));
    }
}
