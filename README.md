# CaissaFlow

A bitboard chess board in Rust: FEN parsing, legal move generation with magic
bitboards, `do_move`/`undo_move` with Zobrist hashing, and game-end detection
(checkmate, stalemate, fifty-move rule, threefold repetition, insufficient
material).

Move generation and position logic adapted from Stockfish (GPLv3).

## Usage

```sh
cargo run --release                          # UCI engine on stdin/stdout
cargo run --release -- show [fen]            # print the board
cargo run --release -- perft <depth> [fen]   # node count per root move
```

## Playing

Without arguments `caissaflow` speaks [UCI](https://www.wbec-ridderkerk.nl/html/UCIProtocol.html),
so any UCI GUI (Cute Chess, Arena, ...) can load `target/release/caissaflow`
as an engine. Search: iterative deepening alpha-beta with quiescence; evaluation:
[PeSTO](https://www.chessprogramming.org/PeSTO%27s_Evaluation_Function) tapered
piece-square tables. Time per move is `remaining/30 + increment/2`;
`movetime`, `depth`, `nodes`, `mate`, `infinite` and `stop` are supported.

## Tests

```sh
cargo test                                   # fast suite
cargo test --release -- --ignored            # deep perft runs
```

Perft counts leaf nodes of the legal move tree and is checked against the
reference values at https://www.chessprogramming.org/Perft_Results.
