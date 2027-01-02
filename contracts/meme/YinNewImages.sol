// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import {IMAGES, MEME} from "./YinImages.sol";

interface IMemes {
    /// @dev The words that `memes` begins with: the creator, the round that it won and
    /// the token are those at 0, 2 and 11.
    function memes(uint256 id) external view returns (uint256[12] memory);
}

interface IImages {
    function fileOf(address token) external view returns (bytes32 file, bool last);
    function pathOf(bytes32 file) external pure returns (string memory);
}

/// @title New images for memes that are still in the battle.
/// @notice The registry at 0x0000000000000000000000000000000000000950 keeps what a
/// meme's creator has chosen first, for ever. This contract has what they chose
/// later: until the meme launches, they can replace its image as often as they
/// like. After that, nobody can.
///
/// It isn't part of genesis. Whoever needs it first deploys it through the CREATE2
/// factory, with salt 0, so its code decides its address. It has no owner.
contract YinNewImages {
    // The client reads slots 0 and 1, which are laid out as in the registry.
    mapping(address token => bytes32) private images;
    /// @notice The tokens in the order in which their images were replaced. One
    /// whose image was replaced twice is in it twice.
    address[] public tokens;

    event ImageReplaced(uint256 indexed id, address indexed token, address indexed by, bytes32 file);

    error NotAllowed();
    /// @notice The meme has launched.
    error Launched();

    /// @notice Replaces the image of a meme that the caller proposed. `file` is the
    /// SHA-256 of a file on IPFS.
    function replace(uint256 id, bytes32 file) external {
        uint256[12] memory meme = IMemes(MEME).memes(id);
        if (uint160(msg.sender) != meme[0]) revert NotAllowed();
        if (meme[2] != 0) revert Launched();
        address token = address(uint160(meme[11]));
        if (file == 0 || file == fileOf(token)) revert NotAllowed();
        images[token] = file;
        tokens.push(token);
        emit ImageReplaced(id, token, msg.sender, file);
    }

    /// @notice The SHA-256 of a token's image: the one chosen last, here or in the
    /// registry. 0 if it has none.
    function fileOf(address token) public view returns (bytes32 file) {
        file = images[token];
        if (file == 0) (file, ) = IImages(IMAGES).fileOf(token);
    }

    /// @notice The path of a token's image, such as ipfs://bafkrei…, or nothing.
    function imageOf(address token) external view returns (string memory) {
        bytes32 file = fileOf(token);
        return file == 0 ? "" : IImages(IMAGES).pathOf(file);
    }

    function count() external view returns (uint256) {
        return tokens.length;
    }
}
