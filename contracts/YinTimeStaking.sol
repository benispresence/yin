// SPDX-License-Identifier: LGPL-3.0-or-later
pragma solidity 0.8.26;

/// @title Staking YIN for time: from 1 to 5555 days, and longer pays better.
/// @notice Genesis places this contract at 0x0000000000000000000000000000000000000947.
/// It follows HEX's stakes and shares, without its bonus for large stakes. The
/// client ends each day by itself: it mints the day's reward, spreads it over
/// the shares, raises the share rate, and lets shares begin and stop to count.
/// For that it reads and writes slots 0 to 11 directly, so their layout is part
/// of consensus.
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
        uint256 place; // in the owner's list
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

    // The client writes these. Days count from genesis.
    uint256 public today;
    uint256 public supply;
    /// @notice What a unit has earned since genesis, in wei * 2^96.
    uint256 public perUnit;
    /// @notice Penalties that go to the stakers at the end of the day.
    uint256 public penaltyPool;
    /// @notice Penalties that the client burns at the end of the day.
    uint256 public burning;
    uint256 public activeUnits;
    /// @notice Units that count from tomorrow on.
    uint256 public pendingUnits;
    /// @notice The price of 10^18 base in wei. It never falls.
    uint256 public shareRate;
    /// @notice Seconds in a day, and when day 0 began. They never change.
    uint256 public dayLength;
    uint256 public dayZero;
    /// @notice `perUnit` at the beginning of a day.
    mapping(uint256 day => uint256) public perUnitAt;
    /// @notice The units that no longer count from a day on.
    mapping(uint256 day => uint256) public endingUnits;

    /// @notice The coins in open stakes, without what they have earned.
    uint256 public locked;
    uint256 public lastId;
    mapping(uint256 id => Stake) public stakes;
    mapping(address owner => uint256[]) private lists;

    event StakeStart(
        uint256 indexed id, address indexed owner, uint256 amount, uint256 units, uint256 firstDay, uint256 stakedDays
    );
    event StakeGoodAccounting(uint256 indexed id, address indexed owner, uint256 payout, uint256 penalty);
    event StakeEnd(uint256 indexed id, address indexed owner, uint256 amount, uint256 payout, uint256 penalty);

    error WrongDays();
    error WrongAmount();
    error NotOwner();
    error NoStake();
    error NotFinished();
    error AlreadySettled();
    error TransferFailed();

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
        uint256[] storage list = lists[msg.sender];
        stakes[id] = Stake(
            msg.sender, uint40(firstDay), uint16(stakedDays), 0, uint128(msg.value), uint128(base), list.length
        );
        list.push(id);
        emit StakeStart(id, msg.sender, msg.value, units, firstDay, stakedDays);
    }

    /// @notice Closes a stake and pays out what `stakeValue` says. Before its last
    /// day is over, that costs a penalty.
    function stakeEnd(uint256 id) external returns (uint256 back) {
        Stake memory s = stakes[id];
        if (s.owner != msg.sender) revert NotOwner();
        uint256 payout;
        uint256 penalty;
        (back, payout, penalty) = _value(s);
        uint256 end = uint256(s.firstDay) + s.stakedDays;
        if (today < end) {
            uint256 units = s.base * weight(s.stakedDays);
            endingUnits[end] -= units;
            if (today < s.firstDay) pendingUnits -= units;
            else activeUnits -= units;
        }
        if (s.settledDay == 0) _share(penalty);
        locked -= s.amount;

        uint256[] storage list = lists[msg.sender];
        uint256 last = list[list.length - 1];
        list[s.place] = last;
        stakes[last].place = s.place;
        list.pop();
        delete stakes[id];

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

    function stakeCount(address owner) external view returns (uint256) {
        return lists[owner].length;
    }

    /// @notice Up to `most` of the owner's stakes. Their order changes when one ends.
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

    /// @notice The reward of a day: 3.69% of the supply for each 364 days, as in HEX.
    function dailyReward() public view returns (uint256) {
        return supply * 10000 / 100448995;
    }

    /// @notice Units that always count and belong to nobody: what a tenth of the
    /// supply buys for one day. The client doesn't mint their part of the reward.
    /// So less is minted when few stake, and a day never pays more than 0.1% to
    /// the shortest stakes and 0.3% to the longest, even if nobody else stakes.
    function reserveUnits() public view returns (uint256) {
        return supply * RATE_ONE / 10 / shareRate * WEIGHT_ONE;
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
                penalty = (dailyReward() + penaltyPool) * units / (activeUnits + reserveUnits()) * lost;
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
