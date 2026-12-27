// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import "./Addresses.sol";
import {FixedPoint128} from "./uniswap/FixedPoint128.sol";
import {FullMath} from "./uniswap/FullMath.sol";
import {LiquidityAmounts} from "./uniswap/LiquidityAmounts.sol";
import {TickMath} from "./uniswap/TickMath.sol";

interface IERC721Receiver {
    function onERC721Received(address operator, address from, uint256 id, bytes calldata data) external returns (bytes4);
}

/// @title Asymmetrical liquidity as NFTs (ERC-721), one for each position.
/// @notice Genesis places this contract at 0x000000000000000000000000000000000000094d.
/// A position is an amount of liquidity between two prices. It earns fees while
/// the price is between them. The way fees are counted is that of Uniswap v3's
/// position manager (GPL-2.0-or-later). YIN comes in as YIN or as WYIN, and it
/// always goes out as YIN.
contract YinPositions {
    struct Position {
        address owner;
        uint64 place; // in the owner's list
        address pool;
        int24 tickLower;
        int24 tickUpper;
        uint128 liquidity;
        uint128 owed0;
        uint128 owed1;
        // The fees per liquidity in the range, when they were last counted
        uint256 growth0;
        uint256 growth1;
    }

    struct Mint {
        address token0; // the lower address, and WYIN is lower than all others
        address token1;
        uint24 fee;
        int24 tickLower;
        int24 tickUpper;
        uint256 most0;
        uint256 most1;
        uint256 least0;
        uint256 least1;
        address to;
        uint256 deadline;
        /// The price of a new pool, as the square root times 2^96. It is ignored
        /// if the pool has a price already.
        uint160 sqrtPriceX96;
    }

    struct Decrease {
        uint256 id;
        uint128 liquidity;
        uint256 least0;
        uint256 least1;
        address to;
        uint256 deadline;
    }

    /// @dev What this contract tells itself for when a pool asks for its tokens.
    struct Due {
        address token0;
        address token1;
        uint24 fee;
        address payer;
        uint256 value;
    }

    string public constant name = "Yin Asymmetrical Liquidity";
    string public constant symbol = "YAL";

    uint256 public lastId;
    mapping(uint256 id => Position) public positions;
    mapping(address owner => uint256[]) private lists;
    mapping(uint256 id => address) private approved;
    mapping(address owner => mapping(address operator => bool)) public isApprovedForAll;
    uint256 private unlocked = 0;

    event IncreaseLiquidity(uint256 indexed id, uint128 liquidity, uint256 amount0, uint256 amount1);
    event DecreaseLiquidity(uint256 indexed id, uint128 liquidity, uint256 amount0, uint256 amount1);
    event Collect(uint256 indexed id, address to, uint256 amount0, uint256 amount1);
    event Transfer(address indexed from, address indexed to, uint256 indexed id);
    event Approval(address indexed owner, address indexed spender, uint256 indexed id);
    event ApprovalForAll(address indexed owner, address indexed operator, bool yes);

    error TooLate();
    error Busy();
    error NotOwner();
    error NoPosition();
    error NotAPool();
    error WrongAmount();
    error PriceMoved(uint256 amount0, uint256 amount1);

    modifier guard() {
        if (unlocked == 1) revert Busy();
        unlocked = 1;
        _;
        unlocked = 0;
    }

    receive() external payable {
        if (msg.sender != WYIN) revert WrongAmount();
    }

    /// @notice Makes a position, and its pool if there is none.
    function mint(Mint calldata m) external payable guard returns (uint256 id, uint256 amount0, uint256 amount1) {
        if (block.timestamp > m.deadline) revert TooLate();
        address pool = IAsymmetricalFactory(ASYMMETRICAL).getPool(m.token0, m.token1, m.fee);
        if (pool == address(0)) pool = IAsymmetricalFactory(ASYMMETRICAL).createPool(m.token0, m.token1, m.fee);
        (uint160 price, , , , , , ) = IAsymmetricalPool(pool).slot0();
        if (price == 0) IAsymmetricalPool(pool).initialize(m.sqrtPriceX96);
        id = ++lastId;
        Position storage p = positions[id];
        (p.owner, p.pool, p.tickLower, p.tickUpper) = (m.to, pool, m.tickLower, m.tickUpper);
        if (m.to == address(0)) revert NotOwner();
        _list(m.to, id);
        emit Transfer(address(0), m.to, id);
        (amount0, amount1) = _add(id, p, m.most0, m.most1);
        if (amount0 < m.least0 || amount1 < m.least1) revert PriceMoved(amount0, amount1);
    }

    /// @notice Adds to a position.
    function increase(uint256 id, uint256 most0, uint256 most1, uint256 least0, uint256 least1, uint256 deadline)
        external
        payable
        guard
        returns (uint256 amount0, uint256 amount1)
    {
        if (block.timestamp > deadline) revert TooLate();
        ownerOf(id);
        (amount0, amount1) = _add(id, positions[id], most0, most1);
        if (amount0 < least0 || amount1 < least1) revert PriceMoved(amount0, amount1);
    }

    /// @notice Takes liquidity out and pays out all that is owed, also the fees. A
    /// position that has nothing left is gone. With no liquidity to take out, this
    /// only collects the fees.
    function decrease(Decrease calldata d) external guard returns (uint256 amount0, uint256 amount1) {
        if (block.timestamp > d.deadline) revert TooLate();
        address owner = _allowed(d.id);
        Position storage p = positions[d.id];
        uint128 rest = p.liquidity - d.liquidity;
        (amount0, amount1) = IAsymmetricalPool(p.pool).burn(p.tickLower, p.tickUpper, d.liquidity);
        if (amount0 < d.least0 || amount1 < d.least1) revert PriceMoved(amount0, amount1);
        if (d.liquidity != 0) emit DecreaseLiquidity(d.id, d.liquidity, amount0, amount1);
        _count(p);
        p.liquidity = rest;
        p.owed0 += uint128(amount0);
        p.owed1 += uint128(amount1);
        Position memory was = p;
        (p.owed0, p.owed1) = (0, 0);
        if (rest == 0) {
            _unlist(owner, was.place);
            delete positions[d.id];
            delete approved[d.id];
            emit Transfer(owner, address(0), d.id);
        }
        (amount0, amount1) = _payOut(was, d.to);
        emit Collect(d.id, d.to, amount0, amount1);
    }

    /// @notice The fees that a position has earned and that nobody collected yet.
    /// Ask it with eth_call.
    function fees(uint256 id) external returns (uint256 fees0, uint256 fees1) {
        ownerOf(id);
        Position storage p = positions[id];
        if (p.liquidity != 0) IAsymmetricalPool(p.pool).burn(p.tickLower, p.tickUpper, 0);
        _count(p);
        return (p.owed0, p.owed1);
    }

    /// @dev The pool asks for what a position puts in.
    function uniswapV3MintCallback(uint256 amount0, uint256 amount1, bytes calldata data) external {
        Due memory due = abi.decode(data, (Due));
        if (msg.sender != IAsymmetricalFactory(ASYMMETRICAL).getPool(due.token0, due.token1, due.fee)) revert NotAPool();
        if (due.value != 0) {
            if (due.token0 != WYIN || amount0 > due.value) revert WrongAmount();
            IWrappedYin(WYIN).deposit{value: amount0}();
            sendToken(WYIN, msg.sender, amount0);
        } else if (amount0 != 0) {
            takeToken(due.token0, due.payer, msg.sender, amount0);
        }
        if (amount1 != 0) takeToken(due.token1, due.payer, msg.sender, amount1);
    }

    function _add(uint256 id, Position storage p, uint256 most0, uint256 most1)
        private
        returns (uint256 amount0, uint256 amount1)
    {
        IAsymmetricalPool pool = IAsymmetricalPool(p.pool);
        (uint160 price, , , , , , ) = pool.slot0();
        uint128 liquidity = LiquidityAmounts.getLiquidityForAmounts(
            price, TickMath.getSqrtRatioAtTick(p.tickLower), TickMath.getSqrtRatioAtTick(p.tickUpper), most0, most1
        );
        if (liquidity == 0) revert WrongAmount();
        bytes memory due = abi.encode(Due(pool.token0(), pool.token1(), pool.fee(), msg.sender, msg.value));
        (amount0, amount1) = pool.mint(address(this), p.tickLower, p.tickUpper, liquidity, due);
        _count(p);
        p.liquidity += liquidity;
        emit IncreaseLiquidity(id, liquidity, amount0, amount1);
        sendYin(msg.sender, address(this).balance);
    }

    /// @dev Adds what the position's liquidity has earned since the last time. The
    /// pool has just brought its own numbers up to date.
    function _count(Position storage p) private {
        bytes32 key = keccak256(abi.encodePacked(address(this), p.tickLower, p.tickUpper));
        (, uint256 growth0, uint256 growth1, , ) = IAsymmetricalPool(p.pool).positions(key);
        unchecked {
            // These sums overflow by design. Only differences count.
            p.owed0 += uint128(FullMath.mulDiv(growth0 - p.growth0, p.liquidity, FixedPoint128.Q128));
            p.owed1 += uint128(FullMath.mulDiv(growth1 - p.growth1, p.liquidity, FixedPoint128.Q128));
        }
        (p.growth0, p.growth1) = (growth0, growth1);
    }

    function _payOut(Position memory p, address to) private returns (uint256 amount0, uint256 amount1) {
        IAsymmetricalPool pool = IAsymmetricalPool(p.pool);
        bool unwrap = pool.token0() == WYIN;
        if (p.owed0 != 0) {
            (amount0, ) = pool.collect(unwrap ? address(this) : to, p.tickLower, p.tickUpper, p.owed0, 0);
            if (unwrap) unwrapTo(to, amount0);
        }
        if (p.owed1 != 0) (, amount1) = pool.collect(to, p.tickLower, p.tickUpper, 0, p.owed1);
    }

    // ERC-721

    /// @notice Up to `most` of the owner's positions. Their order changes when one goes.
    function idsOf(address owner, uint256 from, uint256 most) external view returns (uint256[] memory ids) {
        uint256[] storage list = lists[owner];
        uint256 n = from < list.length ? list.length - from : 0;
        ids = new uint256[](n < most ? n : most);
        for (uint256 i = 0; i < ids.length; i++) ids[i] = list[from + i];
    }

    function balanceOf(address owner) external view returns (uint256) {
        if (owner == address(0)) revert NotOwner();
        return lists[owner].length;
    }

    function ownerOf(uint256 id) public view returns (address owner) {
        owner = positions[id].owner;
        if (owner == address(0)) revert NoPosition();
    }

    function getApproved(uint256 id) external view returns (address) {
        ownerOf(id);
        return approved[id];
    }

    function approve(address spender, uint256 id) external {
        address owner = ownerOf(id);
        if (msg.sender != owner && !isApprovedForAll[owner][msg.sender]) revert NotOwner();
        approved[id] = spender;
        emit Approval(owner, spender, id);
    }

    function setApprovalForAll(address operator, bool yes) external {
        isApprovedForAll[msg.sender][operator] = yes;
        emit ApprovalForAll(msg.sender, operator, yes);
    }

    function transferFrom(address from, address to, uint256 id) public {
        if (_allowed(id) != from || to == address(0)) revert NotOwner();
        Position storage p = positions[id];
        delete approved[id];
        _unlist(from, p.place);
        p.owner = to;
        _list(to, id);
        emit Transfer(from, to, id);
    }

    function safeTransferFrom(address from, address to, uint256 id) external {
        safeTransferFrom(from, to, id, "");
    }

    function safeTransferFrom(address from, address to, uint256 id, bytes memory data) public {
        transferFrom(from, to, id);
        if (to.code.length != 0) {
            bytes4 answer = IERC721Receiver(to).onERC721Received(msg.sender, from, id, data);
            if (answer != IERC721Receiver.onERC721Received.selector) revert TransferFailed();
        }
    }

    function supportsInterface(bytes4 id) external pure returns (bool) {
        return id == 0x01ffc9a7 || id == 0x80ac58cd || id == 0x5b5e139f;
    }

    /// @notice The position as JSON with a picture, which needs no server.
    function tokenURI(uint256 id) external view returns (string memory) {
        ownerOf(id);
        string memory number = _decimal(id);
        return string.concat(
            "data:application/json;utf8,{\"name\":\"Yin Liquidity %23",
            number,
            "\",\"description\":\"Asymmetrical liquidity in Yin's exchange. Its owner gets the tokens and their fees.\",",
            "\"image\":\"data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 200 200' ",
            "font-family='sans-serif' text-anchor='middle' fill='%23eaf7fc'><rect width='200' height='200' fill='%23050b14'/>",
            "<path d='M30 120h50v-60h40v60h50' fill='none' stroke='%23fa298f' stroke-width='8'/>",
            "<text x='100' y='165' font-size='20'>",
            number,
            "</text></svg>\"}"
        );
    }

    function _decimal(uint256 v) private pure returns (string memory) {
        uint256 digits = 1;
        for (uint256 rest = v / 10; rest != 0; rest /= 10) digits++;
        bytes memory out = new bytes(digits);
        for (uint256 i = digits; i != 0; v /= 10) out[--i] = bytes1(uint8(48 + v % 10));
        return string(out);
    }

    function _allowed(uint256 id) private view returns (address owner) {
        owner = ownerOf(id);
        if (msg.sender != owner && msg.sender != approved[id] && !isApprovedForAll[owner][msg.sender]) revert NotOwner();
    }

    function _list(address owner, uint256 id) private {
        positions[id].place = uint64(lists[owner].length);
        lists[owner].push(id);
    }

    function _unlist(address owner, uint256 place) private {
        uint256[] storage list = lists[owner];
        uint256 last = list[list.length - 1];
        list[place] = last;
        positions[last].place = uint64(place);
        list.pop();
    }
}
