// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import {BURN, sendYin} from "../exchange/Addresses.sol";
import {COLLECTIONS, ICollection, ICollections, IERC721, NAMES, NotAllowed, NotOwner, NoSuchNft, STAKES, WrongPrice} from "./Nft.sol";

/// @title Where NFTs are bought and sold for YIN.
/// @notice Genesis places this contract at 0x0000000000000000000000000000000000000953.
/// It trades the pictures of YinCollections.sol, names and stakes, and nothing
/// else: their code is known, so an NFT is what it says it is. A hundredth of each
/// sale burns.
///
/// What is for sale stays with its owner, who only allows this contract to move
/// it. The YIN of an offer waits here, and its maker can take it back at any time.
contract YinMarket {
    struct Listing {
        address nft;
        uint96 price;
        uint256 id;
        address seller;
        uint40 since;
    }

    struct Offer {
        address nft;
        uint96 amount;
        uint256 id;
        address from;
        uint40 until;
        uint24 place; // among the offers for the NFT
        uint32 mine; // among those of its maker
    }

    struct Sale {
        uint128 price;
        uint40 time;
    }

    struct Total {
        uint64 sales;
        uint128 volume;
    }

    /// @notice One part of so many of each sale burns.
    uint256 public constant BURNED = 100;
    /// @dev Enough for a contract that takes note of a payment, and too little for
    /// one that wants to get in the way of a sale.
    uint256 private constant CREATORS_GAS = 50_000;

    // The client reads slots 0 to 7.
    Listing[] public listings;
    /// @notice Where a listing is, plus one, or 0.
    mapping(address nft => mapping(uint256 id => uint256)) public placeOf;
    uint256 public offerCount;
    mapping(uint256 offer => Offer) public offers;
    mapping(address nft => mapping(uint256 id => uint256[])) private offersFor;
    mapping(address from => uint256[]) private offersFrom;
    mapping(address nft => mapping(uint256 id => Sale)) public lastSale;
    /// @notice What was sold here of a collection, and for how much.
    mapping(address nft => Total) public totals;

    event Listed(address indexed nft, uint256 indexed id, address indexed seller, uint256 price);
    event Unlisted(address indexed nft, uint256 indexed id);
    event Sold(address indexed nft, uint256 indexed id, address indexed to, address from, uint256 price);
    event Offered(uint256 indexed offer, address indexed nft, uint256 indexed id, address from, uint256 amount, uint256 until);
    event OfferClosed(uint256 indexed offer);

    error NotForSale();
    error NotApproved();
    error Over();

    /// @notice Puts an NFT up for sale, or changes its price. This contract has to
    /// be approved for just this NFT before. That ends each time the NFT moves, so
    /// an old price can't come back with it. An approval for all of the owner's
    /// NFTs would not end, so it doesn't count.
    function list(address nft, uint256 id, uint256 price) external {
        _known(nft);
        if (price == 0 || price >= 1 << 96) revert WrongPrice();
        if (IERC721(nft).ownerOf(id) != msg.sender) revert NotOwner();
        if (!_isApproved(nft, id)) revert NotApproved();
        Listing memory l = Listing(nft, uint96(price), id, msg.sender, uint40(block.timestamp));
        uint256 place = placeOf[nft][id];
        if (place == 0) {
            listings.push(l);
            placeOf[nft][id] = listings.length;
        } else {
            listings[place - 1] = l;
        }
        emit Listed(nft, id, msg.sender, price);
    }

    /// @notice Takes an NFT off the market. Anybody can do that once its seller no
    /// longer has it.
    function unlist(address nft, uint256 id) external {
        uint256 place = placeOf[nft][id];
        if (place == 0) revert NotForSale();
        address seller = listings[place - 1].seller;
        if (msg.sender != seller && _ownerOf(nft, id) == seller) revert NotOwner();
        _unlist(nft, id);
    }

    /// @notice Buys an NFT for the price that comes with the call.
    function buy(address nft, uint256 id) external payable {
        uint256 place = placeOf[nft][id];
        if (place == 0) revert NotForSale();
        Listing memory l = listings[place - 1];
        if (msg.value != l.price) revert WrongPrice();
        if (msg.sender == l.seller) revert NotAllowed();
        if (!_isApproved(nft, id)) revert NotApproved();
        _unlist(nft, id);
        _sell(nft, id, l.seller, msg.sender, msg.value);
    }

    /// @notice Offers the YIN that comes with the call for an NFT, up to a time.
    function offer(address nft, uint256 id, uint256 until) external payable returns (uint256 number) {
        _known(nft);
        if (msg.value == 0 || msg.value >= 1 << 96) revert WrongPrice();
        if (until <= block.timestamp || until >= 1 << 40) revert Over();
        if (IERC721(nft).ownerOf(id) == msg.sender) revert NotAllowed();
        uint256[] storage here = offersFor[nft][id];
        uint256[] storage mine = offersFrom[msg.sender];
        if (here.length >= type(uint24).max || mine.length >= type(uint32).max) revert NotAllowed();
        number = ++offerCount;
        offers[number] =
            Offer(nft, uint96(msg.value), id, msg.sender, uint40(until), uint24(here.length), uint32(mine.length));
        here.push(number);
        mine.push(number);
        emit Offered(number, nft, id, msg.sender, msg.value, until);
    }

    /// @notice Sells the caller's NFT to the maker of an offer. This contract has to
    /// be approved for it before.
    function accept(uint256 number) external {
        Offer memory o = offers[number];
        if (o.amount == 0 || block.timestamp > o.until) revert Over();
        if (IERC721(o.nft).ownerOf(o.id) != msg.sender) revert NotOwner();
        _close(number, o);
        if (placeOf[o.nft][o.id] != 0) _unlist(o.nft, o.id);
        _sell(o.nft, o.id, msg.sender, o.from, o.amount);
    }

    /// @notice Takes the YIN of the caller's offer back.
    function takeBack(uint256 number) external {
        Offer memory o = offers[number];
        if (o.amount == 0 || o.from != msg.sender) revert NotOwner();
        _close(number, o);
        sendYin(msg.sender, o.amount);
    }

    function listingCount() external view returns (uint256) {
        return listings.length;
    }

    /// @notice The numbers of the offers for an NFT.
    function offersOn(address nft, uint256 id) external view returns (uint256[] memory) {
        return offersFor[nft][id];
    }

    /// @notice The numbers of the offers that somebody has made.
    function offersBy(address from) external view returns (uint256[] memory) {
        return offersFrom[from];
    }

    function _known(address nft) private view {
        if (nft != NAMES && nft != STAKES && ICollections(COLLECTIONS).numberOf(nft) == 0) revert NoSuchNft();
    }

    function _ownerOf(address nft, uint256 id) private view returns (address) {
        try IERC721(nft).ownerOf(id) returns (address owner) {
            return owner;
        } catch {
            return address(0);
        }
    }

    function _isApproved(address nft, uint256 id) private view returns (bool) {
        return IERC721(nft).getApproved(id) == address(this);
    }

    /// @dev Moves the NFT, and then the YIN, which is in this contract already.
    function _sell(address nft, uint256 id, address from, address to, uint256 price) private {
        IERC721(nft).transferFrom(from, to, id);
        lastSale[nft][id] = Sale(uint128(price), uint40(block.timestamp));
        Total storage t = totals[nft];
        t.sales++;
        t.volume += uint128(price);
        emit Sold(nft, id, to, from, price);

        uint256 left = price - price / BURNED;
        sendYin(BURN, price / BURNED);
        if (nft != NAMES && nft != STAKES) {
            (address creator, uint256 part) = ICollection(nft).royaltyInfo(id, price);
            if (part != 0 && creator != from) {
                left -= part;
                (bool ok, ) = creator.call{value: part, gas: CREATORS_GAS}("");
                // Nobody gains if it fails, so nobody has a reason to make it fail.
                if (!ok) sendYin(BURN, part);
            }
        }
        sendYin(from, left);
    }

    function _unlist(address nft, uint256 id) private {
        uint256 place = placeOf[nft][id];
        Listing memory last = listings[listings.length - 1];
        listings[place - 1] = last;
        placeOf[last.nft][last.id] = place;
        listings.pop();
        delete placeOf[nft][id];
        emit Unlisted(nft, id);
    }

    function _close(uint256 number, Offer memory o) private {
        uint256[] storage here = offersFor[o.nft][o.id];
        uint256 last = here[here.length - 1];
        here[o.place] = last;
        offers[last].place = o.place;
        here.pop();
        uint256[] storage mine = offersFrom[o.from];
        last = mine[mine.length - 1];
        mine[o.mine] = last;
        offers[last].mine = o.mine;
        mine.pop();
        delete offers[number];
        emit OfferClosed(number);
    }
}
