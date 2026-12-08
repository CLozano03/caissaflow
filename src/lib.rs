//! CaissaFlow: a bitboard chess board with legal move generation.
//!
//! Move generation and position logic adapted from Stockfish (GPLv3),
//! <https://github.com/official-stockfish/Stockfish>.

pub mod bitboard;
pub mod movegen;
pub mod position;
pub mod types;

pub use bitboard::Bitboard;
pub use movegen::{GenType, MoveList, divide, generate, perft};
pub use position::{GameState, Position, START_FEN};
pub use types::{Color, Move, MoveType, Piece, PieceType, Square};
