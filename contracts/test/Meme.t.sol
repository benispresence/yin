// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import "./Base.sol";
import {MemeToken} from "../meme/MemeToken.sol";
import {IMAGES, MEME, YinImages} from "../meme/YinImages.sol";
import {YinMeme} from "../meme/YinMeme.sol";
import {YinNewImages} from "../meme/YinNewImages.sol";

/// @dev Proposes a meme and refuses every payment.
contract Sulky {
    function propose(YinMeme meme) external payable returns (uint256) {
        return meme.propose{value: msg.value}("Sulky", "SULK", "", "", 0);
    }
}

/// @dev Uses its own reward to call the contract again.
contract Greedy {
    uint256 public calls;

    function propose(YinMeme meme) external payable returns (uint256) {
        return meme.propose{value: msg.value}("Greedy", "GREED", "", "", 0);
    }

    receive() external payable {
        calls++;
        YinMeme(MEME).takeBack(1, 1);
    }
}

contract Owned is Token("OWNED") {
    address public owner = msg.sender;
}

contract MemeTest is Base {
    YinMeme internal constant meme = YinMeme(MEME);
    YinImages internal constant images = YinImages(IMAGES);
    address internal constant ANN = address(0xa11);
    address internal constant BOB = address(0xb0b);
    address internal constant CAT = address(0xca7);
    uint256 internal constant HALF = 500_000_000 ether;
    uint256 internal end;

    function setUp() public override {
        super.setUp();
        vm.etch(MEME, vm.getDeployedCode("YinMeme.sol:YinMeme"));
        vm.etch(IMAGES, vm.getDeployedCode("YinImages.sol:YinImages"));
        end = block.timestamp + 14 days;
        vm.store(MEME, bytes32(uint256(0)), bytes32(end));
        vm.store(MEME, bytes32(uint256(1)), bytes32(uint256(14 days)));
        vm.store(MEME, bytes32(uint256(2)), bytes32(uint256(3 days)));
        for (uint256 i = 0; i < 3; i++) vm.deal(_who(i), 1e30);
    }

    function _who(uint256 i) internal pure returns (address) {
        return [ANN, BOB, CAT][i % 3];
    }

    function _propose(address who, uint256 amount) internal returns (uint256) {
        vm.prank(who);
        return meme.propose{value: amount}("Stone", "STONE", "A stone.", "https://example.org", keccak256("stone"));
    }

    function _commit(address who, uint256 id, uint256 amount) internal {
        vm.prank(who);
        meme.commit{value: amount}(id);
    }

    /// @dev What the node does before the first block after a round.
    function _endRound() internal returns (uint256 id, address token, address pool) {
        vm.warp(meme.roundEnd());
        vm.prank(CLIENT);
        return meme.work();
    }

    /// @dev One of the seven slots of a meme.
    function _slot(uint256 id, uint256 n) internal view returns (uint256) {
        return uint256(vm.load(MEME, bytes32(uint256(keccak256(abi.encode(id, 6))) + n)));
    }

    function _total(uint256 id) internal view returns (uint256) {
        return uint128(_slot(id, 1));
    }

    function test_TheMostYinLaunches() public {
        uint256 one = _propose(ANN, 10 ether);
        uint256 two = _propose(BOB, 4 ether);
        same(meme.leader(), one, "the first leads");
        _commit(CAT, two, 16 ether);
        same(meme.leader(), two, "the second leads");
        uint256 before = BOB.balance;
        (uint256 id, address at, address pool) = _endRound();
        same(id, two, "it launched");
        MemeToken token = MemeToken(at);
        check(keccak256(bytes(token.name())) == keccak256("Stone"), "its name");
        // Bob gave a fifth, and gets 1% of all YIN as its creator.
        same(token.balanceOf(BOB), HALF / 5, "Bob's tokens");
        same(token.balanceOf(CAT), HALF / 5 * 4, "Cat's tokens");
        same(token.balanceOf(ANN), 0, "Ann has none");
        same(BOB.balance - before, 0.2 ether, "the reward");
        same(BURN.balance, 0.2 ether, "the fee burns");
        same(token.balanceOf(pool), HALF, "the pool's tokens");
        same(wyin.balanceOf(pool), 19.6 ether, "the pool's YIN");
        check(pool == symmetrical.getPair(WYIN, at), "the exchange knows the pool");
        // Nobody has the liquidity.
        same(SymmetricalPool(pool).balanceOf(address(0)), SymmetricalPool(pool).totalSupply(), "locked");
        same(MEME.balance, 10 ether, "what Ann committed is still there");
        same(meme.roundEnd(), end + 14 days, "the next round");
        same(meme.rounds(), 1, "one is over");
    }

    function test_TheTokensAreJustThere() public {
        uint256 id = _propose(ANN, 3 ether);
        _commit(BOB, id, 1 ether);
        (, address at, ) = _endRound();
        MemeToken token = MemeToken(at);
        vm.prank(ANN);
        token.transfer(BOB, 1 ether);
        same(token.balanceOf(ANN), HALF / 4 * 3 - 1 ether, "Ann sent some");
        same(token.balanceOf(BOB), HALF / 4 + 1 ether, "Bob has more");
        vm.prank(BOB);
        token.transfer(CAT, HALF / 4 + 1 ether);
        same(token.balanceOf(BOB), 0, "Bob sent all");
        // Bob's part doesn't come again.
        vm.prank(CAT);
        token.transfer(BOB, 5);
        same(token.balanceOf(BOB), 5, "Bob got some back");
        vm.expectRevert();
        vm.prank(BOB);
        token.transfer(CAT, 6);
        // They sell on the exchange as any other token.
        vm.prank(ANN);
        token.approve(address(router), type(uint256).max);
        YinRouter.Part[] memory parts = new YinRouter.Part[](1);
        parts[0] = YinRouter.Part(1000 ether, abi.encodePacked(at, uint24(0), WYIN));
        uint256 before = ANN.balance;
        vm.prank(ANN);
        router.swapIn(YinRouter.Swap(at, address(0), parts, 1, ANN, block.timestamp));
        check(ANN.balance > before, "Ann sold some");
    }

    function test_YinStaysInUntilTheRoundEnds() public {
        uint256 one = _propose(ANN, 10 ether);
        uint256 two = _propose(BOB, 5 ether);
        vm.prank(BOB);
        vm.expectRevert(YinMeme.Closed.selector);
        meme.takeBack(two, 1 ether);
        _endRound();
        vm.prank(ANN);
        vm.expectRevert(YinMeme.Launched.selector);
        meme.takeBack(one, 1 ether);
        vm.warp(end + 3 days - 1);
        vm.prank(BOB);
        vm.expectRevert(YinMeme.TooMuch.selector);
        meme.takeBack(two, 5 ether + 1);
        uint256 before = BOB.balance;
        vm.prank(BOB);
        meme.takeBack(two, 2 ether);
        same(BOB.balance - before, 2 ether, "all of it comes back");
        vm.warp(end + 3 days);
        vm.prank(BOB);
        vm.expectRevert(YinMeme.Closed.selector);
        meme.takeBack(two, 1 ether);
        // The rest counts for the next round.
        (uint256 id, , ) = _endRound();
        same(id, two, "it launches with what stayed");
        vm.expectRevert(YinMeme.Launched.selector);
        meme.commit{value: 1}(two);
    }

    function test_NothingLaunchesWithoutYin() public {
        (uint256 id, , ) = _endRound();
        same(id, 0, "no memes");
        id = _propose(ANN, 1 ether);
        vm.prank(ANN);
        meme.takeBack(id, 0.5 ether);
        (uint256 won, , ) = _endRound();
        same(won, 0, "too little YIN");
        vm.prank(ANN);
        meme.takeBack(id, 0.5 ether);
        same(meme.leader(), 0, "none left");
        same(meme.idsOf(ANN).length, 0, "none of Ann's");
        same(MEME.balance, 0, "nothing stays");
        // A chain that stood still has one launch, and then goes on in step.
        _commit(BOB, id, 2 ether);
        vm.warp(end + 100 days);
        vm.startPrank(CLIENT);
        (won, , ) = meme.work();
        same(won, id, "launched");
        same(meme.roundEnd(), end + 112 days, "in step");
        (won, , ) = meme.work();
        same(won, 0, "only once");
        vm.stopPrank();
        vm.expectRevert(YinMeme.NotAllowed.selector);
        meme.work();
        vm.expectRevert(YinMeme.NotAllowed.selector);
        meme.launch(id);
    }

    function test_TheFirstBlockCanBeginTheRounds() public {
        vm.store(MEME, 0, 0);
        vm.prank(CLIENT);
        meme.work();
        same(meme.roundEnd(), block.timestamp + 14 days, "from now on");
        same(meme.rounds(), 0, "none is over");
    }

    /// Whoever makes the pool before the launch can only give YIN away.
    function test_APoolThatIsThereAlready(uint96 gift) public {
        uint256 id = _propose(ANN, 10 ether);
        address at = address(uint160(_slot(id, 6)));
        SymmetricalPool pool = SymmetricalPool(symmetrical.createPair(at, WYIN));
        wyin.deposit{value: gift}();
        wyin.transfer(address(pool), gift);
        // The pool can't count anything as long as its token doesn't exist.
        vm.expectRevert();
        pool.sync();
        vm.expectRevert();
        pool.mint(address(this));
        vm.expectRevert();
        pool.skim(address(this));
        (uint256 won, address token, address made) = _endRound();
        same(won, id, "it launches anyway");
        check(token == at && made == address(pool), "the same token and pool");
        (uint256 yin, uint256 tokens, ) = pool.getReserves();
        same(yin, 9.8 ether + uint256(gift), "with the gift");
        same(tokens, HALF, "and all tokens");
        same(pool.balanceOf(address(0)), pool.totalSupply(), "locked");
    }

    function test_CreatorsThatAreContracts() public {
        Sulky sulky = new Sulky();
        uint256 id = sulky.propose{value: 100 ether}(meme);
        (uint256 won, , ) = _endRound();
        same(won, id, "it launches");
        same(BURN.balance, 2 ether, "what it refuses burns");
        Greedy greedy = new Greedy();
        id = greedy.propose{value: 100 ether}(meme);
        (won, , ) = _endRound();
        same(won, id, "it launches too");
        same(greedy.calls(), 0, "its call came to nothing");
        same(MEME.balance, 0, "nothing is left");
    }

    function test_WhatAMemeMayBeCalled() public {
        string memory none = "";
        vm.expectRevert(YinMeme.TooLittle.selector);
        meme.propose{value: 1 ether - 1}("A", "A", none, none, 0);
        vm.expectRevert(YinMeme.BadText.selector);
        meme.propose{value: 1 ether}(none, "A", none, none, 0);
        vm.expectRevert(YinMeme.BadText.selector);
        meme.propose{value: 1 ether}("A", "A-B", none, none, 0);
        vm.expectRevert(YinMeme.BadText.selector);
        meme.propose{value: 1 ether}("A", "ABCDEFGHIJK", none, none, 0);
        vm.expectRevert(YinMeme.BadText.selector);
        meme.propose{value: 1 ether}("A\n", "A", none, none, 0);
        meme.propose{value: 1 ether}(unicode"石 🪨", "ABCDEFGHIJ", none, none, 0);
        vm.expectRevert(YinMeme.NoSuchMeme.selector);
        meme.commit{value: 1}(2);
        vm.expectRevert(YinMeme.TooLittle.selector);
        meme.commit(1);
    }

    /// Many people, memes and rounds: the coins add up, and the best one always leads.
    function test_AnythingCanHappen(uint256 seed) public {
        uint256[4][10] memory mine; // by meme and person
        uint256 next = 1;
        uint256 left; // of coins that belong to nobody any more
        for (uint256 step = 0; step < 60; step++) {
            seed = uint256(keccak256(abi.encode(seed)));
            address who = _who(seed >> 8);
            uint256 p = (seed >> 8) % 3;
            uint256 id = next == 1 ? 0 : 1 + (seed >> 16) % (next - 1);
            uint256 amount = 1 + (seed >> 24) % 5 * 1 ether + (seed >> 40) % 3;
            uint256 kind = seed % 8;
            if (kind == 0 && next < 10) {
                same(_propose(who, amount + 1 ether), next, "the number");
                mine[next++][p] = amount + 1 ether;
            } else if (id == 0 || _round(id) != 0) {
                continue;
            } else if (kind < 4) {
                _commit(who, id, amount);
                mine[id][p] += amount;
            } else if (kind < 7 && block.timestamp < meme.openUntil() && mine[id][p] != 0) {
                if (amount > mine[id][p] || kind == 6) amount = mine[id][p];
                vm.prank(who);
                meme.takeBack(id, amount);
                mine[id][p] -= amount;
            } else if (kind == 7 && (seed >> 60) % 3 == 0) {
                uint256 best = _best(mine, next);
                (uint256 won, address at, ) = _endRound();
                if (best != 0 && _sum(mine[best]) < 1 ether) best = 0;
                same(won, best, "the best one launched");
                if (won != 0) _checkLaunch(MemeToken(at), mine[won]);
            }
            same(meme.leader(), _best(mine, next), "the best one leads");
            uint256 held;
            for (uint256 i = 1; i < next; i++) {
                same(_total(i), _sum(mine[i]), "the sum");
                if (_round(i) == 0) held += _sum(mine[i]);
            }
            same(MEME.balance - left, held, "the coins");
        }
    }

    function _checkLaunch(MemeToken token, uint256[4] memory parts) internal {
        uint256 sum;
        for (uint256 i = 0; i < 3; i++) {
            uint256 has = token.balanceOf(_who(i));
            same(has, parts[i] * HALF / _sum(parts), "a part");
            if (has != 0) {
                vm.prank(_who(i));
                token.transfer(address(1), has);
            }
            sum += has;
        }
        check(sum <= HALF && sum + 3 > HALF, "the parts are the half");
        same(token.balanceOf(address(1)), sum, "all of them moved");
    }

    function _round(uint256 id) internal view returns (uint256) {
        return uint24(_slot(id, 0) >> 200);
    }

    function _sum(uint256[4] memory v) internal pure returns (uint256) {
        return v[0] + v[1] + v[2];
    }

    function _best(uint256[4][10] memory mine, uint256 next) internal view returns (uint256 best) {
        for (uint256 i = 1; i < next; i++) {
            if (_round(i) == 0 && _sum(mine[i]) > (best == 0 ? 0 : _sum(mine[best]))) best = i;
        }
    }

    // The registry of images

    function test_PathsOfImages() public pure {
        // As `ipfs add --cid-version 1` gives them
        string memory path = images.pathOf(sha256("hello world"));
        check(keccak256(bytes(path)) == keccak256("ipfs://bafkreifzjut3te2nhyekklss27nh3k72ysco7y32koao5eei66wof36n5e"), path);
        address who = address(uint160(0x006ac7ea33f8831ea9dcc53393aaa88b25a785dbf0));
        check(uint160(images.created(who, 0)) == 0x00cd234a471b72ba2f1ccf0a70fcaba648a5eecd8d, "nonce 0");
        check(uint160(images.created(who, 1)) == 0x00343c43a37d37dff08ae8c4a11544c718abb4fcf8, "nonce 1");
    }

    function test_NoncesOfCreators(uint64 nonce, address who) public {
        if (nonce == type(uint64).max || nonce == 0) nonce = 300;
        Maker maker = new Maker();
        vm.setNonceUnsafe(address(maker), nonce);
        check(images.created(address(maker), nonce) == address(maker.make()), "the address");
        vm.expectRevert(YinImages.NotAllowed.selector);
        images.created(who, 1 << 64);
    }

    function test_WhoCanSetAnImage() public {
        bytes32 file = keccak256("a");
        vm.prank(ANN);
        Token t = new Token("T");
        // Somebody else pays, and the creator can still replace it, once.
        vm.startPrank(BOB);
        vm.expectRevert(YinImages.WrongPrice.selector);
        images.setAsFirst(address(t), file);
        vm.expectRevert(YinImages.NotAllowed.selector);
        images.setAsCreator(address(t), 0, file);
        images.setAsFirst{value: 1 ether}(address(t), file);
        same(BURN.balance, 1 ether, "the price burns");
        vm.expectRevert(YinImages.NotAllowed.selector);
        images.setAsFirst{value: 1 ether}(address(t), file);
        vm.expectRevert(YinImages.NotAllowed.selector);
        images.setAsFirst{value: 1 ether}(address(0x0949), file);
        vm.expectRevert(YinImages.NotAllowed.selector);
        images.setAsFirst{value: 1 ether}(CAT, file);
        vm.stopPrank();
        uint256 nonce = 0;
        while (images.created(ANN, nonce) != address(t)) nonce++;
        vm.startPrank(ANN);
        images.setAsCreator(address(t), nonce, keccak256("b"));
        (bytes32 now_, bool last) = images.fileOf(address(t));
        check(now_ == keccak256("b") && last, "the creator's image");
        vm.expectRevert(YinImages.NotAllowed.selector);
        images.setAsCreator(address(t), nonce, file);
        Owned o = new Owned();
        images.setAsCreator(address(o), 0, file);
        same(images.count(), 3, "all are listed");
        vm.expectRevert(YinImages.NotAllowed.selector);
        images.setForMeme(address(a), ANN, file);
        vm.stopPrank();
    }

    function test_NewImagesOfMemes() public {
        YinNewImages later = new YinNewImages();
        uint256 id = _propose(ANN, 2 ether);
        vm.prank(BOB);
        uint256 bare = meme.propose{value: 1 ether}("Bare", "BARE", "", "", 0);
        address token = address(uint160(_slot(id, 6)));
        check(later.fileOf(token) == keccak256("stone"), "the first image");
        same(bytes(later.imageOf(address(uint160(_slot(bare, 6))))).length, 0, "no image");
        // Only the creator can replace it, by something else, and again.
        vm.startPrank(BOB);
        vm.expectRevert(YinNewImages.NotAllowed.selector);
        later.replace(id, keccak256("b"));
        vm.expectRevert(YinNewImages.NotAllowed.selector);
        later.replace(99, keccak256("b"));
        // Also where there was none before.
        later.replace(bare, keccak256("c"));
        vm.stopPrank();
        vm.startPrank(ANN);
        vm.expectRevert(YinNewImages.NotAllowed.selector);
        later.replace(id, 0);
        vm.expectRevert(YinNewImages.NotAllowed.selector);
        later.replace(id, keccak256("stone"));
        later.replace(id, keccak256("b"));
        vm.expectRevert(YinNewImages.NotAllowed.selector);
        later.replace(id, keccak256("b"));
        // The first one can come back.
        later.replace(id, keccak256("stone"));
        later.replace(id, keccak256("d"));
        vm.stopPrank();
        check(later.fileOf(token) == keccak256("d"), "the latest image");
        check(keccak256(bytes(later.imageOf(token))) == keccak256(bytes(images.pathOf(keccak256("d")))), "its path");
        check(vm.load(address(later), keccak256(abi.encode(token, 0))) == keccak256("d"), "the slot that the client reads");
        same(later.count(), 4, "all are listed");
        // The registry still has the first one, and nobody can change a launched meme.
        (bytes32 first, bool last) = images.fileOf(token);
        check(first == keccak256("stone") && last, "the registry");
        (uint256 won, , ) = _endRound();
        same(won, id, "the winner");
        vm.prank(ANN);
        vm.expectRevert(YinNewImages.Launched.selector);
        later.replace(id, keccak256("e"));
        check(later.fileOf(token) == keccak256("d"), "the image after the launch");
        // The other one is still in the battle.
        vm.prank(BOB);
        later.replace(bare, keccak256("e"));
    }

    function test_ImagesOfMemes() public {
        uint256 id = _propose(ANN, 2 ether);
        vm.prank(ANN);
        vm.expectRevert(YinImages.NotAllowed.selector);
        meme.setImage(id, keccak256("other"));
        vm.prank(BOB);
        uint256 bare = meme.propose{value: 1 ether}("Bare", "BARE", "", "", 0);
        vm.expectRevert(YinMeme.NotAllowed.selector);
        meme.setImage(bare, keccak256("x"));
        vm.prank(BOB);
        meme.setImage(bare, keccak256("x"));
        (, address token, ) = _endRound();
        string memory path = images.pathOf(keccak256("stone"));
        check(keccak256(bytes(MemeToken(token).image())) == keccak256(bytes(path)), "the token says where it is");
    }
}

contract Maker {
    function make() external returns (Token) {
        return new Token("M");
    }
}
