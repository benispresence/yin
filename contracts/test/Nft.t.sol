// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import "./Base.sol";
import {YinStake} from "../YinStake.sol";
import {COLLECTION, COLLECTIONS, MARKET, NAMES, PROFILES, STAKES} from "../nft/Nft.sol";
import {Plan, YinCollection, YinCollections} from "../nft/YinCollections.sol";
import {YinMarket} from "../nft/YinMarket.sol";
import {YinNames} from "../nft/YinNames.sol";
import {YinProfiles} from "../nft/YinProfiles.sol";

/// @dev A creator that refuses its part of a sale, or tries to use it.
contract Stubborn {
    bool public greedy;
    uint256 public number;

    function create(Plan calldata plan) external payable returns (address) {
        return YinCollections(COLLECTIONS).create{value: 1 ether}(plan);
    }

    function become(uint256 offer) external {
        (greedy, number) = (true, offer);
    }

    receive() external payable {
        if (!greedy) revert();
        YinMarket(MARKET).takeBack(number);
    }
}

/// @dev Buys, and buys again when it gets something.
contract Again {
    function sell(address nft, uint256 id, uint256 price) external {
        YinCollection(nft).approve(MARKET, id);
        YinMarket(MARKET).list(nft, id, price);
    }

    receive() external payable {
        // The listing is gone by now.
        try YinMarket(MARKET).buy{value: msg.value}(address(0), 1) {
            revert();
        } catch {}
    }
}

contract NftTest is Base {
    YinNames internal constant names = YinNames(NAMES);
    YinCollections internal constant collections = YinCollections(COLLECTIONS);
    YinMarket internal constant market = YinMarket(MARKET);
    YinProfiles internal constant profiles = YinProfiles(PROFILES);
    YinStake internal constant stakes = YinStake(STAKES);
    address internal constant ANN = address(0xa11);
    address internal constant BOB = address(0xb0b);
    address internal constant CAT = address(0xca7);
    uint256 internal constant YEAR = 365 days;

    function setUp() public override {
        super.setUp();
        vm.etch(NAMES, vm.getDeployedCode("YinNames.sol:YinNames"));
        vm.etch(COLLECTIONS, vm.getDeployedCode("YinCollections.sol:YinCollections"));
        vm.etch(COLLECTION, vm.getDeployedCode("YinCollections.sol:YinCollection"));
        vm.etch(MARKET, vm.getDeployedCode("YinMarket.sol:YinMarket"));
        vm.etch(PROFILES, vm.getDeployedCode("YinProfiles.sol:YinProfiles"));
        vm.etch(STAKES, vm.getDeployedCode("YinStake.sol:YinStake"));
        vm.setNonceUnsafe(COLLECTIONS, 1);
        vm.store(NAMES, bytes32(uint256(2)), bytes32(YEAR));
        // The share rate that genesis sets.
        vm.store(STAKES, bytes32(uint256(7)), bytes32(uint256(1e18)));
        for (uint256 i = 0; i < 3; i++) vm.deal(_who(i), 1e27);
    }

    function _who(uint256 i) internal pure returns (address) {
        return [ANN, BOB, CAT][i % 3];
    }

    function _equal(string memory x, string memory y, string memory what) internal pure {
        if (keccak256(bytes(x)) != keccak256(bytes(y))) revert(string.concat(what, ": ", x, " is not ", y));
    }

    /// @dev What the contracts have together with those who take part never
    /// changes: nothing appears, and what burns waits in the burner.
    function _all() internal view returns (uint256 sum) {
        sum = ANN.balance + BOB.balance + CAT.balance + BURN.balance;
        sum += NAMES.balance + COLLECTIONS.balance + MARKET.balance + PROFILES.balance + STAKES.balance;
    }

    // Names

    function _register(address who, string memory label, uint256 time) internal returns (uint256) {
        uint256 price = time * names.priceOf(label);
        vm.prank(who);
        return names.register{value: price}(label, time);
    }

    function test_namesStandForAddresses() public {
        uint256 before = _all();
        uint256 id = _register(ANN, "alice", 2);
        same(BURN.balance, 2 ether, "all of the price burns");
        same(NAMES.balance, 0, "nothing stays");
        check(names.addressOf("alice") == ANN && names.ownerOf(id) == ANN, "stands for its owner");
        _equal(names.nameOf(ANN), "alice.yin", "the first name is chosen");
        check(!names.isFree("alice") && names.isFree("alicf"), "taken");
        vm.expectRevert(YinNames.Taken.selector);
        vm.prank(BOB);
        names.register{value: 1 ether}("alice", 1);

        // Two names, and the chosen one stays until another is chosen.
        uint256 second = _register(ANN, "ann", 1);
        same(BURN.balance, 102 ether, "short names cost more");
        _equal(names.nameOf(ANN), "alice.yin", "still the first");
        vm.prank(ANN);
        names.choose(second);
        _equal(names.nameOf(ANN), "ann.yin", "now the second");
        vm.prank(BOB);
        vm.expectRevert();
        names.choose(second);

        // It can stand for somebody else, who can choose it then.
        vm.prank(ANN);
        names.setTarget(second, BOB);
        _equal(names.nameOf(ANN), "", "stands for somebody else");
        _equal(names.nameOf(BOB), "", "Bob didn't choose it");
        vm.prank(BOB);
        names.choose(second);
        _equal(names.nameOf(BOB), "ann.yin", "Bob did");
        vm.prank(BOB);
        vm.expectRevert();
        names.setTarget(second, BOB);

        // A new owner is also what it stands for.
        vm.prank(ANN);
        names.transferFrom(ANN, CAT, id);
        check(names.addressOf("alice") == CAT && names.ownerOf(id) == CAT, "Cat has it");
        same(names.namesOf(ANN, 0, 10).length, 1, "Ann has one left");
        same(names.namesOf(CAT, 0, 10)[0], id, "Cat's list");
        same(_all(), before, "no coins appear");
        check(bytes(names.tokenURI(id)).length > 300, "has a picture");
    }

    function test_namesEnd() public {
        uint256 start = block.timestamp;
        uint256 id = _register(ANN, "alice", 1);
        uint256 other = _register(ANN, "bob", 1);
        vm.prank(ANN);
        names.approve(CAT, id);
        vm.warp(start + YEAR - 1);
        check(names.addressOf("alice") == ANN, "until the last second");
        vm.warp(start + YEAR);
        check(names.addressOf("alice") == address(0), "over");
        _equal(names.nameOf(ANN), "", "no name");
        check(!names.isFree("alice"), "only the owner can renew");
        vm.prank(ANN);
        vm.expectRevert();
        names.transferFrom(ANN, BOB, id);
        // Anybody can pay for more time, which follows the old one.
        uint256 snapshot = vm.snapshotState();
        vm.prank(BOB);
        names.renew{value: 3 ether}(id, 3);
        (, address owner, , , uint256 until) = names.nameInfo(id);
        check(owner == ANN && until == start + 4 * YEAR && names.addressOf("alice") == ANN, "renewed");
        vm.revertToState(snapshot);

        vm.warp(start + YEAR + YEAR / 12);
        check(names.isFree("alice"), "free");
        vm.prank(ANN);
        vm.expectRevert();
        names.renew{value: 1 ether}(id, 1);
        same(_register(BOB, "alice", 1), id, "the same number");
        check(names.addressOf("alice") == BOB && names.getApproved(id) == address(0), "it is Bob's, and only Bob's");
        uint256[] memory left = names.namesOf(ANN, 0, 10);
        check(left.length == 1 && left[0] == other, "gone from Ann's list");
        vm.prank(CAT);
        vm.expectRevert();
        names.transferFrom(BOB, CAT, id);
    }

    function test_badNames() public {
        string[13] memory bad = [
            "", "ab", "Alice", "al ice", "-alice", "alice-", "al--ice", unicode"älice", "alice.", "a\"b", "al_ice", "al/ice",
            "abcdefghijklmnopqrstuvwxyz123456"
        ];
        for (uint256 i = 0; i < bad.length; i++) {
            uint256 price = names.priceOf(bad[i]);
            vm.expectRevert();
            names.register{value: price}(bad[i], 1);
        }
        names.register{value: 1 ether}("abcdefghijklmnopqrstuvwxyz12345", 1);
        names.register{value: 100 ether}("0-0", 1);
        vm.expectRevert();
        names.register{value: 11 ether}("alice", 11);
        vm.expectRevert();
        names.register{value: 0}("alice", 0);
        vm.expectRevert();
        names.register{value: 2 ether}("alice", 1);
        uint256 id = names.register{value: 10 ether}("alice", 10);
        for (uint256 i = 0; i < 9; i++) names.renew{value: 10 ether}(id, 10);
        vm.expectRevert();
        names.renew{value: 1 ether}(id, 1);
    }

    /// @dev However names change hands, the lists have each of them once, with its owner.
    function testFuzz_nameLists(uint256[24] calldata steps) public {
        string[4] memory labels = ["one", "two", "three", "four"];
        for (uint256 i = 0; i < steps.length; i++) {
            uint256 s = steps[i];
            string memory label = labels[s % 4];
            address who = _who((s >> 8) % 3);
            uint256 id = names.idOf(keccak256(bytes(label)));
            if (names.isFree(label)) {
                _register(who, label, 1);
            } else if ((s >> 16) % 3 == 0) {
                vm.warp(block.timestamp + YEAR / 2);
            } else {
                (, address owner, , , uint256 until) = names.nameInfo(id);
                if (block.timestamp < until) {
                    vm.prank(owner);
                    names.transferFrom(owner, who, id);
                }
            }
            uint256 total;
            for (uint256 w = 0; w < 3; w++) {
                uint256[] memory list = names.namesOf(_who(w), 0, 10);
                same(list.length, names.balanceOf(_who(w)), "balance");
                total += list.length;
                for (uint256 k = 0; k < list.length; k++) {
                    (, address owner, , , ) = names.nameInfo(list[k]);
                    check(owner == _who(w), "listed at its owner");
                    for (uint256 j = 0; j < k; j++) check(list[j] != list[k], "listed once");
                }
            }
            same(total, names.count(), "all are listed");
        }
    }

    // Collections

    function _plan(uint256 supply, uint256 price, uint256 royalty) internal pure returns (Plan memory) {
        return Plan("Bored Stones", "STONE", "Stones that yawn.", keccak256("folder"), supply, price, royalty, true, false);
    }

    function _create(address who, Plan memory p) internal returns (YinCollection) {
        vm.prank(who);
        return YinCollection(collections.create{value: 1 ether}(p));
    }

    function test_collections() public {
        uint256 before = _all();
        YinCollection c = _create(ANN, _plan(10_000, 5 ether, 500));
        check(collections.numberOf(address(c)) == 1 && collections.collections(0) == address(c), "listed");
        check(c.owner() == ANN && c.supply() == 10_000 && c.totalSupply() == 0 && c.open(), "as planned");
        same(BURN.balance, 1 ether, "the price burns");
        uint256 ann = ANN.balance;
        vm.prank(BOB);
        c.buy{value: 5 ether}(7);
        check(c.ownerOf(7) == BOB && c.balanceOf(BOB) == 1 && c.totalSupply() == 1, "Bob has it");
        same(ANN.balance - ann, 4.95 ether, "the creator gets the rest");
        same(BURN.balance, 1.05 ether, "a hundredth burns");
        vm.prank(CAT);
        vm.expectRevert();
        c.buy{value: 5 ether}(7);
        vm.prank(CAT);
        vm.expectRevert();
        c.buy{value: 4 ether}(8);
        vm.prank(CAT);
        vm.expectRevert();
        c.buy{value: 5 ether}(10_001);
        vm.prank(CAT);
        vm.expectRevert();
        c.buy{value: 5 ether}(0);

        uint256[] memory ids = new uint256[](2);
        (ids[0], ids[1]) = (1, 10_000);
        vm.prank(BOB);
        vm.expectRevert();
        c.give(BOB, ids);
        vm.prank(ANN);
        c.give(CAT, ids);
        check(c.balanceOf(CAT) == 2 && c.ownerOf(10_000) == CAT, "given");
        ids[1] = 7;
        vm.prank(ANN);
        vm.expectRevert();
        c.give(CAT, ids);

        vm.prank(BOB);
        vm.expectRevert();
        c.setSale(0, true);
        vm.prank(ANN);
        c.setSale(1 ether, false);
        vm.prank(CAT);
        vm.expectRevert();
        c.buy{value: 1 ether}(8);
        same(_all(), before, "no coins appear");
        _equal(
            c.imageOf(7),
            "ipfs://bafybeig7rwlptzf62pm27jo47rlbafcjpsns2obyy4heeaipzm4wy3m4xm/7.jpg",
            "path"
        );
    }

    function test_creatorsKeepSmallCollections() public {
        Plan memory p = _plan(100, 0, 0);
        (p.keep, p.open) = (true, false);
        YinCollection c = _create(ANN, p);
        check(c.balanceOf(ANN) == 100 && c.ownerOf(100) == ANN && c.sold() == 100, "all are Ann's");
        p.supply = 101;
        vm.expectRevert();
        collections.create{value: 1 ether}(p);
    }

    function test_badCollections() public {
        Plan[8] memory bad;
        for (uint256 i = 0; i < bad.length; i++) bad[i] = _plan(5, 1, 0);
        bad[0].supply = 0;
        bad[1].supply = 10_001;
        bad[2].royalty = 1001;
        bad[3].folder = 0;
        bad[4].name = "";
        bad[5].name = 'say "hi"';
        bad[6].about = "one\ntwo";
        bad[7].price = 1 << 96;
        for (uint256 i = 0; i < bad.length; i++) {
            vm.expectRevert();
            collections.create{value: 1 ether}(bad[i]);
        }
        Plan memory good = _plan(5, 1, 0);
        vm.expectRevert();
        collections.create{value: 2 ether}(good);
        YinCollection c = _create(ANN, good);
        // Nobody can begin it again, nor the code that all collections run.
        vm.expectRevert();
        c.begin(BOB, good);
        vm.expectRevert();
        YinCollection(COLLECTION).begin(BOB, good);
    }

    // The market

    function _list(address who, address at, uint256 id, uint256 price) internal {
        vm.startPrank(who);
        YinCollection(at).approve(MARKET, id);
        market.list(at, id, price);
        vm.stopPrank();
    }

    /// @dev Bob's picture 7 of a collection by Ann, who gets 5% of each sale.
    function _picture() internal returns (address at) {
        at = address(_create(ANN, _plan(100, 0, 500)));
        vm.prank(BOB);
        YinCollection(at).buy(7);
        vm.deal(BURN, 0);
    }

    function test_listAndBuy() public {
        address at = _picture();
        vm.prank(BOB);
        vm.expectRevert(YinMarket.NotApproved.selector);
        market.list(at, 7, 100 ether);
        vm.prank(CAT);
        vm.expectRevert();
        market.list(at, 7, 100 ether);
        _list(BOB, at, 7, 100 ether);
        _list(BOB, at, 7, 200 ether);
        same(market.listingCount(), 1, "a new price, not a new listing");
        vm.prank(CAT);
        vm.expectRevert();
        market.buy{value: 100 ether}(at, 7);
        vm.prank(BOB);
        vm.expectRevert();
        market.buy{value: 200 ether}(at, 7);
        vm.prank(CAT);
        vm.expectRevert();
        market.unlist(at, 7);

        uint256 before = _all();
        (uint256 ann, uint256 bob) = (ANN.balance, BOB.balance);
        vm.prank(CAT);
        market.buy{value: 200 ether}(at, 7);
        check(YinCollection(at).ownerOf(7) == CAT, "Cat has it");
        same(ANN.balance - ann, 10 ether, "the creator's part");
        same(BOB.balance - bob, 188 ether, "the seller's part");
        same(BURN.balance, 2 ether, "the burned part");
        same(_all(), before, "no coins appear");
        same(MARKET.balance, 0, "nothing stays");
        (uint64 sales, uint128 volume) = market.totals(at);
        check(sales == 1 && volume == 200 ether && market.listingCount() == 0, "counted");
        vm.prank(BOB);
        vm.expectRevert();
        market.buy{value: 200 ether}(at, 7);
    }

    function test_oldListings() public {
        address at = _picture();
        _list(BOB, at, 7, 1 ether);
        vm.prank(BOB);
        YinCollection(at).transferFrom(BOB, CAT, 7);
        vm.prank(ANN);
        vm.expectRevert();
        market.buy{value: 1 ether}(at, 7);
        // Not even when it comes back.
        vm.prank(CAT);
        YinCollection(at).transferFrom(CAT, BOB, 7);
        vm.prank(ANN);
        vm.expectRevert();
        market.buy{value: 1 ether}(at, 7);
        vm.prank(BOB);
        YinCollection(at).transferFrom(BOB, CAT, 7);
        // Nor with an approval for all, which doesn't end when an NFT moves.
        uint256 snapshot = vm.snapshotState();
        vm.prank(BOB);
        YinCollection(at).setApprovalForAll(MARKET, true);
        vm.prank(CAT);
        YinCollection(at).transferFrom(CAT, BOB, 7);
        vm.prank(ANN);
        vm.expectRevert(YinMarket.NotApproved.selector);
        market.buy{value: 1 ether}(at, 7);
        vm.prank(BOB);
        vm.expectRevert(YinMarket.NotApproved.selector);
        market.list(at, 7, 2 ether);
        vm.revertToState(snapshot);
        // Its new owner lists it anew, or anybody takes the old one off.
        snapshot = vm.snapshotState();
        _list(CAT, at, 7, 3 ether);
        vm.prank(ANN);
        market.buy{value: 3 ether}(at, 7);
        check(YinCollection(at).ownerOf(7) == ANN, "sold by Cat");
        vm.revertToState(snapshot);
        market.unlist(at, 7);
        same(market.listingCount(), 0, "gone");
    }

    function test_offers() public {
        address at = _picture();
        uint256 before = _all();
        uint256 end = block.timestamp + 30 days;
        vm.prank(CAT);
        uint256 low = market.offer{value: 5 ether}(at, 7, end);
        vm.prank(ANN);
        uint256 high = market.offer{value: 9 ether}(at, 7, end);
        vm.prank(BOB);
        vm.expectRevert();
        market.offer{value: 9 ether}(at, 7, end);
        vm.prank(CAT);
        vm.expectRevert();
        market.offer{value: 9 ether}(at, 8, end); // nobody has it
        vm.prank(ANN);
        vm.expectRevert();
        market.takeBack(low);
        vm.prank(ANN);
        vm.expectRevert();
        market.accept(low);
        _list(BOB, at, 7, 50 ether);
        vm.prank(ANN);
        market.takeBack(high);
        vm.prank(ANN);
        vm.expectRevert();
        market.takeBack(high);
        vm.prank(BOB);
        market.accept(low);
        check(YinCollection(at).ownerOf(7) == CAT && market.listingCount() == 0, "sold, and off the market");
        same(MARKET.balance, 0, "nothing stays");
        same(_all(), before, "no coins appear");
        same(market.offersOn(at, 7).length + market.offersBy(CAT).length + market.offersBy(ANN).length, 0, "no offers left");
    }

    function test_offersEnd() public {
        address at = _picture();
        uint256 end = block.timestamp + 1 days;
        vm.prank(CAT);
        uint256 id = market.offer{value: 5 ether}(at, 7, end);
        vm.prank(BOB);
        YinCollection(at).approve(MARKET, 7);
        vm.warp(end + 1);
        vm.prank(BOB);
        vm.expectRevert(YinMarket.Over.selector);
        market.accept(id);
        uint256 cat = CAT.balance;
        vm.prank(CAT);
        market.takeBack(id);
        same(CAT.balance - cat, 5 ether, "back");
        vm.prank(CAT);
        vm.expectRevert();
        market.offer{value: 5 ether}(at, 7, block.timestamp);
    }

    function test_namesAndStakesTradeToo() public {
        uint256 name = _register(ANN, "alice", 1);
        vm.prank(ANN);
        uint256 stake = stakes.stakeStart{value: 1000 ether}(5555);
        _list(ANN, NAMES, name, 10 ether);
        _list(ANN, STAKES, stake, 900 ether);
        uint256 ann = ANN.balance;
        vm.startPrank(BOB);
        market.buy{value: 10 ether}(NAMES, name);
        market.buy{value: 900 ether}(STAKES, stake);
        vm.stopPrank();
        same(ANN.balance - ann, 910 ether * 99 / 100, "no creator to pay");
        check(names.addressOf("alice") == BOB && stakes.ownerOf(stake) == BOB, "Bob has both");
        // Nothing else can be sold here, such as liquidity, whose owner can empty it.
        (uint256 id, ) = addAsymmetrical(address(0), address(a), 3000, -600, 600, 1 ether, 1 ether);
        nft.approve(MARKET, id);
        vm.expectRevert();
        market.list(address(nft), id, 1 ether);
        vm.expectRevert();
        market.offer{value: 1}(address(nft), id, block.timestamp + 1);
    }

    function test_aNameThatEndsCantBeSold() public {
        uint256 id = _register(ANN, "alice", 1);
        _list(ANN, NAMES, id, 10 ether);
        vm.warp(block.timestamp + YEAR);
        vm.prank(BOB);
        vm.expectRevert();
        market.buy{value: 10 ether}(NAMES, id);
        market.unlist(NAMES, id);
    }

    function test_noCreatorCanStopASale() public {
        Stubborn creator = new Stubborn();
        address at = creator.create{value: 1 ether}(_plan(100, 0, 1000));
        vm.prank(BOB);
        YinCollection(at).buy(1);
        _list(BOB, at, 1, 10 ether);
        uint256 burned = BURN.balance;
        uint256 bob = BOB.balance;
        vm.prank(CAT);
        market.buy{value: 10 ether}(at, 1);
        same(BOB.balance - bob, 8.9 ether, "the seller doesn't gain");
        same(BURN.balance - burned, 1.1 ether, "the part burns");
        // Nor get at the YIN of others.
        vm.prank(ANN);
        uint256 id = market.offer{value: 50 ether}(at, 1, block.timestamp + 1 days);
        creator.become(id);
        _list(CAT, at, 1, 10 ether);
        vm.prank(BOB);
        market.buy{value: 10 ether}(at, 1);
        same(MARKET.balance, 50 ether, "the offer is safe");
    }

    function test_aSellerCantSellTwice() public {
        address at = _picture();
        Again seller = new Again();
        vm.prank(BOB);
        YinCollection(at).transferFrom(BOB, address(seller), 7);
        seller.sell(at, 7, 10 ether);
        vm.prank(CAT);
        market.buy{value: 10 ether}(at, 7);
        same(address(seller).balance, 9.4 ether, "paid once");
    }

    /// @dev Whatever happens in whatever order, the market holds exactly the YIN of
    /// the open offers, its lists are right, and no coin appears or gets lost.
    function testFuzz_market(uint256[32] calldata steps) public {
        address at = address(_create(ANN, _plan(3, 1 ether, 700)));
        uint256 before = _all();
        for (uint256 i = 0; i < steps.length; i++) {
            _step(at, steps[i], _who((steps[i] >> 16) % 3), 1 + (steps[i] >> 8) % 3);
            vm.warp(block.timestamp + 5);
            _checkOffers(at);
            for (uint256 n = 0; n < market.listingCount(); n++) {
                (, , uint256 item, , ) = market.listings(n);
                same(market.placeOf(at, item), n + 1, "the place of a listing");
            }
            same(_all(), before, "no coins appear");
        }
    }

    function _step(address at, uint256 s, address who, uint256 id) internal {
        uint256 amount = 1 + (s >> 32) % 1e24;
        uint256 act = s % 7;
        uint256 open = market.offerCount() == 0 ? 0 : 1 + (s >> 128) % market.offerCount();
        bool sold = _sold(at, id);
        vm.startPrank(who);
        if (!sold) {
            YinCollection(at).buy{value: 1 ether}(id);
        } else if (act < 2) {
            try YinCollection(at).approve(MARKET, id) {
                market.list(at, id, amount);
            } catch {}
        } else if (act == 2 && market.placeOf(at, id) != 0) {
            (, uint96 price, , , ) = market.listings(market.placeOf(at, id) - 1);
            try market.buy{value: price}(at, id) {} catch {}
        } else if (act == 3) {
            try market.offer{value: amount}(at, id, block.timestamp + 1 + (s >> 160) % 40) {} catch {}
        } else if (act == 4) {
            try YinCollection(at).approve(MARKET, id) {} catch {}
            try market.accept(open) {} catch {}
        } else if (act == 5) {
            try market.takeBack(open) {} catch {}
        } else {
            try YinCollection(at).transferFrom(who, _who((s >> 200) % 3), id) {} catch {}
        }
        vm.stopPrank();
    }

    function _checkOffers(address at) internal view {
        uint256 waiting;
        uint256 listed;
        for (uint256 n = 1; n <= market.offerCount(); n++) {
            (, uint96 value, uint256 item, address from, , uint24 place, uint32 mine) = market.offers(n);
            if (value == 0) continue;
            waiting += value;
            listed++;
            check(market.offersOn(at, item)[place] == n, "its place at the NFT");
            check(market.offersBy(from)[mine] == n, "its place at its maker");
        }
        same(MARKET.balance, waiting, "the YIN of the offers");
        uint256 all = market.offersBy(ANN).length + market.offersBy(BOB).length + market.offersBy(CAT).length;
        same(all, listed, "all are listed");
    }

    function _sold(address at, uint256 id) internal view returns (bool) {
        try YinCollection(at).ownerOf(id) returns (address) {
            return true;
        } catch {
            return false;
        }
    }

    // Profile pictures

    function test_profiles() public {
        address at = _picture();
        vm.prank(CAT);
        vm.expectRevert();
        profiles.set{value: 0.1 ether}(at, 7);
        vm.prank(BOB);
        vm.expectRevert();
        profiles.set{value: 0.2 ether}(at, 7);
        vm.prank(BOB);
        vm.expectRevert();
        profiles.set{value: 0.1 ether}(NAMES, 7);
        vm.prank(BOB);
        profiles.set{value: 0.1 ether}(at, 7);
        same(BURN.balance, 0.1 ether, "it burns");
        (address c, uint256 id, string memory path) = profiles.pictureOf(BOB);
        check(c == at && id == 7, "Bob's picture");
        _equal(path, YinCollection(at).imageOf(7), "its path");
        vm.prank(BOB);
        YinCollection(at).transferFrom(BOB, CAT, 7);
        (c, id, ) = profiles.pictureOf(BOB);
        check(c == address(0) && id == 0, "given away, so not shown");
        vm.prank(CAT);
        profiles.set{value: 0.1 ether}(at, 7);
        vm.prank(CAT);
        profiles.clear();
        (c, , ) = profiles.pictureOf(CAT);
        check(c == address(0), "cleared");
    }
}
