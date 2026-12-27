// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import {BURN, sendYin} from "../exchange/Addresses.sol";
import {COLLECTIONS, ICollection, ICollections, NotOwner, NoSuchNft, WrongPrice} from "./Nft.sol";

/// @title The registry of profile pictures.
/// @notice Genesis places this contract at 0x0000000000000000000000000000000000000954.
/// An address can show a picture of a collection that it owns. Once it gives the
/// picture away, it shows none.
contract YinProfiles {
    /// @notice What it costs to choose a picture. It is burned.
    uint256 public constant PRICE = 0.1 ether;

    struct Picture {
        address collection;
        uint96 id;
    }

    // The client reads slot 0.
    mapping(address who => Picture) private pictures;

    event PictureSet(address indexed who, address indexed collection, uint256 indexed id);

    /// @notice Shows a picture that the caller owns.
    function set(address collection, uint256 id) external payable {
        if (msg.value != PRICE) revert WrongPrice();
        if (ICollections(COLLECTIONS).numberOf(collection) == 0) revert NoSuchNft();
        if (ICollection(collection).ownerOf(id) != msg.sender) revert NotOwner();
        pictures[msg.sender] = Picture(collection, uint96(id));
        emit PictureSet(msg.sender, collection, id);
        sendYin(BURN, msg.value);
    }

    /// @notice Shows none any more.
    function clear() external {
        delete pictures[msg.sender];
        emit PictureSet(msg.sender, address(0), 0);
    }

    /// @notice The picture of an address and its path on IPFS, or nothing.
    function pictureOf(address who) external view returns (address collection, uint256 id, string memory path) {
        Picture memory p = pictures[who];
        if (p.collection == address(0) || ICollection(p.collection).ownerOf(p.id) != who) return (address(0), 0, "");
        return (p.collection, p.id, ICollection(p.collection).imageOf(p.id));
    }
}
