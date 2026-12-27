// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import {BURN, sendYin} from "../exchange/Addresses.sol";
import {BadText, Nft, NotAllowed, NotOwner, NoSuchNft, WrongPrice, decimal, jsonLink} from "./Nft.sol";

/// @title Names such as alice.yin, which stand for an address.
/// @notice Genesis places this contract at 0x0000000000000000000000000000000000000951.
/// A name is paid for by the year, and all of that is burned. It is an NFT, so it
/// can be sold or given away. Once its time is over, it stands for nothing. For a
/// twelfth of a year only its owner can renew it, and then anybody can have it.
///
/// Both ways count: a name stands for one address, and an address can choose one
/// of the names that stand for it, which is what others then see.
contract YinNames is Nft {
    struct Name {
        address owner;
        uint40 until; // paid up to this time
        uint48 place; // in the owner's list
        address target; // what it stands for
        uint40 since;
        string label; // without the .yin, at most 31 characters, so it takes one slot
    }

    uint256 public constant LONGEST = 31;
    /// @dev The most years at a time, and ahead.
    uint256 private constant MOST = 10;
    uint256 private constant AHEAD = 100;

    string public constant name = "Yin Names";
    string public constant symbol = "YINNAME";

    // Genesis writes slot 2, and the client reads slots 2 to 7.
    /// @notice How many seconds a year has: 365 days, or less on test networks.
    uint256 public year;
    /// @notice How many names there have been.
    uint256 public count;
    /// @notice The number of a name, by the hash of its label.
    mapping(bytes32 label => uint256 id) public idOf;
    mapping(uint256 id => Name) private names;
    /// @dev Names whose time is over stay in here until somebody else has them.
    mapping(address owner => uint256[]) private lists;
    mapping(address who => uint256 id) private chosen;

    event Registered(uint256 indexed id, address indexed owner, string label, uint256 until);
    event Renewed(uint256 indexed id, uint256 until);
    event TargetSet(uint256 indexed id, address target);
    event Chosen(address indexed who, uint256 indexed id);

    error Taken();
    error WrongTime();

    /// @notice What a year of a name costs. The short ones are rare.
    function priceOf(string memory label) public pure returns (uint256) {
        uint256 length = bytes(label).length;
        return length < 4 ? 100 ether : length == 4 ? 25 ether : 1 ether;
    }

    /// @notice Whether somebody can register it now.
    function isFree(string calldata label) external view returns (bool) {
        _check(label);
        return _isFree(idOf[keccak256(bytes(label))]);
    }

    /// @notice The address that a name stands for, or zero.
    function addressOf(string calldata label) external view returns (address) {
        Name storage n = names[idOf[keccak256(bytes(label))]];
        return block.timestamp < n.until ? n.target : address(0);
    }

    /// @notice The name that an address goes by, such as alice.yin, or nothing.
    function nameOf(address who) external view returns (string memory) {
        uint256 id = chosen[who];
        return _goesBy(who, id) ? string.concat(names[id].label, ".yin") : "";
    }

    function nameInfo(uint256 id)
        external
        view
        returns (string memory label, address owner, address target, uint256 since, uint256 until)
    {
        Name storage n = names[id];
        return (n.label, n.owner, n.target, n.since, n.until);
    }

    /// @notice Registers a free name for the caller, for some years.
    function register(string calldata label, uint256 time) external payable returns (uint256 id) {
        _check(label);
        if (time == 0 || time > MOST) revert WrongTime();
        if (msg.value != time * priceOf(label)) revert WrongPrice();
        bytes32 hash = keccak256(bytes(label));
        id = idOf[hash];
        if (!_isFree(id)) revert Taken();
        Name storage n = names[id];
        if (id == 0) {
            id = ++count;
            idOf[hash] = id;
            n = names[id];
            n.label = label;
        } else {
            address before = n.owner;
            delete approved[id];
            _unlist(before, n.place);
            emit Transfer(before, address(0), id);
        }
        n.until = uint40(block.timestamp + time * year);
        n.since = uint40(block.timestamp);
        _own(n, msg.sender, id);
        emit Transfer(address(0), msg.sender, id);
        emit Registered(id, msg.sender, label, n.until);
        if (!_goesBy(msg.sender, chosen[msg.sender])) _choose(id);
        sendYin(BURN, msg.value);
    }

    /// @notice Adds years to a name. Anybody can pay for that.
    function renew(uint256 id, uint256 time) external payable {
        Name storage n = names[id];
        if (_isFree(id)) revert NoSuchNft();
        if (time == 0 || time > MOST) revert WrongTime();
        if (msg.value != time * priceOf(n.label)) revert WrongPrice();
        uint256 until = n.until + time * year;
        if (until > block.timestamp + AHEAD * year) revert WrongTime();
        n.until = uint40(until);
        emit Renewed(id, until);
        sendYin(BURN, msg.value);
    }

    /// @notice Lets a name stand for another address, or for none.
    function setTarget(uint256 id, address target) external {
        if (ownerOf(id) != msg.sender) revert NotOwner();
        names[id].target = target;
        emit TargetSet(id, target);
    }

    /// @notice Chooses the name that the caller goes by. It has to stand for the
    /// caller. Zero is for none.
    function choose(uint256 id) external {
        if (id != 0 && !_goesBy(msg.sender, id)) revert NotAllowed();
        _choose(id);
    }

    /// @notice The numbers of an owner's names, also of those whose time is over.
    function namesOf(address owner, uint256 from, uint256 most) external view returns (uint256[] memory ids) {
        uint256[] storage list = lists[owner];
        uint256 left = from < list.length ? list.length - from : 0;
        ids = new uint256[](left < most ? left : most);
        for (uint256 i = 0; i < ids.length; i++) ids[i] = list[from + i];
    }

    function balanceOf(address owner) external view returns (uint256) {
        if (owner == address(0)) revert NotOwner();
        return lists[owner].length;
    }

    /// @notice The owner of a name whose time isn't over.
    function ownerOf(uint256 id) public view override returns (address) {
        if (block.timestamp >= names[id].until) revert NoSuchNft();
        return names[id].owner;
    }

    function tokenURI(uint256 id) external view returns (string memory) {
        ownerOf(id);
        string memory full = string.concat(names[id].label, ".yin");
        return jsonLink(
            abi.encodePacked(
                '{"name":"',
                full,
                '","description":"A name on Yin.","image":"data:image/svg+xml;utf8,',
                "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 400 400' font-family='sans-serif' text-anchor='middle'>",
                "<rect width='400' height='400' fill='%23050b14'/><text x='200' y='215' font-size='",
                decimal(bytes(full).length < 14 ? 44 : 640 / bytes(full).length),
                "' fill='%23fa298f'>",
                full,
                '</text></svg>","attributes":[{"trait_type":"Length","value":',
                decimal(bytes(full).length - 4),
                '},{"display_type":"date","trait_type":"Paid until","value":',
                decimal(names[id].until),
                "}]}"
            )
        );
    }

    function _isFree(uint256 id) private view returns (bool) {
        return block.timestamp >= names[id].until + year / 12 || id == 0;
    }

    function _goesBy(address who, uint256 id) private view returns (bool) {
        return names[id].target == who && block.timestamp < names[id].until;
    }

    function _choose(uint256 id) private {
        chosen[msg.sender] = id;
        emit Chosen(msg.sender, id);
    }

    /// @dev Small letters, digits and single hyphens inside.
    function _check(string calldata label) private pure {
        bytes calldata b = bytes(label);
        if (b.length < 3 || b.length > LONGEST) revert BadText();
        bool hyphen = true;
        for (uint256 i = 0; i < b.length; i++) {
            bytes1 c = b[i];
            if (c == "-" ? hyphen : !((c >= "a" && c <= "z") || (c >= "0" && c <= "9"))) revert BadText();
            hyphen = c == "-";
        }
        if (hyphen) revert BadText();
    }

    /// @dev The new owner is also what the name stands for, until they change that.
    function _own(Name storage n, address owner, uint256 id) private {
        (n.owner, n.target, n.place) = (owner, owner, uint48(lists[owner].length));
        lists[owner].push(id);
    }

    function _give(address from, address to, uint256 id) internal override {
        _unlist(from, names[id].place);
        _own(names[id], to, id);
    }

    function _unlist(address owner, uint256 place) private {
        uint256[] storage list = lists[owner];
        uint256 last = list[list.length - 1];
        list[place] = last;
        names[last].place = uint48(place);
        list.pop();
    }
}
