//! Polyglot opening book (.bin): key hashing, lookup and weighted pick.

use crate::movegen::{GenType, generate};
use crate::position::Position;
use crate::types::{Color, Move, MoveType, PieceType};
use std::path::Path;

include!("book_random.rs");

/// Polyglot hash of a position (differs from `Position::key`).
pub fn polyglot_key(pos: &Position) -> u64 {
    let mut k = 0;
    for s in crate::types::Square::all() {
        if let Some(p) = pos.piece_on(s) {
            let kind = (p.kind.idx() - 1) * 2 + (p.color == Color::White) as usize;
            k ^= RANDOM[64 * kind + 8 * s.rank() as usize + s.file() as usize];
        }
    }
    let cr = pos.castling_rights();
    for bit in 0..4 {
        if cr >> bit & 1 != 0 {
            k ^= RANDOM[768 + bit];
        }
    }
    let stm = pos.side_to_move();
    if let Some(ep) = pos.ep_square()
        && (crate::bitboard::pawn_attacks_bb(!stm, ep) & pos.pieces_cp(stm, PieceType::Pawn)).any()
    {
        k ^= RANDOM[772 + ep.file() as usize];
    }
    if stm == Color::White {
        k ^= RANDOM[780];
    }
    k
}

/// Sorted (key, raw move, weight) entries.
pub struct Book(Vec<(u64, u16, u16)>);

impl Book {
    pub fn load(path: &Path) -> Result<Book, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("book: {e}"))?;
        Book::from_bytes(&bytes)
    }

    pub fn from_bytes(b: &[u8]) -> Result<Book, String> {
        if b.is_empty() || !b.len().is_multiple_of(16) {
            return Err("book: not a Polyglot file".into());
        }
        let mut v: Vec<_> = b
            .as_chunks::<16>()
            .0
            .iter()
            .map(|c| {
                (
                    u64::from_be_bytes(c[..8].try_into().unwrap()),
                    u16::from_be_bytes([c[8], c[9]]),
                    u16::from_be_bytes([c[10], c[11]]),
                )
            })
            .collect();
        v.sort_by_key(|e| e.0); // stable: keeps file order within a key
        Ok(Book(v))
    }

    /// Weighted pick among the book's legal moves; `roll` is any random u64.
    pub fn pick(&self, pos: &Position, roll: u64) -> Option<Move> {
        let key = polyglot_key(pos);
        let start = self.0.partition_point(|e| e.0 < key);
        let legal = generate(pos, GenType::Legal);
        let cands: Vec<(Move, u64)> = self.0[start..]
            .iter()
            .take_while(|e| e.0 == key)
            .filter(|e| e.2 > 0)
            .filter_map(|e| legal.iter().copied().find(|&m| matches(m, e.1)).map(|m| (m, e.2 as u64)))
            .collect();
        let mut r = roll % cands.iter().map(|c| c.1).sum::<u64>().max(1);
        cands
            .iter()
            .find(|c| {
                (r < c.1) || {
                    r -= c.1;
                    false
                }
            })
            .map(|c| c.0)
    }
}

/// Does engine move `m` equal Polyglot move `raw` (castling = king takes rook)?
fn matches(m: Move, raw: u16) -> bool {
    let (to_f, to_r, fr_f, fr_r, promo) = (raw & 7, raw >> 3 & 7, raw >> 6 & 7, raw >> 9 & 7, raw >> 12 & 7);
    if (m.from().file() as u16, m.from().rank() as u16) != (fr_f, fr_r) {
        return false;
    }
    let mut to_f_m = m.to().file() as u16;
    if m.kind() == MoveType::Castling {
        to_f_m = if to_f_m > 4 { 7 } else { 0 };
    }
    let want_promo = if m.kind() == MoveType::Promotion { m.promotion().idx() as u16 } else { 1 };
    to_f_m == to_f && m.to().rank() as u16 == to_r && promo + 1 == want_promo
}
