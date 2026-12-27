// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import {BURN, sendYin} from "../exchange/Addresses.sol";
import {
    BadText, COLLECTION, COLLECTIONS, Nft, NotAllowed, NotOwner, NoSuchNft, WrongPrice, checkText, decimal, folderPath, jsonLink
} from "./Nft.sol";

/// @dev What a creator says about a collection.
struct Plan {
    string name;
    string symbol;
    string about;
    /// @dev The SHA-256 of the folder on IPFS that has the pictures: 1.jpg, 2.jpg
    /// and so on, and collection.json, which says what each of them shows.
    bytes32 folder;
    uint256 supply;
    /// @dev What a picture costs that nobody has yet, in wei.
    uint256 price;
    /// @dev The creator's part of each later sale, in hundredths of a percent.
    uint256 royalty;
    /// @dev Whether anybody can buy, or only the creator can give them away.
    bool open;
    /// @dev Whether the creator gets all of them at once.
    bool keep;
}

/// @title Makes collections of pictures as NFTs.
/// @notice Genesis places this contract at 0x0000000000000000000000000000000000000952.
/// Each collection is a contract of its own (ERC-721), with little code: it runs
/// that of YinCollection, which genesis places at 0x…0955.
contract YinCollections {
    /// @notice What a new collection costs. It is burned.
    uint256 public constant PRICE = 1 ether;

    // The client reads slots 0 and 1.
    address[] public collections;
    /// @notice The number of a collection. It counts from 1, and is 0 for others.
    mapping(address collection => uint256) public numberOf;

    event Created(address indexed collection, address indexed creator, string name, uint256 supply);

    function count() external view returns (uint256) {
        return collections.length;
    }

    function create(Plan calldata plan) external payable returns (address made) {
        if (msg.value != PRICE) revert WrongPrice();
        bytes memory code =
            abi.encodePacked(hex"3d602d80600a3d3981f3363d3d373d3d3d363d73", COLLECTION, hex"5af43d82803e903d91602b57fd5bf3");
        assembly {
            made := create(0, add(code, 32), mload(code))
        }
        if (made == address(0)) revert NotAllowed();
        collections.push(made);
        numberOf[made] = collections.length;
        YinCollection(made).begin(msg.sender, plan);
        emit Created(made, msg.sender, plan.name, plan.supply);
        sendYin(BURN, msg.value);
    }
}

/// @title A collection of pictures.
/// @notice The pictures are on IPFS, in a folder that can never change. An owner
/// pays only for the one they take: nothing is on the chain before that.
contract YinCollection is Nft {
    uint256 public constant MOST = 10_000;
    /// @dev The most that the creator can get at once with the collection.
    uint256 private constant MOST_KEPT = 100;
    /// @notice A hundredth of each first sale burns.
    uint256 public constant BURNED = 100;

    // The client reads slots 2 to 9.
    address private creator;
    uint16 public supply;
    uint16 public sold;
    uint16 public royalty;
    bool public open;
    uint256 public price;
    bytes32 public folder;
    string public name;
    string public symbol;
    string public about;
    mapping(uint256 id => address) private owners;
    mapping(address owner => uint256) private balances;

    event Sold(uint256 indexed id, address indexed to, uint256 price);
    event SaleSet(uint256 price, bool open);

    error Unavailable();

    function begin(address by, Plan calldata p) external {
        if (msg.sender != COLLECTIONS || creator != address(0)) revert NotAllowed();
        checkText(p.name, 1, 32);
        checkText(p.symbol, 1, 10);
        checkText(p.about, 0, 500);
        if (p.supply == 0 || p.supply > MOST || p.royalty > 1000 || p.folder == 0) revert NotAllowed();
        (creator, supply, royalty) = (by, uint16(p.supply), uint16(p.royalty));
        (name, symbol, about, folder) = (p.name, p.symbol, p.about, p.folder);
        _setSale(p.price, p.open);
        if (p.keep) {
            if (p.supply > MOST_KEPT) revert NotAllowed();
            for (uint256 id = 1; id <= p.supply; id++) _first(by, id);
        }
    }

    /// @notice Buys a picture that nobody has yet, at the creator's price.
    function buy(uint256 id) external payable {
        if (!open) revert Unavailable();
        if (msg.value != price) revert WrongPrice();
        _first(msg.sender, id);
        emit Sold(id, msg.sender, msg.value);
        uint256 burned = msg.value / BURNED;
        sendYin(BURN, burned);
        sendYin(creator, msg.value - burned);
    }

    /// @notice Lets the creator give pictures away that nobody has yet.
    function give(address to, uint256[] calldata ids) external {
        if (msg.sender != creator) revert NotOwner();
        if (to == address(0)) revert NotAllowed();
        for (uint256 i = 0; i < ids.length; i++) _first(to, ids[i]);
    }

    /// @notice Lets the creator change the price of what nobody has yet, and open
    /// or close its sale.
    function setSale(uint256 newPrice, bool isOpen) external {
        if (msg.sender != creator) revert NotOwner();
        _setSale(newPrice, isOpen);
    }

    /// @notice The creator. Other programs know this as a contract's owner.
    function owner() external view returns (address) {
        return creator;
    }

    /// @notice How many pictures have an owner.
    function totalSupply() external view returns (uint256) {
        return sold;
    }

    function balanceOf(address who) external view returns (uint256) {
        if (who == address(0)) revert NotOwner();
        return balances[who];
    }

    function ownerOf(uint256 id) public view override returns (address who) {
        who = owners[id];
        if (who == address(0)) revert NoSuchNft();
    }

    /// @notice What the creator gets from a later sale (ERC-2981).
    function royaltyInfo(uint256, uint256 paid) external view returns (address, uint256) {
        return (creator, paid * royalty / 10_000);
    }

    /// @notice The path of a picture, such as ipfs://bafybei…/7.jpg.
    function imageOf(uint256 id) public view returns (string memory) {
        if (id == 0 || id > supply) revert NoSuchNft();
        return string.concat(folderPath(folder), "/", decimal(id), ".jpg");
    }

    function tokenURI(uint256 id) external view returns (string memory) {
        return jsonLink(
            abi.encodePacked(
                '{"name":"', name, " #", decimal(id), '","description":"', about, '","image":"', imageOf(id), '"}'
            )
        );
    }

    /// @notice What describes the whole collection (ERC-7572).
    function contractURI() external view returns (string memory) {
        return string.concat(folderPath(folder), "/collection.json");
    }

    function supportsInterface(bytes4 id) public pure override returns (bool) {
        return id == 0x2a55205a || super.supportsInterface(id);
    }

    function _setSale(uint256 newPrice, bool isOpen) private {
        if (newPrice >= 1 << 96) revert WrongPrice();
        (price, open) = (newPrice, isOpen);
        emit SaleSet(newPrice, isOpen);
    }

    function _first(address to, uint256 id) private {
        if (id == 0 || id > supply || owners[id] != address(0)) revert Unavailable();
        owners[id] = to;
        balances[to]++;
        sold++;
        emit Transfer(address(0), to, id);
    }

    function _give(address from, address to, uint256 id) internal override {
        balances[from]--;
        balances[to]++;
        owners[id] = to;
    }
}
