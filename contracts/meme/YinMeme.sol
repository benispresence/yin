// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import "../exchange/Addresses.sol";
import {IMAGES} from "./YinImages.sol";
import {IYinImages, MemeToken} from "./MemeToken.sol";

/// @title The battle of the memes: every two weeks, the one with the most YIN
/// becomes a token.
/// @notice Genesis places this contract at 0x000000000000000000000000000000000000094F.
/// Anybody can propose a meme and commit YIN to one. When a round ends, the
/// client calls `work` before the transactions of the next block. That launches
/// the meme with the most YIN: half of its tokens go to those who committed, in
/// proportion, and the other half goes into a symmetrical pool with the YIN.
/// So the pool opens at the price that everybody paid. Nobody can ever take this
/// liquidity out. No transaction has to do any of this, and none can.
///
/// YIN stays in until the round ends, so nobody can win with coins that leave
/// at the last moment. After that, it can be taken back for some days from every
/// meme that hasn't launched. What stays counts for the next round.
contract YinMeme {
    /// @dev Who calls when the client does.
    address private constant CLIENT = 0xffffFFFfFFffffffffffffffFfFFFfffFFFfFFfE;
    /// @notice The tokens for those who committed, and as many for the pool.
    uint256 public constant HALF = 500_000_000 ether;
    /// @notice The price of a token: this part of its YIN is burned. In 10000ths.
    uint256 public constant FEE = 100;
    /// @notice The part for the one who proposed it.
    uint256 public constant REWARD = 100;
    /// @notice The least YIN to propose a meme with, and for one to launch.
    uint256 public constant LEAST = 1 ether;

    struct Meme {
        address creator;
        uint40 created;
        uint24 round; // the one that it won, or 0
        uint32 place; // in `ranking`, from 1 on, or 0 if it isn't there
        uint128 total;
        uint64 backers;
        uint64 launched; // when
        string name;
        string symbol;
        string about;
        string link;
        address token; // also before it exists
    }

    // The client reads these slots. Genesis sets the first three.
    /// @notice When the round ends. If it is 0, the first block sets it.
    uint256 public roundEnd;
    uint256 public roundLength;
    /// @notice For how long YIN can be taken back after a round.
    uint256 public openLength;
    /// @notice How many rounds are over.
    uint256 public rounds;
    /// @notice Until when YIN can be taken back.
    uint256 public openUntil;
    /// @notice The memes so far. They count from 1.
    uint256 public count;
    mapping(uint256 id => Meme) public memes;
    /// @dev A heap: nobody has more than the one at half its place.
    uint256[] private ranking;
    /// @notice The memes that have launched, in their order.
    uint256[] public winners;
    mapping(uint256 id => mapping(address who => uint256)) public committed;
    mapping(address who => uint256[]) private joined;
    /// @notice The meme whose token is just being made.
    uint256 public launching;

    event Proposed(uint256 indexed id, address indexed creator, address token, string name, string symbol);
    event Committed(uint256 indexed id, address indexed who, uint256 amount, uint256 total);
    event TakenBack(uint256 indexed id, address indexed who, uint256 amount, uint256 total);

    error NotAllowed();
    error NoSuchMeme();
    error TooLittle();
    error TooMuch();
    /// @notice A name, a text or a link is too long, empty or has unusual characters.
    error BadText();
    /// @notice The meme has launched.
    error Launched();
    /// @notice YIN can only be taken back in the days after a launch.
    error Closed();

    /// @notice Proposes a meme, with the first YIN for it. `image` is the SHA-256 of
    /// a file on IPFS. It can also be 0, and come later.
    function propose(
        string calldata name,
        string calldata symbol,
        string calldata about,
        string calldata link,
        bytes32 image
    ) external payable returns (uint256 id) {
        if (msg.value < LEAST) revert TooLittle();
        _check(name, 1, 32);
        _check(symbol, 1, 10);
        _check(about, 0, 280);
        _check(link, 0, 120);
        for (uint256 i = 0; i < bytes(symbol).length; i++) {
            bytes1 c = bytes(symbol)[i];
            if (!((c >= "0" && c <= "9") || (c >= "A" && c <= "Z") || (c >= "a" && c <= "z"))) revert BadText();
        }
        id = ++count;
        Meme storage m = memes[id];
        (m.creator, m.created) = (msg.sender, uint40(block.timestamp));
        (m.name, m.symbol, m.about, m.link) = (name, symbol, about, link);
        m.token = _tokenOf(id);
        emit Proposed(id, msg.sender, m.token, name, symbol);
        if (image != 0) IYinImages(IMAGES).setForMeme(m.token, msg.sender, image);
        _commit(id, m);
    }

    /// @notice Sets the image of a meme that its creator proposed without one.
    function setImage(uint256 id, bytes32 image) external {
        if (msg.sender != memes[id].creator) revert NotAllowed();
        IYinImages(IMAGES).setForMeme(memes[id].token, msg.sender, image);
    }

    /// @notice Commits the YIN that comes along to a meme.
    function commit(uint256 id) external payable {
        Meme storage m = memes[id];
        if (m.creator == address(0)) revert NoSuchMeme();
        if (m.round != 0) revert Launched();
        if (msg.value == 0) revert TooLittle();
        _commit(id, m);
    }

    /// @notice Takes YIN back from a meme that hasn't launched.
    function takeBack(uint256 id, uint256 amount) external {
        Meme storage m = memes[id];
        if (m.round != 0) revert Launched();
        if (block.timestamp >= openUntil) revert Closed();
        uint256 mine = committed[id][msg.sender];
        if (amount == 0) revert TooLittle();
        if (amount > mine) revert TooMuch();
        committed[id][msg.sender] = mine - amount;
        m.total -= uint128(amount);
        if (amount == mine) {
            m.backers--;
            _forget(id);
        }
        if (m.total == 0) _drop(id);
        else if (m.place != 0) _sink(id, m.place);
        emit TakenBack(id, msg.sender, amount, m.total);
        sendYin(msg.sender, amount);
    }

    /// @notice The client calls this before the transactions of a block, once the
    /// round is over. Returns what launched, if anything did.
    function work() external returns (uint256 id, address token, address pool) {
        if (msg.sender != CLIENT) revert NotAllowed();
        if (roundEnd == 0) roundEnd = block.timestamp + roundLength;
        if (block.timestamp < roundEnd) return (0, address(0), address(0));
        roundEnd += ((block.timestamp - roundEnd) / roundLength + 1) * roundLength;
        openUntil = block.timestamp + openLength;
        rounds++;
        if (ranking.length == 0) return (0, address(0), address(0));
        id = ranking[0];
        if (memes[id].total < LEAST) return (0, address(0), address(0));
        // Nothing can go wrong with it. If something did, its YIN could go back, and
        // it would not stand in the way of the others.
        try this.launch(id) returns (address t, address p) {
            (token, pool) = (t, p);
        } catch {
            _drop(id);
            id = 0;
        }
    }

    /// @dev Only `work` can call this.
    function launch(uint256 id) external returns (address token, address pool) {
        if (msg.sender != address(this)) revert NotAllowed();
        Meme storage m = memes[id];
        _drop(id);
        (m.round, m.launched) = (uint24(rounds), uint64(block.timestamp));
        winners.push(id);
        launching = id;
        token = address(new MemeToken{salt: bytes32(id)}());
        launching = 0;

        uint256 fee = uint256(m.total) * FEE / 10000;
        uint256 reward = uint256(m.total) * REWARD / 10000;
        uint256 yin = m.total - fee - reward;
        // Somebody may have made this pool already. It can only have YIN so far,
        // which stays there.
        pool = ISymmetricalFactory(SYMMETRICAL).getPair(WYIN, token);
        if (pool == address(0)) pool = ISymmetricalFactory(SYMMETRICAL).createPair(WYIN, token);
        IWrappedYin(WYIN).deposit{value: yin}();
        sendToken(WYIN, pool, yin);
        sendToken(token, pool, HALF);
        ISymmetricalPool(pool).mint(address(0));
        sendYin(BURN, fee);
        // A creator that can't take its part has it burned.
        (bool ok, ) = m.creator.call{value: reward, gas: 30_000}("");
        if (!ok) sendYin(BURN, reward);
    }

    // Views

    /// @notice An account's tokens of a meme that has launched, before it moved any.
    function partOf(uint256 id, address who) external view returns (uint256) {
        Meme storage m = memes[id];
        return m.round == 0 ? 0 : committed[id][who] * HALF / m.total;
    }

    function nameOf(uint256 id) external view returns (string memory name, string memory symbol) {
        return (memes[id].name, memes[id].symbol);
    }

    /// @notice The memes that an account has committed YIN to.
    function idsOf(address who) external view returns (uint256[] memory) {
        return joined[who];
    }

    /// @notice The meme that would launch now, or 0.
    function leader() external view returns (uint256) {
        return ranking.length == 0 ? 0 : ranking[0];
    }

    function winnersCount() external view returns (uint256) {
        return winners.length;
    }

    // Inside

    function _tokenOf(uint256 id) private view returns (address) {
        bytes32 code = keccak256(type(MemeToken).creationCode);
        return address(uint160(uint256(keccak256(abi.encodePacked(hex"ff", address(this), id, code)))));
    }

    function _check(string calldata text, uint256 least, uint256 most) private pure {
        bytes calldata b = bytes(text);
        if (b.length < least || b.length > most) revert BadText();
        for (uint256 i = 0; i < b.length; i++) if (b[i] < 0x20 || b[i] == 0x7f) revert BadText();
    }

    function _commit(uint256 id, Meme storage m) private {
        uint256 mine = committed[id][msg.sender];
        if (mine == 0) {
            m.backers++;
            joined[msg.sender].push(id);
        }
        committed[id][msg.sender] = mine + msg.value;
        // There will never be 2^128 wei.
        m.total += uint128(msg.value);
        uint256 place = m.place;
        if (place == 0) {
            ranking.push(id);
            place = ranking.length;
        }
        _rise(id, place);
        emit Committed(id, msg.sender, msg.value, m.total);
    }

    /// @dev Takes a meme off the caller's list.
    function _forget(uint256 id) private {
        uint256[] storage list = joined[msg.sender];
        for (uint256 i = 0; i < list.length; i++) {
            if (list[i] == id) {
                list[i] = list[list.length - 1];
                list.pop();
                return;
            }
        }
    }

    // The heap. Places count from 1, and the best is at 1.

    /// @dev Whether one meme beats another. The older one wins a tie.
    function _beats(uint256 a, uint256 b) private view returns (bool) {
        (uint256 x, uint256 y) = (memes[a].total, memes[b].total);
        return x > y || (x == y && a < b);
    }

    function _put(uint256 id, uint256 place) private {
        ranking[place - 1] = id;
        memes[id].place = uint32(place);
    }

    /// @dev Moves a meme up to where it belongs, from a place that is free for it.
    function _rise(uint256 id, uint256 place) private {
        while (place > 1) {
            uint256 above = ranking[place / 2 - 1];
            if (!_beats(id, above)) break;
            _put(above, place);
            place /= 2;
        }
        _put(id, place);
    }

    function _sink(uint256 id, uint256 place) private {
        uint256 last = ranking.length;
        while (place * 2 <= last) {
            uint256 next = place * 2;
            if (next < last && _beats(ranking[next], ranking[next - 1])) next++;
            uint256 below = ranking[next - 1];
            if (!_beats(below, id)) break;
            _put(below, place);
            place = next;
        }
        _put(id, place);
    }

    /// @dev Takes a meme out.
    function _drop(uint256 id) private {
        uint256 place = memes[id].place;
        if (place == 0) return;
        memes[id].place = 0;
        uint256 moved = ranking[ranking.length - 1];
        ranking.pop();
        if (moved == id) return;
        // The last one takes its place, and may belong higher or lower.
        if (place > 1 && _beats(moved, ranking[place / 2 - 1])) _rise(moved, place);
        else _sink(moved, place);
    }
}
