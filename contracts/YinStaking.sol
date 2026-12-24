// SPDX-License-Identifier: LGPL-3.0-or-later
pragma solidity 0.8.26;

/// @title The registry of Yin's proof-of-stake validators.
/// @notice Genesis places this contract at 0x0000000000000000000000000000000000000946.
/// The client reads `validators` straight from storage (slot 0), so its layout is
/// part of consensus. Slashing sets `stake` to zero and burns the balance behind it.
contract YinStaking {
    struct Validator {
        address owner;
        uint48 activation; // first block at which it may propose and vote
        uint48 exit; // first block at which it no longer may, or 0
        uint256 stake;
        bytes32 keyHash; // keccak256 of the 40-byte leanSPHINCS public key
    }

    uint256 public constant MIN_STAKE = 32 ether;
    uint256 public constant MAX_VALIDATORS = 4096;
    /// @dev Longer than the lookback of the proposer lottery (64 blocks), so
    /// that nobody can choose a key once a block's lottery seed is known.
    uint48 public constant DELAY = 128;
    /// @dev About a week, in which votes can still be punished.
    uint48 public constant WITHDRAWAL_DELAY = 50400;

    Validator[] public validators;
    uint256[] private free;

    event Staked(uint256 indexed index, address indexed owner, bytes32 keyHash, uint256 stake, uint256 activation);
    event ExitRequested(uint256 indexed index, uint256 exit);
    event Withdrawn(uint256 indexed index, address indexed owner, uint256 stake);

    error StakeTooSmall();
    error NoKey();
    error Full();
    error NotOwner();
    error NotExitable();
    error NotWithdrawable();
    error TransferFailed();

    function count() external view returns (uint256) {
        return validators.length;
    }

    /// @notice Registers a validator that signs with the key behind `keyHash`.
    function stake(bytes32 keyHash) external payable returns (uint256 index) {
        if (msg.value < MIN_STAKE) revert StakeTooSmall();
        if (keyHash == bytes32(0)) revert NoKey();
        uint48 activation = uint48(block.number) + DELAY;
        Validator memory v = Validator(msg.sender, activation, 0, msg.value, keyHash);
        if (free.length > 0) {
            index = free[free.length - 1];
            free.pop();
            validators[index] = v;
        } else {
            index = validators.length;
            if (index >= MAX_VALIDATORS) revert Full();
            validators.push(v);
        }
        emit Staked(index, msg.sender, keyHash, msg.value, activation);
    }

    function requestExit(uint256 index) external {
        Validator storage v = validators[index];
        if (v.owner != msg.sender) revert NotOwner();
        if (v.exit != 0 || v.stake == 0) revert NotExitable();
        v.exit = uint48(block.number) + DELAY;
        emit ExitRequested(index, v.exit);
    }

    function withdraw(uint256 index) external {
        Validator storage v = validators[index];
        uint256 amount = v.stake;
        if (v.owner != msg.sender) revert NotOwner();
        if (amount == 0 || v.exit == 0 || block.number < uint256(v.exit) + WITHDRAWAL_DELAY) revert NotWithdrawable();
        delete validators[index];
        free.push(index);
        emit Withdrawn(index, msg.sender, amount);
        (bool ok, ) = msg.sender.call{value: amount}("");
        if (!ok) revert TransferFailed();
    }
}
