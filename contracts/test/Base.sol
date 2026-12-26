// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import "../exchange/Addresses.sol";
import {AsymmetricalFactory} from "../exchange/Asymmetrical.sol";
import {AsymmetricalPool} from "../exchange/AsymmetricalPool.sol";
import {YinPositions} from "../exchange/Positions.sol";
import {YinQuoter} from "../exchange/Quoter.sol";
import {YinRouter} from "../exchange/Router.sol";
import {SymmetricalFactory, SymmetricalPool} from "../exchange/Symmetrical.sol";
import {WrappedYin} from "../exchange/WrappedYin.sol";
import {YinBurn} from "../exchange/YinBurn.sol";

interface Vm {
    function etch(address at, bytes calldata code) external;
    function deal(address who, uint256 amount) external;
    function store(address at, bytes32 slot, bytes32 value) external;
    function load(address at, bytes32 slot) external view returns (bytes32);
    function setNonceUnsafe(address who, uint64 nonce) external;
    function prank(address who) external;
    function startPrank(address who) external;
    function stopPrank() external;
    function warp(uint256 time) external;
    function roll(uint256 number) external;
    function fee(uint256 baseFee) external;
    function expectRevert() external;
    function expectRevert(bytes4 why) external;
    function assume(bool ok) external pure;
    function getDeployedCode(string calldata what) external view returns (bytes memory);
    function snapshotState() external returns (uint256);
    function revertToState(uint256 id) external returns (bool);
}

contract Token {
    string public symbol;
    uint8 public constant decimals = 18;
    uint256 public totalSupply;
    mapping(address => uint256) public balanceOf;
    mapping(address => mapping(address => uint256)) public allowance;

    constructor(string memory s) {
        symbol = s;
    }

    function mint(address to, uint256 amount) external {
        totalSupply += amount;
        balanceOf[to] += amount;
    }

    function approve(address spender, uint256 amount) external returns (bool) {
        allowance[msg.sender][spender] = amount;
        return true;
    }

    function transfer(address to, uint256 amount) external returns (bool) {
        _shift(msg.sender, to, amount);
        return true;
    }

    function transferFrom(address from, address to, uint256 amount) external returns (bool) {
        allowance[from][msg.sender] -= amount;
        _shift(from, to, amount);
        return true;
    }

    function _shift(address from, address to, uint256 amount) internal virtual {
        balanceOf[from] -= amount;
        balanceOf[to] += amount;
    }
}

/// @dev The exchange as genesis places it.
abstract contract Base {
    Vm internal constant vm = Vm(address(uint160(uint256(keccak256("hevm cheat code")))));
    address internal constant CLIENT = 0xffffFFFfFFffffffffffffffFfFFFfffFFFfFFfE;

    YinBurn internal constant burner = YinBurn(payable(BURN));
    WrappedYin internal constant wyin = WrappedYin(payable(WYIN));
    SymmetricalFactory internal constant symmetrical = SymmetricalFactory(SYMMETRICAL);
    AsymmetricalFactory internal constant asymmetrical = AsymmetricalFactory(ASYMMETRICAL);
    YinRouter internal constant router = YinRouter(payable(address(0x094c)));
    YinPositions internal constant nft = YinPositions(payable(address(0x094d)));
    YinQuoter internal constant quoter = YinQuoter(address(0x094e));

    uint160 internal constant ONE = 2 ** 96;
    Token internal a;
    Token internal b;

    receive() external payable {}

    function setUp() public virtual {
        vm.etch(BURN, vm.getDeployedCode("YinBurn.sol:YinBurn"));
        vm.etch(WYIN, vm.getDeployedCode("WrappedYin.sol:WrappedYin"));
        vm.etch(SYMMETRICAL, vm.getDeployedCode("Symmetrical.sol:SymmetricalFactory"));
        vm.etch(ASYMMETRICAL, vm.getDeployedCode("Asymmetrical.sol:AsymmetricalFactory"));
        vm.etch(address(router), vm.getDeployedCode("Router.sol:YinRouter"));
        vm.etch(address(nft), vm.getDeployedCode("Positions.sol:YinPositions"));
        vm.etch(address(quoter), vm.getDeployedCode("Quoter.sol:YinQuoter"));
        vm.warp(1_800_000_000);
        vm.deal(address(this), 1e30);
        (a, b) = (new Token("A"), new Token("B"));
        if (address(a) > address(b)) (a, b) = (b, a);
        _fund(a);
        _fund(b);
    }

    function _fund(Token t) internal {
        t.mint(address(this), 1e36);
        t.approve(address(router), type(uint256).max);
        t.approve(address(nft), type(uint256).max);
    }

    function check(bool ok, string memory what) internal pure {
        require(ok, what);
    }

    function same(uint256 x, uint256 y, string memory what) internal pure {
        if (x != y) revert(string.concat(what, ": ", _text(x), " is not ", _text(y)));
    }

    function _text(uint256 v) internal pure returns (string memory) {
        if (v == 0) return "0";
        bytes memory out;
        for (; v != 0; v /= 10) out = abi.encodePacked(uint8(48 + v % 10), out);
        return string(out);
    }

    function within(uint256 x, uint256 low, uint256 high) internal pure returns (uint256) {
        return low + x % (high - low + 1);
    }

    /// @dev What the node does after the transactions of a block. Returns what it burned.
    function endBlock() internal returns (uint256 gone) {
        vm.prank(CLIENT);
        burner.work();
        gone = BURN.balance;
        vm.deal(BURN, 0);
        vm.roll(block.number + 1);
        vm.warp(block.timestamp + 12);
    }

    function addSymmetrical(address x, address y, uint256 amountX, uint256 amountY) internal returns (SymmetricalPool) {
        router.addLiquidity{value: x == address(0) ? amountX : 0}(
            YinRouter.Liquidity(x, y, amountX, amountY, 0, 0, address(this), block.timestamp)
        );
        return SymmetricalPool(symmetrical.getPair(x == address(0) ? WYIN : x, y));
    }

    function addAsymmetrical(address x, address y, uint24 fee, int24 low, int24 high, uint256 amountX, uint256 amountY)
        internal
        returns (uint256 id, AsymmetricalPool pool)
    {
        bool native = x == address(0);
        if (native) x = WYIN;
        (id, , ) = nft.mint{value: native ? amountX : 0}(
            YinPositions.Mint(x, y, fee, low, high, amountX, amountY, 0, 0, address(this), block.timestamp, ONE)
        );
        pool = AsymmetricalPool(asymmetrical.getPool(x, y, fee));
    }

    function swap(bool exactIn, address x, address y, bytes memory path, uint256 amount, uint256 limit)
        internal
        returns (uint256)
    {
        YinRouter.Part[] memory parts = new YinRouter.Part[](1);
        parts[0] = YinRouter.Part(amount, path);
        YinRouter.Swap memory s = YinRouter.Swap(x, y, parts, limit, address(this), block.timestamp);
        uint256 value = x != address(0) ? 0 : exactIn ? amount : limit;
        return exactIn ? router.swapIn{value: value}(s) : router.swapOut{value: value}(s);
    }
}
