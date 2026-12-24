# Post-quantum cryptography

Every key on Yin is a leanSPHINCS key: accounts, validators' blocks and validators' votes. ECDSA is not in the program at
all, except in a build that runs Ethereum's own tests (`--features ethereum`).

## Accounts

The address of a key is the last 20 bytes of

```
keccak256(0x00000000000000000000000000000000000081a3 || the 40-byte public key)
```

The first part names the scheme, by EIP-8141's address for its verifier. A later scheme would have another one, so its
addresses can't clash with these. Contracts' addresses come from hashes of other lengths.

- **Transactions.** The only type is 6, EIP-8141's frame transaction. The types 0 to 4 are refused with an error that
  says why, and so are EIP-7702 authorizations.
- **Approval.** An account without code approves a transaction if it holds a leanSPHINCS signature by the key that the
  address is the hash of. EIP-8141 does the same with ECDSA.
- **Moving to a new key.** `yin rotate` puts a new key in the account's storage. Both keys have to sign. The old one then
  never works again. The address stays.
- **Deploying.** EIP-8141 has no frame that creates a contract, other than through a factory. Yin's default code has one
  more operation: data that starts with `0xf0` is init code. `msg.sender` is the account, and the contract gets the
  address that Ethereum gives for the same sender and nonce. A transaction can deploy one contract this way.

## What was taken from Ethereum

| Part | Source | In Yin |
|---|---|---|
| leanSPHINCS | go-ethereum `crypto/leansphincs`, master at 1f7f30ac (December 23, 2026) | `src/crypto/leansphincs.rs`, a port. It makes the same signature as geth, byte for byte, on geth's known answer, and agrees with geth's other vectors |
| Frame transactions | EIP-8141, and geth's branch `hegota-devnet-0` (PR #36378) | `src/evm/frames.rs`, `src/tx.rs` |

Both are drafts on Ethereum's side, and neither is live on its main network. Geth's branch was behind the EIP's text in
December 2026. Where they differ, Yin follows the text, which also matches the scheme in geth's master.

Not taken: leanSig with its aggregation proofs, which Ethereum plans for validators. It needs a zero-knowledge virtual
machine. Yin's validators sign with leanSPHINCS instead, which needs no aggregation but limits their number. Yin used
3SF-mini's finality at first and no longer does: see [CONSENSUS.md](CONSENSUS.md#why-not-3sf-mini).

Other differences from the EIP: its ECDSA verifier is missing. There is no state gas (EIP-8037), so state gas limits must
be zero, and creating an account with a frame's value costs 25,000 gas. The set-delegate and vouch operations are
refused. The pool only takes transactions whose sender pays and uses the default code, up to 64 of one account. Blocks
may hold any valid one.

## What a quantum computer could still attack

- **Contracts that check P-256 signatures or BN254 proofs.** Those precompiles are there for Ethereum's contracts, but
  the mathematics behind them falls to a quantum computer. `ecrecover` finds no signer for any input.
- **Addresses are 160 bits long,** as Ethereum's tools need. Finding a key for a given address takes about 2^80 steps of a
  quantum computer, one after another. That is out of reach, but it is less than the signatures themselves offer.
- **Proof of work.** Grover's algorithm gives a limited speedup, and Ethash's memory use makes it hard to gain.

## Keys

A leanSPHINCS key is only safe for a limited number of signatures: 130,687 for an account's key and 33,981,680 for a
validator's. The key file counts them, and is written before each signature is given out. The program refuses to sign if
the count in the file has moved, so two programs can't share one file by mistake. Two copies would still lose count, and
so would a restored backup. After restoring one, move the account to a new key.

Whoever has the file can spend, and without it nobody can. It is not encrypted. Keep a copy offline.
