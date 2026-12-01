# Merged-Mining Reader

1OF1 Research

A small Rust program that reads Bitcoin blocks and Rootstock chain data
from public endpoints and derives, per pool named in the coinbase, what
share of a window of Bitcoin blocks carried Rootstock merged-mining
work.

Rootstock is merge-mined: the same computing power that mines Bitcoin
blocks can also mine Rootstock blocks, and a pool that does so leaves a
marker in the Bitcoin coinbase transaction — the byte string `RSK`,
in current form an OP_RETURN output reading `RSKBLOCK:` followed by a
Rootstock block hash. This reader counts those markers block by block
and names each block's pool from the readable text of the same
coinbase. Every figure it prints is derived from bytes read during the
run. No third-party share table is used, and no account or key is
needed: the reads are public.

## What it derives

For a window of Bitcoin blocks (the most recent 144 by default, about
a day of blocks):

- how many blocks in the window were read in full, and how many
  carried the Rootstock marker;
- the marker-carrying share of the window;
- per pool: blocks found, blocks carrying the marker, the pool's
  share of the window's marker-carrying blocks ("share of merged"),
  and the share of the pool's own blocks that carried the marker
  ("own merged").

It also reads the Rootstock tip height from a public Rootstock node
and prints it as context. The shares rest on the Bitcoin reads alone.

## How it works

1. Lists the window's blocks through a public Bitcoin data endpoint
   (mempool.space by default), paging down from the tip.
2. For each block, reads the coinbase transaction: the pool name from
   the input script's readable text, and the marker from the input
   script or any output script of the same transaction.
3. Reads the Rootstock tip by JSON-RPC from a public Rootstock node
   (`https://public-node.rsk.co` by default).
4. Prints the derived table with its limits stated.

The reader retries dropped reads before counting a block as unread,
and reports the unread count in its output when it is not zero.

## Run it

```text
cargo run --release
cargo run --release -- --blocks 288
cargo run --release -- --blocks 144 --from-height 978145
```

Options:

- `--blocks N` — window size in blocks (default 144).
- `--from-height H` — end the window at height H instead of the tip.
- `--btc-api URL` — Bitcoin data endpoint (default
  `https://mempool.space/api`).
- `--rsk-rpc URL` — Rootstock JSON-RPC endpoint (default
  `https://public-node.rsk.co`).
- `--workers N` — parallel readers (default 4).

Standard proxy variables (`HTTPS_PROXY` and friends) are honoured
when set.

## Sample output

A real run, read live on 29 November 2026, window ending at the tip
of that moment:

```text
Merged-Mining Reader
1OF1 Research

Window: Bitcoin heights 978145 down to 978002 — 144 in the window, 140 read in full, 4 unread after retries.
Rootstock tip at read time: 9455094 (context only — every share below is derived from the Bitcoin reads alone).

Blocks carrying the Rootstock merged-mining marker: 90 of 140 (64.3%).

Per pool, as named in the coinbase:
pool              blocks  with marker  share of merged    own merged
AntPool               36           36            40.0%        100.0%
F2Pool                23           23            25.6%        100.0%
ViaBTC                 8            8             8.9%        100.0%
Luxor                  7            7             7.8%        100.0%
SecPool                7            7             7.8%        100.0%
SpiderPool             7            7             7.8%        100.0%
not named              2            1             1.1%         50.0%
Poolin                 1            1             1.1%        100.0%
Foundry USA           39            0             0.0%          0.0%
MARA                   5            0             0.0%          0.0%
OCEAN                  5            0             0.0%          0.0%
```

One reading of this window, stated with its limits below: in this
window the marker sat in about two of every three Bitcoin blocks, and
two pools supplied about two thirds of the marker-carrying blocks,
while the largest single block finder of the window carried no marker
in its coinbases at all. A different window will read differently;
that is the point of a reader anyone can re-run.

## Limits

The program prints these with every run, and they belong with any
use of its figures:

- A block count over one window is a noisy stand-in for computing
  power. Shares move from window to window; longer windows smooth
  the noise.
- The marker search looks for the byte string `RSK` inside the
  coinbase transaction — its input script or an OP_RETURN output.
  A pool merge-mining Rootstock in a form this search cannot see
  would be missed.
- A marker in a coinbase proves the block was built on a template
  that included Rootstock work. It says nothing about how the
  Rootstock fees were divided.
- Pool naming follows the text the pool wrote into its own coinbase.
  A pool can write any name, or none, and some coinbases name more
  than one service; the first recognisable name in the reader's
  table is the one counted. Blocks whose coinbase names no pool
  group under "not named", so a named pool's share is a floor for
  that pool.
- A cross-check on the Rootstock side: Rootstock blocks carry a
  shortened form of the Bitcoin coinbase that mined them. In a
  40-block Rootstock sample read beside the run above, every
  embedded coinbase carried the `RSKBLOCK:` commitment and none
  carried a pool name — which is why pool naming rests on the
  Bitcoin reads.

## Why it exists

Merged mining is usually described from quarterly reports and pool
announcements. The chain itself carries the underlying record, one
coinbase at a time, and it can be read directly. This reader is the
research machinery the 1OF1 Research daily mining study uses to keep
its merged-mining figures firsthand: derived during the run, graded
against the next window, and open for anyone to re-run.

## Layout

- `src/main.rs` — the whole reader: endpoint reads, coinbase parsing,
  pool table, derivation, report.
- `sample-output.txt` — the full text of the sample run above,
  including the limits the program prints.

MIT licensed.
