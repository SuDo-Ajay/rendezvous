# Rendezvous

Private, decentralised matchmaking without simultaneous interaction.

Two people each submit one private bit — _interested_ or not — and learn whether the interest is mutual. Nobody else learns anything. The two people never need to be online at the same time. One can express interest today and the other respond days later.

There is no trusted server. The computation is run by a committee of three other users, chosen by a verifiable lottery rather than appointed. The only shared infrastructure is a public append-only board that stores and relays messages and can read none of what it carries. Everything runs in the browser.

---

## How it works, in one paragraph

Alice and Bob each split their bit into three secret shares and seal one share to each committee member. A committee member alone sees only uniformly random shares and learns nothing. The committee computes the logical AND of the two bits
using a Beaver triple generated with Paillier homomorphic encryption, and seals the three shares of the result back to Alice and Bob, who reconstruct it locally. `1` means mutual interest and `0` means not. The committee never sees either input
or the output. Committees rotate every epoch, drawn by a Chaum–Pedersen DLEQ verifiable lottery so no one can appoint themselves.

---

## Repository layout

```
crates/
  mm-core      field arithmetic, Paillier, the Beaver-triple protocol
  mm-wire      wire formats, ids, HPKE sealing, the sortition VRF
  mm-board     the append-only bulletin-board server
  mm-client    the user and committee engines (sans-IO)
  mm-wasm      the browser bindings over mm-client
  mm-harness   load / benchmark orchestration
web/           the React front-end (talks to mm-wasm in a Web Worker)
```

---

## Prerequisites

- **Rust ≥ 1.85** (`rustup update stable`). Older toolchains cannot build some
  dependencies.
- **Node ≥ 18** (Node 20 recommended) and npm, for the web build.
- **wasm-pack** and the wasm target:
  ```bash
  cargo install wasm-pack
  rustup target add wasm32-unknown-unknown
  ```

### A note on wasm-bindgen versions

`wasm-pack` downloads a prebuilt `wasm-bindgen` binary. On an older Linux (glibc < 2.32) that binary will not run. If the wasm build fails with a `GLIBC_2.3x not found` error, install `wasm-bindgen-cli` from source at the exact version this project pins (it is in `crates/mm-wasm/Cargo.toml`, e.g. `0.2.92`):

```bash
cargo install wasm-bindgen-cli --version 0.2.92
rm -rf ~/.cache/.wasm-pack
```

wasm-pack will then use the version you compiled locally.

---

## Build

Follow these steps:

```bash
# 1. native workspace (board, client, harness)
cargo build --release --workspace

# 2. the browser engine -> web/pkg
wasm-pack build crates/mm-wasm --target web --out-dir ../../web/pkg --release

# 3. the web app -> web/dist
cd web && npm install && npm run build && cd ..
```

`web/dist` is the built front-end. `target/release/mm-board` is the server, which also serves the front-end.

---

## Run it locally

Start the board, pointing it at the built app:

```bash
./target/release/mm-board \
  --bind 0.0.0.0:8080 \
  --app-dir web/dist \
  --paillier-bits 2048 \
  --epoch-secs 300
```

Then open **http://localhost:8080**.

- `--epoch-secs 300` rotates committees every five minutes so you can see the cycle

### To see a match, you need six people and one epoch

Matching requires a committee, and a committee needs at least six registered users to draw from. So:

1. Open **six** browser windows (ordinary + incognito both work — incognito gets its own storage, so it is a genuinely separate user).
2. In each, create an identity and publish a profile.
3. **Wait one epoch boundary.** A freshly started board has _no committee during its first epoch_ — everyone who registers is inside that epoch, and the anti-grinding rule excludes them from its draw. The sidebar will say "a committee forms next epoch." This is correct, not a fault.
4. After the boundary, three of the six are drawn as the committee. In two other windows, like each other. The match resolves and both see the result, with a timing breakdown.

---

## Resetting

Running `mm-board` **without** `--log-file` keeps the board only in memory, so stopping and restarting it gives you a fresh, empty board.

The catch: **the board and the browsers hold separate state.** If you reset the board but not the browsers, each browser keeps an identity the new board has never seen, and it will show a "this board has no record of you" state. Clear both together. In each browser's console at the site:

```js
indexedDB.deleteDatabase("matchmaking");
localStorage.clear();
location.reload();
```

To persist the board across restarts instead, pass `--log-file /path/to/board.log`.

---

## Benchmarks

Per-pair protocol cost, no network, pure computation:

```bash
cargo run --release -p mm-core --example bench_pair -- 2048 50   # bits, reps
cargo run --release -p mm-core --example bench_pair -- 3072 50
```

A concurrent-load scaling curve (spawns real board + client processes):

```bash
BITS=2048 REPS=3 ./scripts/scaling_curve.sh
```
