// SPDX-License-Identifier: GPL-3.0-or-later
pragma solidity 0.8.26;

// Where genesis places the contracts of the exchange. WYIN sorts before every
// token that can exist, so YIN is `token0` in all of its pools.
address constant BURN = address(0x0948);
address constant WYIN = address(0x0949);
address constant SYMMETRICAL = address(0x094a);
address constant ASYMMETRICAL = address(0x094b);

interface IERC20 {
    function balanceOf(address owner) external view returns (uint256);
    function transfer(address to, uint256 amount) external returns (bool);
    function transferFrom(address from, address to, uint256 amount) external returns (bool);
}

interface IWrappedYin is IERC20 {
    function deposit() external payable;
    function withdraw(uint256 amount) external;
}

interface IYinBurn {
    function note(address token) external;
}

interface ISymmetricalFactory {
    function getPair(address a, address b) external view returns (address);
    function createPair(address a, address b) external returns (address);
}

interface ISymmetricalPool is IERC20 {
    function getReserves() external view returns (uint112, uint112, uint32);
    function price1CumulativeLast() external view returns (uint256);
    function mint(address to) external returns (uint256 liquidity);
    function burn(address to) external returns (uint256 amount0, uint256 amount1);
    function swap(uint256 amount0Out, uint256 amount1Out, address to, bytes calldata data) external;
}

interface IAsymmetricalFactory {
    function getPool(address a, address b, uint24 fee) external view returns (address);
    function createPool(address a, address b, uint24 fee) external returns (address);
}

interface IAsymmetricalPool {
    function token0() external view returns (address);
    function token1() external view returns (address);
    function fee() external view returns (uint24);
    function slot0()
        external
        view
        returns (
            uint160 sqrtPriceX96,
            int24 tick,
            uint16 observationIndex,
            uint16 observationCardinality,
            uint16 observationCardinalityNext,
            uint8 feeProtocol,
            bool unlocked
        );
    function positions(bytes32 key) external view returns (uint128, uint256, uint256, uint128, uint128);
    function initialize(uint160 sqrtPriceX96) external;
    function mint(address recipient, int24 tickLower, int24 tickUpper, uint128 amount, bytes calldata data)
        external
        returns (uint256 amount0, uint256 amount1);
    function burn(int24 tickLower, int24 tickUpper, uint128 amount) external returns (uint256 amount0, uint256 amount1);
    function collect(address recipient, int24 tickLower, int24 tickUpper, uint128 most0, uint128 most1)
        external
        returns (uint128 amount0, uint128 amount1);
    function swap(address recipient, bool zeroForOne, int256 amountSpecified, uint160 sqrtPriceLimitX96, bytes calldata data)
        external
        returns (int256 amount0, int256 amount1);
}

/// @dev Sends a pool's part of a fee to be burned. A token that refuses that
/// can't stop its pool: the part stays there.
function burnPart(address token, uint256 amount) {
    (bool ok, ) = token.call(abi.encodeCall(IERC20.transfer, (BURN, amount)));
    if (ok && token != WYIN) IYinBurn(BURN).note(token);
}

error TransferFailed();

/// @dev Sends tokens of this contract, also those that return nothing.
function sendToken(address token, address to, uint256 amount) {
    _move(token, abi.encodeCall(IERC20.transfer, (to, amount)));
}

/// @dev Takes tokens that their owner lets this contract take.
function takeToken(address token, address from, address to, uint256 amount) {
    _move(token, abi.encodeCall(IERC20.transferFrom, (from, to, amount)));
}

function _move(address token, bytes memory call) {
    (bool ok, bytes memory back) = token.call(call);
    if (!ok || (back.length != 0 && !abi.decode(back, (bool))) || token.code.length == 0) revert TransferFailed();
}

/// @dev Sends YIN that this contract holds as WYIN.
function unwrapTo(address to, uint256 amount) {
    if (amount == 0) return;
    IWrappedYin(WYIN).withdraw(amount);
    sendYin(to, amount);
}

function sendYin(address to, uint256 amount) {
    if (amount == 0) return;
    (bool ok, ) = to.call{value: amount}("");
    if (!ok) revert TransferFailed();
}
