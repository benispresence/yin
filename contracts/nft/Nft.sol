// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

// Where genesis places the contracts for names and NFTs. The stakes are NFTs too.
address constant STAKES = address(0x0947);
address constant NAMES = address(0x0951);
address constant COLLECTIONS = address(0x0952);
address constant MARKET = address(0x0953);
address constant PROFILES = address(0x0954);
address constant COLLECTION = address(0x0955);

interface IERC721 {
    function ownerOf(uint256 id) external view returns (address);
    function getApproved(uint256 id) external view returns (address);
    function isApprovedForAll(address owner, address operator) external view returns (bool);
    function transferFrom(address from, address to, uint256 id) external;
}

interface IERC721Receiver {
    function onERC721Received(address operator, address from, uint256 id, bytes calldata data) external returns (bytes4);
}

interface ICollections {
    /// @dev Counts from 1, and is 0 for what this contract didn't make.
    function numberOf(address collection) external view returns (uint256);
}

interface ICollection is IERC721 {
    function owner() external view returns (address);
    function royaltyInfo(uint256 id, uint256 price) external view returns (address, uint256);
    function imageOf(uint256 id) external view returns (string memory);
}

error NotOwner();
error NotAllowed();
error NoSuchNft();
error WrongPrice();
error BadText();

/// @dev What names and collections share as NFTs (ERC-721).
abstract contract Nft {
    // The client reads the slots of the contracts that follow, so these come first.
    mapping(uint256 id => address) internal approved;
    mapping(address owner => mapping(address operator => bool)) public isApprovedForAll;

    event Transfer(address indexed from, address indexed to, uint256 indexed id);
    event Approval(address indexed owner, address indexed spender, uint256 indexed id);
    event ApprovalForAll(address indexed owner, address indexed operator, bool yes);

    function ownerOf(uint256 id) public view virtual returns (address);

    /// @dev Changes the owner, who was `from` until now.
    function _give(address from, address to, uint256 id) internal virtual;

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
        address owner = ownerOf(id);
        if (owner != from || to == address(0)) revert NotOwner();
        if (msg.sender != owner && msg.sender != approved[id] && !isApprovedForAll[owner][msg.sender]) revert NotOwner();
        delete approved[id];
        _give(from, to, id);
        emit Transfer(from, to, id);
    }

    function safeTransferFrom(address from, address to, uint256 id) external {
        safeTransferFrom(from, to, id, "");
    }

    function safeTransferFrom(address from, address to, uint256 id, bytes memory data) public {
        transferFrom(from, to, id);
        if (to.code.length != 0) {
            bytes4 answer = IERC721Receiver(to).onERC721Received(msg.sender, from, id, data);
            if (answer != IERC721Receiver.onERC721Received.selector) revert NotAllowed();
        }
    }

    function supportsInterface(bytes4 id) public pure virtual returns (bool) {
        return id == 0x01ffc9a7 || id == 0x80ac58cd || id == 0x5b5e139f;
    }
}

function decimal(uint256 v) pure returns (string memory) {
    uint256 digits = 1;
    for (uint256 rest = v / 10; rest != 0; rest /= 10) digits++;
    bytes memory out = new bytes(digits);
    for (uint256 i = digits; i != 0; v /= 10) out[--i] = bytes1(uint8(48 + v % 10));
    return string(out);
}

/// @dev Refuses what would need escapes in JSON.
function checkText(string calldata text, uint256 least, uint256 most) pure {
    bytes calldata b = bytes(text);
    if (b.length < least || b.length > most) revert BadText();
    for (uint256 i = 0; i < b.length; i++) {
        if (b[i] < 0x20 || b[i] == 0x7f || b[i] == '"' || b[i] == "\\") revert BadText();
    }
}

/// @dev JSON as a link that has everything in it.
function jsonLink(bytes memory json) pure returns (string memory) {
    bytes memory digits = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    bytes memory out = new bytes((json.length + 2) / 3 * 4);
    uint256 at;
    for (uint256 i = 0; i < json.length; i += 3) {
        uint256 have = json.length - i;
        uint256 v = uint256(uint8(json[i])) << 16;
        if (have > 1) v |= uint256(uint8(json[i + 1])) << 8;
        if (have > 2) v |= uint8(json[i + 2]);
        out[at++] = digits[v >> 18];
        out[at++] = digits[(v >> 12) & 63];
        out[at++] = have > 1 ? digits[(v >> 6) & 63] : bytes1("=");
        out[at++] = have > 2 ? digits[v & 63] : bytes1("=");
    }
    return string.concat("data:application/json;base64,", string(out));
}

/// @dev The IPFS path of a folder: version 1 of a content ID, for a dag-pb node
/// and its SHA-256, in base 32.
function folderPath(bytes32 root) pure returns (string memory) {
    bytes memory id = abi.encodePacked(hex"01701220", root);
    bytes memory digits = "abcdefghijklmnopqrstuvwxyz234567";
    bytes memory out = new bytes(58);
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
