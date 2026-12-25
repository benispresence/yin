// SPDX-License-Identifier: LGPL-3.0-or-later
pragma solidity 0.8.26;

interface IYinTimeStaking {
    function today() external view returns (uint256);
    function lock(uint256 id, address owner)
        external
        returns (uint256 amount, uint256 stakedDays, uint256 end, uint256 units);
    function unlock(uint256 id, uint256 day) external;
}

/// @title Yin's proof-of-stake validators.
/// @notice Genesis places this contract at 0x0000000000000000000000000000000000000946.
/// To validate, somebody puts a time stake (an NFT of YinTimeStaking.sol) behind a
/// key, and a bond on top of at least a quarter of the staked amount. Others can
/// lend their time stakes to that validator, each with a bond of its own.
///
/// - Votes and turns go by the bonds. Block rewards go by the time stakes' shares.
/// - If the validator breaks a rule, all bonds behind it are burned. The time
///   stakes themselves are never touched.
/// - Everything begins and ends at the start of a day, and two days after it was
///   asked for. So all nodes know a day's validators a day ahead.
///
/// The client pays in, burns and shares out what blocks make, and it reads and
/// writes the marked fields straight in storage. So the layout is part of
/// consensus.
contract YinStaking {
    struct Validator {
        address operator;
        uint16 fee; // of the lenders' and its own rewards, in hundredths of a percent
        uint40 until; // the first day on which it no longer acts
        uint40 slashed; // client: the day on which it was slashed, or 0
        uint128 bond; // client: the bonds that vote today
        uint128 risk; // client: the bonds that can still be burned
        uint256 units; // client: the units that earn today
        uint256 perUnit; // client: what a unit has earned here, in wei * 2^96
        uint256 fees; // client: what the operator can claim
        bytes32 keyHash; // keccak256 of the 40-byte leanSPHINCS public key and the operator's address
        uint256 founder; // the operator's own time stake
    }

    /// @dev What begins or ends for a validator with a day.
    struct Change {
        uint128 bondIn;
        uint128 bondOut;
        uint128 unitsIn;
        uint128 unitsOut;
        uint128 release; // bonds that can no longer be burned
        bool listed;
    }

    struct Position {
        address owner;
        uint32 validator;
        uint40 first; // the first day that counts
        uint128 bond;
        uint128 units;
        uint256 from; // `perUnit` up to which it was paid
        uint40 last; // the first day that no longer counts
        uint64 place; // in the owner's list
    }

    IYinTimeStaking private constant TIME = IYinTimeStaking(address(0x0947));
    /// @notice A time stake must be for this many days to validate.
    uint256 public constant MIN_DAYS = 364;
    /// @notice The bond is at least one part in 4 of the staked amount.
    uint256 public constant BOND_PART = 4;
    /// @notice The least bond of an operator.
    uint256 public constant MIN_BOND = 32 ether;
    /// @notice Days until something begins or ends.
    uint256 public constant DELAY = 2;
    /// @notice Days after the end in which a bond can still be burned.
    uint256 public constant RELEASE = 7;

    /// @notice client: rewards of proof-of-stake blocks since the last checkpoint.
    uint256 public pot;
    /// @notice client: what the votes for the latest four checkpoints can still
    /// earn. What is left after that is burned.
    uint256[4] public owed;
    /// @notice The last day of `listed` with an entry.
    uint256 public lastChange;
    Validator[] public validators;
    mapping(uint256 validator => mapping(uint256 day => Change)) public changes;
    /// @notice The validators for whom something changes with a day.
    mapping(uint256 day => uint256[]) public listed;
    /// @notice client: `perUnit` of a validator at the beginning of a listed day.
    mapping(uint256 validator => mapping(uint256 day => uint256)) public perUnitAt;
    mapping(uint256 id => Position) public positions;
    /// @notice Time stakes of slashed operators, which never validate again.
    mapping(uint256 id => bool) public banned;
    mapping(address owner => uint256[]) private lists;

    event Registered(uint256 indexed validator, address indexed operator, bytes32 keyHash, uint256 fee);
    event Joined(uint256 indexed validator, uint256 indexed id, address indexed owner, uint256 bond, uint256 firstDay);
    event Left(uint256 indexed validator, uint256 indexed id, uint256 lastDay);
    event Claimed(uint256 indexed validator, uint256 indexed id, address indexed owner, uint256 amount);
    event Withdrawn(uint256 indexed validator, uint256 indexed id, address indexed owner, uint256 bond, uint256 lost);

    error NoKey();
    error WrongFee();
    error BondTooSmall();
    error StakeTooShort();
    error Banned();
    error Closed();
    error NotOwner();
    error NotYet();
    error TransferFailed();

    function count() external view returns (uint256) {
        return validators.length;
    }

    /// @notice Begins a validator with the caller's time stake `id` and the coins of
    /// the call as its bond. `keyHash` covers the key that it signs with and the
    /// caller, so nobody else can use that key's name. The fee can never change.
    function register(bytes32 keyHash, uint256 fee, uint256 id) external payable returns (uint256 validator) {
        if (keyHash == bytes32(0)) revert NoKey();
        if (fee > 10000) revert WrongFee();
        if (msg.value < MIN_BOND) revert BondTooSmall();
        validator = validators.length;
        if (validator >= type(uint32).max) revert Closed();
        validators.push(Validator(msg.sender, uint16(fee), type(uint40).max, 0, 0, 0, 0, 0, 0, keyHash, id));
        emit Registered(validator, msg.sender, keyHash, fee);
        validators[validator].until = uint40(_enter(validator, id));
    }

    /// @notice Lends the caller's time stake `id` to a validator, with the coins of
    /// the call as its bond. The bond is burned if that validator breaks a rule.
    function join(uint256 validator, uint256 id) external payable {
        Validator storage v = validators[validator];
        if (v.slashed != 0 || TIME.today() + DELAY >= v.until) revert Closed();
        _enter(validator, id);
    }

    /// @notice Stops validating with a time stake, two days from now. If it is the
    /// operator's own, the validator closes for everybody.
    function leave(uint256 id) external {
        Position storage p = positions[id];
        if (p.owner != msg.sender) revert NotOwner();
        Validator storage v = validators[p.validator];
        uint256 last = TIME.today() + DELAY;
        if (v.slashed != 0 || last >= p.last || last >= v.until) revert Closed();
        Change storage old = changes[p.validator][p.last];
        old.bondOut -= p.bond;
        old.unitsOut -= p.units;
        changes[p.validator][p.last + RELEASE].release -= p.bond;
        _exit(p, last);
        if (v.founder == id) v.until = uint40(last);
        emit Left(p.validator, id, last);
    }

    /// @notice Up to `most` of the owner's positions. Their order changes when one
    /// goes.
    function positionIds(address owner, uint256 from, uint256 most) external view returns (uint256[] memory ids) {
        uint256[] storage list = lists[owner];
        uint256 n = from < list.length ? list.length - from : 0;
        ids = new uint256[](n < most ? n : most);
        for (uint256 i = 0; i < ids.length; i++) ids[i] = list[from + i];
    }

    /// @notice What a time stake has earned by validating and not claimed yet. For
    /// the operator's own, the fees are included.
    function earned(uint256 id) public view returns (uint256 amount) {
        Position storage p = positions[id];
        if (p.owner == address(0)) return 0;
        (uint256 from, uint256 to) = _span(p, validators[p.validator]);
        amount = uint256(p.units) * (to - from) >> 96;
        if (validators[p.validator].founder == id) amount += validators[p.validator].fees;
    }

    /// @notice Pays out what `earned` says. That works at any time.
    function claim(uint256 id) external returns (uint256 amount) {
        if (positions[id].owner != msg.sender) revert NotOwner();
        amount = _settle(id);
        _pay(amount);
    }

    /// @notice Whether the bond of a time stake is burned, and from which day on it
    /// can be withdrawn.
    function bondState(uint256 id) public view returns (bool lost, uint256 free) {
        Position storage p = positions[id];
        Validator storage v = validators[p.validator];
        uint256 slashed = v.slashed;
        // It never began if the validator closed before, or was slashed before.
        if (p.first >= v.until || (slashed != 0 && slashed < p.first)) return (false, 0);
        free = _min(p.last, v.until) + RELEASE;
        lost = slashed != 0 && slashed < free;
        if (lost) free = 0;
    }

    /// @notice Gives back the bond, seven days after the last one that counted, and
    /// with it all that is unclaimed. After a slashing there is no need to wait.
    /// From then on the time stake can change hands or validate again.
    function withdraw(uint256 id) external {
        Position memory p = positions[id];
        if (p.owner != msg.sender) revert NotOwner();
        uint256 today = TIME.today();
        (bool lost, uint256 free) = bondState(id);
        if (today < free) revert NotYet();
        uint256 amount = _settle(id);
        if (lost && validators[p.validator].founder == id) banned[id] = true;
        uint256[] storage list = lists[msg.sender];
        uint256 moved = list[list.length - 1];
        list[p.place] = moved;
        positions[moved].place = p.place;
        list.pop();
        delete positions[id];
        TIME.unlock(id, today);
        emit Withdrawn(p.validator, id, msg.sender, lost ? 0 : p.bond, lost ? p.bond : 0);
        _pay(lost ? amount : amount + p.bond);
    }

    function _enter(uint256 validator, uint256 id) private returns (uint256 end) {
        if (positions[id].owner != address(0)) revert Closed();
        if (banned[id]) revert Banned();
        (uint256 amount, uint256 stakedDays, uint256 last, uint256 units) = TIME.lock(id, msg.sender);
        uint256 first = TIME.today() + DELAY;
        if (stakedDays < MIN_DAYS) revert StakeTooShort();
        if (first >= last) revert Closed();
        if (msg.value > type(uint128).max || units > type(uint128).max) revert Closed();
        if (msg.value * BOND_PART < amount) revert BondTooSmall();
        Position storage p = positions[id];
        p.owner = msg.sender;
        p.validator = uint32(validator);
        p.first = uint40(first);
        p.bond = uint128(msg.value);
        p.units = uint128(units);
        p.place = uint64(lists[msg.sender].length);
        lists[msg.sender].push(id);
        Change storage c = _change(validator, first);
        c.bondIn += p.bond;
        c.unitsIn += p.units;
        _exit(p, last);
        emit Joined(validator, id, msg.sender, msg.value, first);
        return last;
    }

    function _exit(Position storage p, uint256 last) private {
        p.last = uint40(last);
        Change storage c = _change(p.validator, last);
        c.bondOut += p.bond;
        c.unitsOut += p.units;
        _change(p.validator, last + RELEASE).release += p.bond;
    }

    function _change(uint256 validator, uint256 day) private returns (Change storage c) {
        c = changes[validator][day];
        if (!c.listed) {
            c.listed = true;
            listed[day].push(validator);
            if (day > lastChange) lastChange = day;
        }
    }

    function _min(uint256 a, uint256 b) private pure returns (uint256) {
        return a < b ? a : b;
    }

    /// @dev From where to where the validator's `perUnit` counts for a position.
    function _span(Position storage p, Validator storage v) private view returns (uint256 from, uint256 to) {
        uint256 today = TIME.today();
        uint256 stop = _min(p.last, v.until);
        uint256 slashed = v.slashed;
        if (today < p.first || p.first >= stop || (slashed != 0 && slashed < p.first)) return (p.from, p.from);
        from = p.from != 0 ? p.from : perUnitAt[p.validator][p.first];
        bool stopped = today >= stop && (slashed == 0 || slashed >= stop);
        to = stopped ? perUnitAt[p.validator][stop] : v.perUnit;
    }

    function _settle(uint256 id) private returns (uint256 amount) {
        Position storage p = positions[id];
        Validator storage v = validators[p.validator];
        amount = earned(id);
        (, p.from) = _span(p, v);
        if (v.founder == id) v.fees = 0;
        if (amount != 0) emit Claimed(p.validator, id, msg.sender, amount);
    }

    function _pay(uint256 amount) private {
        if (amount == 0) return;
        (bool ok, ) = msg.sender.call{value: amount}("");
        if (!ok) revert TransferFailed();
    }
}
