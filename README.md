# CaissaFlow

A bitboard chess board in Rust: FEN parsing, legal move generation with magic
bitboards, `do_move`/`undo_move` with Zobrist hashing, and game-end detection
(checkmate, stalemate, fifty-move rule, threefold repetition, insufficient
material).

Move generation and position logic adapted from Stockfish (GPLv3).

## Usage

```sh
cargo run --release -- show [fen]            # print the board
cargo run --release -- perft <depth> [fen]   # node count per root move
```

## Tests

```sh
cargo test                                   # fast suite
cargo test --release -- --ignored            # deep perft runs
```

Perft counts leaf nodes of the legal move tree and is checked against the
reference values at https://www.chessprogramming.org/Perft_Results.
