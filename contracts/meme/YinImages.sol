// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import {BURN, sendYin} from "../exchange/Addresses.sol";

address constant MEME = address(0x094f);
address constant IMAGES = address(0x0950);

/// @title The official registry of the tokens' images.
/// @notice Genesis places this contract at 0x0000000000000000000000000000000000000950.
/// An image is a file on IPFS. This keeps its SHA-256, from which its path
/// follows, so whoever gets the file can tell that it is the right one.
///
/// A token's creator can set its image once. As long as there is none, anybody
/// else can too, for a price that is burned. The creator can still replace that
/// one. Nobody can change what a creator has set.
contract YinImages {
    /// @notice What it costs somebody who didn't create the token.
    uint256 public constant PRICE = 1 ether;

    struct Image {
        bytes32 file;
        /// @dev Whether the token's creator set it.
        bool last;
    }

    // The client reads slots 0 and 1.
    mapping(address token => Image) private images;
    /// @notice The tokens in the order in which their images were set. One whose
    /// image was replaced is in it twice.
    address[] public tokens;

    event ImageSet(address indexed token, address indexed by, bytes32 file);

    error NotAllowed();
    error WrongPrice();

    /// @notice The path of a token's image, such as ipfs://bafkrei…, or nothing.
    function imageOf(address token) external view returns (string memory) {
        bytes32 file = images[token].file;
        return file == 0 ? "" : pathOf(file);
    }

    /// @notice The SHA-256 of a token's image, and whether it can't change any more.
    function fileOf(address token) external view returns (bytes32 file, bool last) {
        return (images[token].file, images[token].last);
    }

    function count() external view returns (uint256) {
        return tokens.length;
    }

    /// @notice Sets the image of a token that the caller created with its
    /// transaction of this nonce, or whose `owner()` it is.
    function setAsCreator(address token, uint256 nonce, bytes32 file) external {
        if (token != created(msg.sender, nonce) && !_owns(msg.sender, token)) revert NotAllowed();
        _set(token, msg.sender, file, true);
    }

    /// @notice Sets the image of a token that has none.
    function setAsFirst(address token, bytes32 file) external payable {
        if (msg.value != PRICE) revert WrongPrice();
        if (images[token].file != 0) revert NotAllowed();
        _set(token, msg.sender, file, false);
        sendYin(BURN, msg.value);
    }

    /// @notice Sets the image of a meme, whose token may not exist yet.
    function setForMeme(address token, address creator, bytes32 file) external {
        if (msg.sender != MEME) revert NotAllowed();
        _write(token, creator, file, true);
    }

    function _set(address token, address by, bytes32 file, bool last) private {
        // Genesis's own contracts have no images.
        if (token.code.length == 0 || uint160(token) < 0x10000) revert NotAllowed();
        _write(token, by, file, last);
    }

    function _write(address token, address by, bytes32 file, bool last) private {
        if (file == 0 || images[token].last) revert NotAllowed();
        images[token] = Image(file, last);
        tokens.push(token);
        emit ImageSet(token, by, file);
    }

    function _owns(address who, address token) private view returns (bool) {
        (bool ok, bytes memory back) = token.staticcall(abi.encodeWithSignature("owner()"));
        return ok && back.length == 32 && abi.decode(back, (uint256)) == uint160(who);
    }

    /// @notice The address of the contract that an account creates with a nonce:
    /// the end of keccak256(rlp([who, nonce])).
    function created(address who, uint256 nonce) public pure returns (address) {
        if (nonce >= 1 << 64) revert NotAllowed();
        bytes memory n;
        if (nonce == 0) {
            n = hex"80";
        } else if (nonce < 0x80) {
            n = abi.encodePacked(uint8(nonce));
        } else {
            uint256 size;
            for (uint256 v = nonce; v != 0; v >>= 8) size++;
            n = new bytes(size + 1);
            n[0] = bytes1(uint8(0x80 + size));
            for (uint256 i = size; i != 0; i--) (n[i], nonce) = (bytes1(uint8(nonce)), nonce >> 8);
        }
        bytes memory list = abi.encodePacked(uint8(0xc0 + 21 + n.length), uint8(0x94), who, n);
        return address(uint160(uint256(keccak256(list))));
    }

    /// @notice The IPFS path of a file: version 1 of a content ID, for raw bytes and
    /// their SHA-256, in base 32.
    function pathOf(bytes32 file) public pure returns (string memory) {
        bytes memory id = abi.encodePacked(hex"01551220", file);
        bytes memory out = new bytes(58);
        bytes memory digits = "abcdefghijklmnopqrstuvwxyz234567";
        uint256 bits;
        uint256 have;
        uint256 at;
        for (uint256 i = 0; i < id.length; i++) {
            bits = (bits << 8) | uint8(id[i]);
            have += 8;
            while (have >= 5) {
                have -= 5;
                out[at++] = digits[(bits >> have) & 31];
            }
            bits &= (1 << have) - 1;
        }
        out[at] = digits[(bits << (5 - have)) & 31];
        return string.concat("ipfs://b", string(out));
    }
}
