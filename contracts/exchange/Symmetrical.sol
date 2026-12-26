// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

import "./Addresses.sol";

interface ISymmetricalCallee {
    function uniswapV2Call(address sender, uint256 amount0, uint256 amount1, bytes calldata data) external;
}

/// @title Symmetrical liquidity: both tokens in equal value, at every price.
/// @notice This is Uniswap v2's pool (GPL-3.0) with PulseX's fee: 0.29% of what
/// comes in, of which 0.22% stays with the liquidity. Uniswap and PulseX turn
/// the rest into liquidity for an address that somebody owns. Here nobody gets
/// it: 0.07% is burned with every swap. A pool with YIN takes it in YIN.
/// The functions are those of Uniswap v2, without `permit`, which needs
/// signatures that Yin doesn't have.
contract SymmetricalPool {
    string public constant name = "Yin Symmetrical Liquidity";
    string public constant symbol = "YSL";
    uint8 public constant decimals = 18;
    uint256 public constant MINIMUM_LIQUIDITY = 1000;
    uint256 public constant FEE = 29; // of 10000
    uint256 public constant BURNED = 7;

    // The client reads slots 0 to 2 for its pages.
    address public token0;
    address public token1;
    uint112 private reserve0;
    uint112 private reserve1;
    uint32 private blockTimestampLast;

    uint256 public price0CumulativeLast;
    uint256 public price1CumulativeLast;
    uint256 public totalSupply;
    mapping(address owner => uint256) public balanceOf;
    mapping(address owner => mapping(address spender => uint256)) public allowance;
    address public immutable factory = msg.sender;
    uint256 private unlocked = 1;

    event Approval(address indexed owner, address indexed spender, uint256 value);
    event Transfer(address indexed from, address indexed to, uint256 value);
    event Mint(address indexed sender, uint256 amount0, uint256 amount1);
    event Burn(address indexed sender, uint256 amount0, uint256 amount1, address indexed to);
    event Swap(
        address indexed sender,
        uint256 amount0In,
        uint256 amount1In,
        uint256 amount0Out,
        uint256 amount1Out,
        address indexed to
    );
    event Sync(uint112 reserve0, uint112 reserve1);

    error NotAllowed();
    error Busy();
    error TooMuch();
    error TooLittle();
    error NoLiquidity();
    /// @notice The product of the reserves would fall.
    error K();

    modifier lock() {
        if (unlocked != 1) revert Busy();
        unlocked = 0;
        _;
        unlocked = 1;
    }

    function initialize(address a, address b) external {
        if (msg.sender != factory) revert NotAllowed();
        (token0, token1) = (a, b);
    }

    function getReserves() public view returns (uint112, uint112, uint32) {
        return (reserve0, reserve1, blockTimestampLast);
    }

    /// @notice Turns the tokens that came in since the last call into liquidity.
    function mint(address to) external lock returns (uint256 liquidity) {
        (uint256 r0, uint256 r1, ) = getReserves();
        uint256 b0 = IERC20(token0).balanceOf(address(this));
        uint256 b1 = IERC20(token1).balanceOf(address(this));
        uint256 amount0 = b0 - r0;
        uint256 amount1 = b1 - r1;
        uint256 total = totalSupply;
        if (total == 0) {
            liquidity = _sqrt(amount0 * amount1);
            if (liquidity <= MINIMUM_LIQUIDITY) revert TooLittle();
            liquidity -= MINIMUM_LIQUIDITY;
            // Nobody can ever take this out, so a share can't become too dear.
            _mint(address(0), MINIMUM_LIQUIDITY);
        } else {
            uint256 by0 = amount0 * total / r0;
            uint256 by1 = amount1 * total / r1;
            liquidity = by0 < by1 ? by0 : by1;
            if (liquidity == 0) revert TooLittle();
        }
        _mint(to, liquidity);
        _update(b0, b1, r0, r1);
        emit Mint(msg.sender, amount0, amount1);
    }

    /// @notice Pays out the liquidity that was sent to this contract.
    function burn(address to) external lock returns (uint256 amount0, uint256 amount1) {
        (uint256 r0, uint256 r1, ) = getReserves();
        (address t0, address t1) = (token0, token1);
        uint256 liquidity = balanceOf[address(this)];
        uint256 total = totalSupply;
        amount0 = liquidity * IERC20(t0).balanceOf(address(this)) / total;
        amount1 = liquidity * IERC20(t1).balanceOf(address(this)) / total;
        if (amount0 == 0 || amount1 == 0) revert TooLittle();
        balanceOf[address(this)] = 0;
        totalSupply = total - liquidity;
        emit Transfer(address(this), address(0), liquidity);
        sendToken(t0, to, amount0);
        sendToken(t1, to, amount1);
        _update(IERC20(t0).balanceOf(address(this)), IERC20(t1).balanceOf(address(this)), r0, r1);
        emit Burn(msg.sender, amount0, amount1, to);
    }

    /// @notice Pays out tokens and checks that enough came in for them.
    function swap(uint256 amount0Out, uint256 amount1Out, address to, bytes calldata data) external lock {
        if (amount0Out == 0 && amount1Out == 0) revert TooLittle();
        (uint256 r0, uint256 r1, ) = getReserves();
        if (amount0Out >= r0 || amount1Out >= r1) revert NoLiquidity();
        (uint256 b0, uint256 b1) = _payOut(amount0Out, amount1Out, to, data);
        uint256 in0 = b0 > r0 - amount0Out ? b0 - (r0 - amount0Out) : 0;
        uint256 in1 = b1 > r1 - amount1Out ? b1 - (r1 - amount1Out) : 0;
        if (in0 == 0 && in1 == 0) revert TooLittle();
        if ((b0 * 10000 - in0 * FEE) * (b1 * 10000 - in1 * FEE) < r0 * r1 * 10000 ** 2) revert K();
        (b0, b1) = _burnFee(b0, b1, in0 * BURNED / 10000, in1 * BURNED / 10000);
        _update(b0, b1, r0, r1);
        emit Swap(msg.sender, in0, in1, amount0Out, amount1Out, to);
    }

    function _payOut(uint256 amount0, uint256 amount1, address to, bytes calldata data)
        private
        returns (uint256, uint256)
    {
        (address t0, address t1) = (token0, token1);
        if (to == t0 || to == t1) revert NotAllowed();
        if (amount0 != 0) sendToken(t0, to, amount0);
        if (amount1 != 0) sendToken(t1, to, amount1);
        if (data.length != 0) ISymmetricalCallee(to).uniswapV2Call(msg.sender, amount0, amount1, data);
        return (IERC20(t0).balanceOf(address(this)), IERC20(t1).balanceOf(address(this)));
    }

    /// @dev Takes the burned part out of the pool. The product of the reserves
    /// stays above what it was: `the_pool_never_shrinks` in verified/proofs.
    function _burnFee(uint256 b0, uint256 b1, uint256 part0, uint256 part1) private returns (uint256, uint256) {
        (address t0, address t1) = (token0, token1);
        if (t0 == WYIN) {
            // The other token's part in YIN, at the price after the swap
            part0 += part1 * b0 / b1;
            if (part0 != 0) burnPart(t0, part0);
            return (b0 - part0, b1);
        }
        if (part0 != 0) {
            burnPart(t0, part0);
            b0 = IERC20(t0).balanceOf(address(this));
        }
        if (part1 != 0) {
            burnPart(t1, part1);
            b1 = IERC20(t1).balanceOf(address(this));
        }
        return (b0, b1);
    }

    /// @notice Gives away what the pool has beyond its reserves.
    function skim(address to) external lock {
        (address t0, address t1) = (token0, token1);
        sendToken(t0, to, IERC20(t0).balanceOf(address(this)) - reserve0);
        sendToken(t1, to, IERC20(t1).balanceOf(address(this)) - reserve1);
    }

    /// @notice Makes the reserves what the pool has.
    function sync() external lock {
        _update(IERC20(token0).balanceOf(address(this)), IERC20(token1).balanceOf(address(this)), reserve0, reserve1);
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
        balanceOf[from] -= value;
        balanceOf[to] += value;
        emit Transfer(from, to, value);
    }

    function _mint(address to, uint256 value) private {
        totalSupply += value;
        balanceOf[to] += value;
        emit Transfer(address(0), to, value);
    }

    /// @dev Sets the reserves, and once per block adds the last price to the sums
    /// from which others can compute an average price.
    function _update(uint256 b0, uint256 b1, uint256 r0, uint256 r1) private {
        if (b0 > type(uint112).max || b1 > type(uint112).max) revert TooMuch();
        uint32 time = uint32(block.timestamp);
        unchecked {
            uint32 passed = time - blockTimestampLast;
            if (passed > 0 && r0 != 0 && r1 != 0) {
                price0CumulativeLast += ((r1 << 112) / r0) * passed;
                price1CumulativeLast += ((r0 << 112) / r1) * passed;
            }
        }
        reserve0 = uint112(b0);
        reserve1 = uint112(b1);
        blockTimestampLast = time;
        emit Sync(uint112(b0), uint112(b1));
    }

    function _sqrt(uint256 y) private pure returns (uint256 z) {
        if (y <= 3) return y == 0 ? 0 : 1;
        z = y;
        uint256 x = y / 2 + 1;
        while (x < z) {
            z = x;
            x = (y / x + x) / 2;
        }
    }
}

/// @title Makes the symmetrical pools, one for each pair of tokens.
/// @notice Genesis places this contract at 0x000000000000000000000000000000000000094A.
contract SymmetricalFactory {
    mapping(address a => mapping(address b => address pool)) public getPair;
    address[] public allPairs;

    event PairCreated(address indexed token0, address indexed token1, address pair, uint256 count);

    error NotAllowed();
    error Exists();

    function allPairsLength() external view returns (uint256) {
        return allPairs.length;
    }

    function createPair(address a, address b) external returns (address pair) {
        (address t0, address t1) = a < b ? (a, b) : (b, a);
        if (t0 == address(0) || t0 == t1 || t1 == WYIN) revert NotAllowed();
        if (getPair[t0][t1] != address(0)) revert Exists();
        pair = address(new SymmetricalPool{salt: keccak256(abi.encodePacked(t0, t1))}());
        SymmetricalPool(pair).initialize(t0, t1);
        getPair[t0][t1] = pair;
        getPair[t1][t0] = pair;
        allPairs.push(pair);
        emit PairCreated(t0, t1, pair, allPairs.length);
    }
}
