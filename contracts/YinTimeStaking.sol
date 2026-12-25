// SPDX-License-Identifier: LGPL-3.0-or-later
pragma solidity 0.8.26;

interface IERC721Receiver {
    function onERC721Received(address operator, address from, uint256 id, bytes calldata data) external returns (bytes4);
}

/// @title Staking YIN for time: from 1 to 5555 days, and longer pays better.
/// @notice Genesis places this contract at 0x0000000000000000000000000000000000000947.
/// It follows HEX's stakes and shares, without its bonus for large stakes. Each
/// stake is an NFT (ERC-721), so it can be sold or given away before it is over.
/// With YinStaking.sol, a stake can also validate or be lent to a validator.
///
/// The client ends each day by itself: it mints the day's reward, spreads it over
/// the shares, raises the share rate, and lets shares begin and stop to count.
/// For that it reads and writes slots 0 to 14 directly, so their layout is part
/// of consensus.
///
/// All that a day makes, here and with its blocks, is at most 99 millionths of
/// all coins. That is 3.69% in 366 days.
///
/// A stake's `base` is its amount at the share rate of its start, and its units
/// are base * weight(days). With each day the share rate rises by what the
/// longest stakes earned for their base. So whatever a stake pays out buys no
/// more than the same base again, and nobody can gain shares by staking the same
/// coins over and over: see docs/TIME_STAKING.md.
contract YinTimeStaking {
    struct Stake {
        address owner;
        uint40 firstDay; // the first day that pays: the one after the start
        uint16 stakedDays;
        uint40 settledDay; // the day of stakeGoodAccounting, or 0
        uint128 amount; // in wei
        uint128 base; // amount * 1e18 / shareRate, at the start
        uint64 place; // in the owner's list
        uint40 lockedUntil; // the day until which its owner can't give it away, or 0 if it never validated
    }

    uint256 public constant MAX_DAYS = 5555;
    /// @dev The weight of a day. Each further day adds 1, for up to 3640 days,
    /// which is HEX's 20% for each 364 days and its limit of 3 times the shares.
    uint256 public constant WEIGHT_ONE = 1820;
    uint256 public constant BONUS_DAYS = 3640;
    uint256 public constant EARLY_PENALTY_MIN_DAYS = 90;
    uint256 public constant LATE_PENALTY_GRACE_DAYS = 14;
    uint256 public constant LATE_PENALTY_SCALE_DAYS = 700;
    uint256 public constant RATE_ONE = 1e18;
    /// @dev YinStaking.sol, the only one that can lock a stake.
    address private constant VALIDATING = address(0x0946);

    string public constant name = "Yin Time Stake";
    string public constant symbol = "YINTIME";

    // The client writes these. Day 1 begins with the first block.
    uint256 public today;
    uint256 public supply;
    /// @notice What a unit has earned since genesis, in wei * 2^96.
    uint256 public perUnit;
    /// @notice Penalties that go to the stakers.
    uint256 public penaltyPool;
    /// @notice Penalties that the client burns at the end of the day.
    uint256 public burning;
    uint256 public activeUnits;
    /// @notice Units that count from tomorrow on.
    uint256 public pendingUnits;
    /// @notice The price of 10^18 base in wei. It never falls.
    uint256 public shareRate;
    /// @notice Seconds in a day, and when day 0 would have begun.
    uint256 public dayLength;
    uint256 public dayZero;
    /// @notice What a unit earns today if nothing changes, in wei * 2^96.
    uint256 public earning;
    /// @notice What the time stakes can get for today, and what the blocks of today
    /// can still make, which begins at twice as much.
    uint256 public dayPart;
    uint256 public blockPot;
    /// @notice `perUnit` at the beginning of a day.
    mapping(uint256 day => uint256) public perUnitAt;
    /// @notice The units that no longer count from a day on.
    mapping(uint256 day => uint256) public endingUnits;

    /// @notice The coins in open stakes, without what they have earned.
    uint256 public locked;
    uint256 public lastId;
    mapping(uint256 id => Stake) public stakes;
    mapping(address owner => uint256[]) private lists;
    mapping(uint256 id => address) private approved;
    mapping(address owner => mapping(address operator => bool)) public isApprovedForAll;

    event StakeStart(
        uint256 indexed id, address indexed owner, uint256 amount, uint256 units, uint256 firstDay, uint256 stakedDays
    );
    event StakeGoodAccounting(uint256 indexed id, address indexed owner, uint256 payout, uint256 penalty);
    event StakeEnd(uint256 indexed id, address indexed owner, uint256 amount, uint256 payout, uint256 penalty);
    event Transfer(address indexed from, address indexed to, uint256 indexed id);
    event Approval(address indexed owner, address indexed spender, uint256 indexed id);
    event ApprovalForAll(address indexed owner, address indexed operator, bool yes);

    error WrongDays();
    error WrongAmount();
    error NotOwner();
    error NoStake();
    error NotFinished();
    error Finished();
    error AlreadySettled();
    error TransferFailed();
    /// @notice The stake validates, or it has done so and its time isn't over.
    error Locked();

    /// @notice Stakes the coins that come with the call for a number of full days,
    /// which begin tomorrow.
    function stakeStart(uint256 stakedDays) external payable returns (uint256 id) {
        if (stakedDays == 0 || stakedDays > MAX_DAYS) revert WrongDays();
        if (msg.value > type(uint128).max) revert WrongAmount();
        // The rate is never below 10^18, so the base is never above the amount.
        uint256 base = msg.value * RATE_ONE / shareRate;
        if (base == 0) revert WrongAmount();
        uint256 units = base * weight(stakedDays);
        uint256 firstDay = today + 1;
        pendingUnits += units;
        endingUnits[firstDay + stakedDays] += units;
        locked += msg.value;
        id = ++lastId;
        stakes[id] =
            Stake(msg.sender, uint40(firstDay), uint16(stakedDays), 0, uint128(msg.value), uint128(base), 0, 0);
        _list(msg.sender, id);
        emit Transfer(address(0), msg.sender, id);
        emit StakeStart(id, msg.sender, msg.value, units, firstDay, stakedDays);
    }

    /// @notice Closes a stake and pays out what `stakeValue` says. Before its last
    /// day is over, that costs a penalty, and a stake that has validated can't
    /// end early at all.
    function stakeEnd(uint256 id) external returns (uint256 back) {
        Stake memory s = stakes[id];
        if (s.owner != msg.sender) revert NotOwner();
        uint256 end = uint256(s.firstDay) + s.stakedDays;
        if (today < end && s.lockedUntil != 0) revert Locked();
        uint256 payout;
        uint256 penalty;
        (back, payout, penalty) = _value(s);
        if (today < end) {
            uint256 units = s.base * weight(s.stakedDays);
            endingUnits[end] -= units;
            if (today < s.firstDay) pendingUnits -= units;
            else activeUnits -= units;
        }
        if (s.settledDay == 0) _share(penalty);
        locked -= s.amount;
        _unlist(msg.sender, s.place);
        delete stakes[id];
        delete approved[id];

        emit Transfer(msg.sender, address(0), id);
        emit StakeEnd(id, msg.sender, s.amount, payout, penalty);
        if (back != 0) {
            (bool ok, ) = msg.sender.call{value: back}("");
            if (!ok) revert TransferFailed();
        }
    }

    /// @notice Stops the penalty for ending a finished stake late. Anyone may call
    /// this for anyone. The coins stay here until the owner ends the stake.
    function stakeGoodAccounting(uint256 id) external {
        Stake memory s = stakes[id];
        if (s.owner == address(0)) revert NoStake();
        if (s.settledDay != 0) revert AlreadySettled();
        if (today < uint256(s.firstDay) + s.stakedDays) revert NotFinished();
        (, uint256 payout, uint256 penalty) = _value(s);
        stakes[id].settledDay = uint40(today);
        _share(penalty);
        emit StakeGoodAccounting(id, s.owner, payout, penalty);
    }

    /// @notice What ending a stake pays now: its amount and its payout, less the
    /// penalty.
    function stakeValue(uint256 id) external view returns (uint256 back, uint256 payout, uint256 penalty) {
        Stake memory s = stakes[id];
        if (s.owner == address(0)) revert NoStake();
        return _value(s);
    }

    /// @notice Up to `most` of the owner's stakes. Their order changes when one goes.
    function stakeIds(address owner, uint256 from, uint256 most) external view returns (uint256[] memory ids) {
        uint256[] storage list = lists[owner];
        uint256 n = from < list.length ? list.length - from : 0;
        ids = new uint256[](n < most ? n : most);
        for (uint256 i = 0; i < ids.length; i++) ids[i] = list[from + i];
    }

    /// @notice Longer pays better: 1820 for a day, and 5460 from 3641 days on.
    function weight(uint256 stakedDays) public pure returns (uint256) {
        uint256 extra = stakedDays - 1;
        return WEIGHT_ONE + (extra < BONUS_DAYS ? extra : BONUS_DAYS);
    }

    // Validating

    /// @notice YinStaking.sol locks a stake that begins to validate. From then on
    /// it can't end early, or people would take the block rewards of a long stake
    /// and leave.
    function lock(uint256 id, address owner)
        external
        returns (uint256 amount, uint256 stakedDays, uint256 end, uint256 units)
    {
        Stake storage s = stakes[id];
        if (msg.sender != VALIDATING || s.owner != owner) revert NotOwner();
        stakedDays = s.stakedDays;
        end = s.firstDay + stakedDays;
        if (today >= end) revert Finished();
        if (today < s.lockedUntil) revert Locked();
        s.lockedUntil = uint40(end);
        delete approved[id];
        return (s.amount, stakedDays, end, s.base * weight(stakedDays));
    }

    /// @notice From this day on, the stake can change hands or validate again.
    function unlock(uint256 id, uint256 day) external {
        if (msg.sender != VALIDATING) revert NotOwner();
        Stake storage s = stakes[id];
        if (day < s.lockedUntil) s.lockedUntil = uint40(day);
    }

    // ERC-721

    function balanceOf(address owner) external view returns (uint256) {
        if (owner == address(0)) revert NotOwner();
        return lists[owner].length;
    }

    function ownerOf(uint256 id) public view returns (address owner) {
        owner = stakes[id].owner;
        if (owner == address(0)) revert NoStake();
    }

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

    /// @notice Gives the stake, with all that it has earned and will earn, to
    /// somebody else. That works at any time except while it validates.
    function transferFrom(address from, address to, uint256 id) public {
        Stake storage s = stakes[id];
        address owner = ownerOf(id);
        if (owner != from || to == address(0)) revert NotOwner();
        if (msg.sender != owner && msg.sender != approved[id] && !isApprovedForAll[owner][msg.sender]) {
            revert NotOwner();
        }
        if (today < s.lockedUntil) revert Locked();
        delete approved[id];
        _unlist(from, s.place);
        s.owner = to;
        _list(to, id);
        emit Transfer(from, to, id);
    }

    function safeTransferFrom(address from, address to, uint256 id) external {
        safeTransferFrom(from, to, id, "");
    }

    function safeTransferFrom(address from, address to, uint256 id, bytes memory data) public {
        transferFrom(from, to, id);
        if (to.code.length != 0) {
            if (
                IERC721Receiver(to).onERC721Received(msg.sender, from, id, data)
                    != IERC721Receiver.onERC721Received.selector
            ) revert TransferFailed();
        }
    }

    function supportsInterface(bytes4 id) external pure returns (bool) {
        return id == 0x01ffc9a7 || id == 0x80ac58cd || id == 0x5b5e139f;
    }

    /// @notice The stake as JSON with a picture, which needs no server.
    function tokenURI(uint256 id) external view returns (string memory) {
        ownerOf(id);
        Stake memory s = stakes[id];
        string memory length = _decimal(s.stakedDays);
        string memory coins = _decimal(s.amount / 1 ether);
        bytes memory picture = abi.encodePacked(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 200 200' font-family='sans-serif' text-anchor='middle'>",
            "<rect width='200' height='200' fill='%23e0ac52'/><circle cx='100' cy='75' r='45' fill='%23fff'/>",
            "<path d='M100 30a45 45 0 0 0 0 90z' fill='%2314150f'/><text x='100' y='150' font-size='20'>",
            length,
            " days</text><text x='100' y='176' font-size='16'>",
            coins,
            " YIN</text></svg>"
        );
        return string(
            abi.encodePacked(
                "data:application/json;utf8,{\"name\":\"Yin Time Stake %23",
                _decimal(id),
                "\",\"description\":\"YIN that is staked for time. Its owner gets the coins and what they earn.\",\"image\":\"data:image/svg+xml;utf8,",
                picture,
                "\",\"attributes\":[{\"trait_type\":\"Days\",\"value\":",
                length,
                "},{\"trait_type\":\"YIN\",\"value\":",
                coins,
                "},{\"trait_type\":\"Last day\",\"value\":",
                _decimal(uint256(s.firstDay) + s.stakedDays - 1),
                "}]}"
            )
        );
    }

    function _decimal(uint256 v) private pure returns (string memory) {
        uint256 digits = 1;
        for (uint256 rest = v / 10; rest != 0; rest /= 10) digits++;
        bytes memory out = new bytes(digits);
        for (uint256 i = digits; i != 0; v /= 10) out[--i] = bytes1(uint8(48 + v % 10));
        return string(out);
    }

    function _list(address owner, uint256 id) private {
        stakes[id].place = uint64(lists[owner].length);
        lists[owner].push(id);
    }

    function _unlist(address owner, uint256 place) private {
        uint256[] storage list = lists[owner];
        uint256 last = list[list.length - 1];
        list[place] = last;
        stakes[last].place = uint64(place);
        list.pop();
    }

    /// @dev Half of a penalty goes to the other stakers. HEX gives the other half
    /// to the address of its origin. Here it is burned.
    function _share(uint256 penalty) private {
        if (penalty == 0) return;
        burning += penalty / 2;
        penaltyPool += penalty - penalty / 2;
    }

    function _earned(uint256 units, uint256 from, uint256 to) private view returns (uint256) {
        return units * (perUnitAt[to] - perUnitAt[from]) >> 96;
    }

    function _value(Stake memory s) private view returns (uint256 back, uint256 payout, uint256 penalty) {
        uint256 first = s.firstDay;
        uint256 end = first + s.stakedDays;
        // Until the first day begins, a stake can be taken back.
        if (today < first) return (s.amount, 0, 0);
        uint256 units = s.base * weight(s.stakedDays);
        if (today >= end) {
            payout = _earned(units, first, end);
            back = s.amount + payout;
            uint256 closed = s.settledDay != 0 ? s.settledDay : today;
            uint256 free = end + LATE_PENALTY_GRACE_DAYS;
            if (closed > free) penalty = back * (closed - free) / LATE_PENALTY_SCALE_DAYS;
        } else {
            uint256 served = today - first;
            uint256 lost = (uint256(s.stakedDays) + 1) / 2;
            if (lost < EARLY_PENALTY_MIN_DAYS) lost = EARLY_PENALTY_MIN_DAYS;
            payout = _earned(units, first, today);
            back = s.amount + payout;
            if (served == 0) {
                penalty = units * earning * lost >> 96;
            } else if (lost <= served) {
                penalty = _earned(units, first, first + lost);
            } else {
                penalty = payout * lost / served;
            }
        }
        if (penalty > back) penalty = back;
        back -= penalty;
    }
}
