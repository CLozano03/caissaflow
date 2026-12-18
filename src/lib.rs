//! CaissaFlow: a bitboard chess board with legal move generation.
//!
//! Move generation and position logic adapted from Stockfish (GPLv3),
//! <https://github.com/official-stockfish/Stockfish>.

pub mod bitboard;
pub mod book;
pub mod eval;
pub mod movegen;
pub mod position;
pub mod search;
pub mod tt;
pub mod types;
pub mod uci;

pub use bitboard::Bitboard;
pub use eval::evaluate;
pub use movegen::{GenType, MoveList, divide, generate, perft};
pub use position::{GameState, Position, START_FEN};
pub use search::{Limits, MATE, search, search_with};
pub use tt::Tt;
pub use types::{Color, Move, MoveType, Piece, PieceType, Square};
