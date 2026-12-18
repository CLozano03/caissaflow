//! Move generation (Stockfish's `movegen.cpp`) and perft.

use crate::bitboard::{
    Bitboard, NORTH_EAST, NORTH_WEST, SOUTH_EAST, SOUTH_WEST, attacks_bb, between_bb,
    pawn_attacks_bb,
};
use crate::position::{Position, castling_side};
use crate::types::{Color, Move, MoveType, PieceType, Square};
use std::ops::Deref;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GenType {
    /// Captures and queen promotions.
    Captures,
    /// Non-captures and underpromotions.
    Quiets,
    /// Check evasions; only valid when in check.
    Evasions,
    /// Captures and non-captures; only valid when not in check.
    NonEvasions,
    /// All legal moves.
    Legal,
}

pub const MAX_MOVES: usize = 256;

pub struct MoveList {
    moves: [Move; MAX_MOVES],
    len: usize,
}

impl MoveList {
    fn new() -> MoveList {
        MoveList {
            moves: [Move::NONE; MAX_MOVES],
            len: 0,
        }
    }

    fn push(&mut self, m: Move) {
        self.moves[self.len] = m;
        self.len += 1;
    }
}

impl Deref for MoveList {
    type Target = [Move];
    fn deref(&self) -> &[Move] {
        &self.moves[..self.len]
    }
}

pub fn generate(pos: &Position, gt: GenType) -> MoveList {
    let mut list = MoveList::new();
    if gt != GenType::Legal {
        generate_all(pos, gt, &mut list);
        return list;
    }

    let us = pos.side_to_move();
    let pinned = pos.blockers_for_king(us) & pos.pieces_of(us);
    let ksq = pos.king_square(us);
    let pseudo = if pos.checkers().any() {
        GenType::Evasions
    } else {
        GenType::NonEvasions
    };
    generate_all(pos, pseudo, &mut list);

    // Only pinned pieces, king moves and en passant can be illegal.
    let mut legal = MoveList::new();
    for &m in list.iter() {
        let suspect =
            pinned.contains(m.from()) || m.from() == ksq || m.kind() == MoveType::EnPassant;
        if !suspect || pos.legal(m) {
            legal.push(m);
        }
    }
    legal
}

fn generate_all(pos: &Position, gt: GenType, list: &mut MoveList) {
    let us = pos.side_to_move();
    let ksq = pos.king_square(us);
    let checkers = pos.checkers();

    // Double check: only king moves can help.
    let mut target = Bitboard::EMPTY;
    if gt != GenType::Evasions || !checkers.more_than_one() {
        target = match gt {
            GenType::Evasions => between_bb(ksq, checkers.lsb()),
            GenType::NonEvasions => !pos.pieces_of(us),
            GenType::Captures => pos.pieces_of(!us),
            GenType::Quiets => !pos.pieces(),
            GenType::Legal => unreachable!(),
        };
        pawn_moves(pos, gt, target, list);
        for pt in [
            PieceType::Knight,
            PieceType::Bishop,
            PieceType::Rook,
            PieceType::Queen,
        ] {
            for from in pos.pieces_cp(us, pt) {
                for to in attacks_bb(pt, from, pos.pieces()) & target {
                    list.push(Move::new(from, to));
                }
            }
        }
    }

    let king_target = if gt == GenType::Evasions {
        !pos.pieces_of(us)
    } else {
        target
    };
    for to in attacks_bb(PieceType::King, ksq, Bitboard::EMPTY) & king_target {
        list.push(Move::new(ksq, to));
    }

    // Attacked squares on the king's path are checked in `Position::legal`.
    if matches!(gt, GenType::Quiets | GenType::NonEvasions) {
        for kingside in [true, false] {
            let cs = castling_side(us, kingside);
            if pos.castling_rights() & cs.right != 0 && (pos.pieces() & cs.path).is_empty() {
                list.push(Move::make(
                    MoveType::Castling,
                    ksq,
                    cs.king_to,
                    PieceType::Knight,
                ));
            }
        }
    }
}

fn pawn_moves(pos: &Position, gt: GenType, target: Bitboard, list: &mut MoveList) {
    let us = pos.side_to_move();
    let them = !us;
    let up = us.push();
    let (up_right, up_left) = match us {
        Color::White => (NORTH_EAST, NORTH_WEST),
        Color::Black => (SOUTH_WEST, SOUTH_EAST),
    };
    let (rank7, rank3) = match us {
        Color::White => (Bitboard::rank(6), Bitboard::rank(2)),
        Color::Black => (Bitboard::rank(1), Bitboard::rank(5)),
    };

    let empty = !pos.pieces();
    let enemies = if gt == GenType::Evasions {
        pos.checkers()
    } else {
        pos.pieces_of(them)
    };
    let pawns = pos.pieces_cp(us, PieceType::Pawn);
    let on7 = pawns & rank7;
    let not7 = pawns & !rank7;

    if gt != GenType::Captures {
        let mut single = not7.shift(up) & empty;
        let mut double = (single & rank3).shift(up) & empty;
        if gt == GenType::Evasions {
            single &= target;
            double &= target;
        }
        for to in single {
            list.push(Move::new(to.offset(-up), to));
        }
        for to in double {
            list.push(Move::new(to.offset(-2 * up), to));
        }
    }

    if on7.any() {
        let mut push = on7.shift(up) & empty;
        if gt == GenType::Evasions {
            push &= target;
        }
        for (dir, tos, capture) in [
            (up_right, on7.shift(up_right) & enemies, true),
            (up_left, on7.shift(up_left) & enemies, true),
            (up, push, false),
        ] {
            for to in tos {
                promotions(list, gt, to.offset(-dir), to, capture);
            }
        }
    }

    if matches!(
        gt,
        GenType::Captures | GenType::Evasions | GenType::NonEvasions
    ) {
        for dir in [up_right, up_left] {
            for to in not7.shift(dir) & enemies {
                list.push(Move::new(to.offset(-dir), to));
            }
        }
        if let Some(ep) = pos.ep_square() {
            // An en passant capture cannot resolve a discovered check.
            if gt == GenType::Evasions && target.contains(ep.offset(up)) {
                return;
            }
            for from in not7 & pawn_attacks_bb(them, ep) {
                list.push(Move::make(MoveType::EnPassant, from, ep, PieceType::Knight));
            }
        }
    }
}

fn promotions(list: &mut MoveList, gt: GenType, from: Square, to: Square, capture: bool) {
    let all = matches!(gt, GenType::Evasions | GenType::NonEvasions);
    if gt == GenType::Captures || all {
        list.push(Move::make(MoveType::Promotion, from, to, PieceType::Queen));
    }
    if (gt == GenType::Captures && capture) || (gt == GenType::Quiets && !capture) || all {
        for pt in [PieceType::Rook, PieceType::Bishop, PieceType::Knight] {
            list.push(Move::make(MoveType::Promotion, from, to, pt));
        }
    }
}

/// Counts leaf nodes of the legal move tree to `depth`.
pub fn perft(pos: &mut Position, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let moves = generate(pos, GenType::Legal);
    if depth == 1 {
        return moves.len() as u64;
    }
    let mut nodes = 0;
    for &m in moves.iter() {
        pos.do_move(m);
        nodes += perft(pos, depth - 1);
        pos.undo_move(m);
    }
    nodes
}

/// Perft split by root move, for comparing against another engine.
pub fn divide(pos: &mut Position, depth: u32) -> Vec<(Move, u64)> {
    assert!(depth >= 1, "divide needs depth >= 1");
    let moves = generate(pos, GenType::Legal);
    moves
        .iter()
        .map(|&m| {
            pos.do_move(m);
            let n = perft(pos, depth - 1);
            pos.undo_move(m);
            (m, n)
        })
        .collect()
}
