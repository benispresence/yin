// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import {IMAGES} from "./YinImages.sol";

interface IYinMeme {
    function launching() external view returns (uint256 id);
    function nameOf(uint256 id) external view returns (string memory name, string memory symbol);
    function partOf(uint256 id, address who) external view returns (uint256);
}

interface IYinImages {
    function imageOf(address token) external view returns (string memory);
    function setForMeme(address token, address creator, bytes32 file) external;
}

/// @title The token of a meme that has launched.
/// @notice There are a billion, and nobody can make more. It has no owner. Those
/// who committed YIN have their tokens from the launch on: nobody has to claim
/// anything. `balanceOf` works them out until an account first moves some.
contract MemeToken {
    uint8 public constant decimals = 18;
    uint256 public constant totalSupply = 1_000_000_000 ether;
    IYinMeme public immutable meme;
    uint256 public immutable id;
    string public name;
    string public symbol;

    mapping(address owner => uint256) private kept;
    /// @dev Whether an account's part of the launch is in `kept`.
    mapping(address owner => bool) private settled;
    mapping(address owner => mapping(address spender => uint256)) public allowance;

    event Approval(address indexed owner, address indexed spender, uint256 value);
    event Transfer(address indexed from, address indexed to, uint256 value);

    error NotAllowed();

    constructor() {
        meme = IYinMeme(msg.sender);
        id = meme.launching();
        (name, symbol) = meme.nameOf(id);
        // The other half is for those who committed YIN.
        kept[msg.sender] = totalSupply / 2;
        emit Transfer(address(0), msg.sender, totalSupply);
    }

    function balanceOf(address owner) external view returns (uint256) {
        return settled[owner] ? kept[owner] : kept[owner] + meme.partOf(id, owner);
    }

    /// @notice The path of the token's image on IPFS, from the official registry.
    function image() external view returns (string memory) {
        return IYinImages(IMAGES).imageOf(address(this));
    }

    function approve(address spender, uint256 value) external returns (bool) {
        allowance[msg.sender][spender] = value;
        emit Approval(msg.sender, spender, value);
        return true;
    }

    function transfer(address to, uint256 value) external returns (bool) {
        _transfer(msg.sender, to, value);
        return true;
    }

    function transferFrom(address from, address to, uint256 value) external returns (bool) {
        if (allowance[from][msg.sender] != type(uint256).max) allowance[from][msg.sender] -= value;
        _transfer(from, to, value);
        return true;
    }

    function _transfer(address from, address to, uint256 value) private {
        if (to == address(0)) revert NotAllowed();
        if (!settled[from]) {
            settled[from] = true;
            uint256 part = meme.partOf(id, from);
            if (part != 0) {
                kept[from] += part;
                emit Transfer(address(meme), from, part);
            }
        }
        kept[from] -= value;
        kept[to] += value;
        emit Transfer(from, to, value);
    }
}
