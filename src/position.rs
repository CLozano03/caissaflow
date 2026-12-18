//! Board state with incremental `do_move`/`undo_move` (Stockfish's
//! `position.cpp`).

use crate::bitboard::{Bitboard, Prng, attacks_bb, between_bb, pawn_attacks_bb};
use crate::movegen::{GenType, generate};
use crate::types::{Color, Move, MoveType, Piece, PieceType, Square, castling};
use std::fmt;
use std::sync::OnceLock;

pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

struct Zobrist {
    psq: [[u64; 64]; 12],
    enpassant: [u64; 8],
    castling: [u64; 16],
    side: u64,
}

fn zobrist() -> &'static Zobrist {
    static Z: OnceLock<Zobrist> = OnceLock::new();
    Z.get_or_init(|| {
        let mut rng = Prng::new(1_070_372);
        let mut z = Zobrist {
            psq: [[0; 64]; 12],
            enpassant: [0; 8],
            castling: [0; 16],
            side: 0,
        };
        z.psq.iter_mut().flatten().for_each(|k| *k = rng.rand());
        z.enpassant.iter_mut().for_each(|k| *k = rng.rand());
        z.castling.iter_mut().for_each(|k| *k = rng.rand());
        z.side = rng.rand();
        z
    })
}

/// Per-ply state. The first four fields are carried over by `do_move`; the
/// rest is recomputed.
#[derive(Clone, Debug)]
struct StateInfo {
    castling_rights: u8,
    rule50: u32,
    plies_from_null: u32,
    ep_square: Option<Square>,
    key: u64,
    checkers: Bitboard,
    blockers_for_king: [Bitboard; 2],
    captured: Option<Piece>,
}

/// Static description of one castling move for standard chess.
pub(crate) struct CastlingSide {
    pub right: u8,
    pub king_to: Square,
    pub rook_from: Square,
    pub rook_to: Square,
    /// Squares that must be empty.
    pub path: Bitboard,
}

pub(crate) fn castling_side(c: Color, kingside: bool) -> CastlingSide {
    let rel = |s: Square| s.relative(c);
    if kingside {
        CastlingSide {
            right: castling::kingside(c),
            king_to: rel(Square::G1),
            rook_from: rel(Square::H1),
            rook_to: rel(Square::F1),
            path: rel(Square::F1).bb() | rel(Square::G1).bb(),
        }
    } else {
        CastlingSide {
            right: castling::queenside(c),
            king_to: rel(Square::C1),
            rook_from: rel(Square::A1),
            rook_to: rel(Square::D1),
            path: rel(Square::B1).bb() | rel(Square::C1).bb() | rel(Square::D1).bb(),
        }
    }
}

/// Rights lost when a piece moves from or to `s` (Stockfish's
/// `castlingRightsMask`).
fn castling_mask(s: Square) -> u8 {
    use castling::*;
    match s.idx() {
        0 => WHITE_OOO,
        4 => WHITE_OO | WHITE_OOO,
        7 => WHITE_OO,
        56 => BLACK_OOO,
        60 => BLACK_OO | BLACK_OOO,
        63 => BLACK_OO,
        _ => 0,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GameState {
    Ongoing,
    Checkmate,
    Stalemate,
    FiftyMoveRule,
    ThreefoldRepetition,
    InsufficientMaterial,
}

#[derive(Clone)]
pub struct Position {
    board: [Option<Piece>; 64],
    by_type: [Bitboard; 7],
    by_color: [Bitboard; 2],
    side: Color,
    game_ply: u32,
    states: Vec<StateInfo>,
}

impl Position {
    /// Parses a FEN string. Missing half-move and full-move fields default to
    /// `0 1`. Castling rights without the matching king and rook, and en
    /// passant squares no pawn can capture on, are ignored like Stockfish does.
    pub fn from_fen(fen: &str) -> Result<Position, String> {
        let mut fields = fen.split_whitespace();
        let placement = fields.next().ok_or("empty FEN")?;
        let mut pos = Position {
            board: [None; 64],
            by_type: [Bitboard::EMPTY; 7],
            by_color: [Bitboard::EMPTY; 2],
            side: Color::White,
            game_ply: 0,
            states: Vec::with_capacity(256),
        };

        let rows: Vec<&str> = placement.split('/').collect();
        if rows.len() != 8 {
            return Err(format!("FEN board needs 8 ranks, got {}", rows.len()));
        }
        for (i, row) in rows.iter().enumerate() {
            let rank = 7 - i as u8;
            let mut file = 0u8;
            for c in row.chars() {
                if let Some(d) = c.to_digit(10).filter(|d| (1..=8).contains(d)) {
                    file += d as u8;
                } else {
                    let p = Piece::from_char(c)
                        .ok_or_else(|| format!("invalid FEN character '{c}'"))?;
                    if file >= 8 {
                        return Err(format!("FEN rank {} is too long", rank + 1));
                    }
                    pos.put_piece(p, Square::new(file, rank));
                    file += 1;
                }
                if file > 8 {
                    return Err(format!("FEN rank {} is too long", rank + 1));
                }
            }
            if file != 8 {
                return Err(format!("FEN rank {} has {file} squares", rank + 1));
            }
        }
        for c in Color::ALL {
            if pos.pieces_cp(c, PieceType::King).count() != 1 {
                return Err(format!("{c:?} must have exactly one king"));
            }
        }

        pos.side = match fields.next() {
            Some("w") => Color::White,
            Some("b") => Color::Black,
            other => return Err(format!("invalid side to move {other:?}")),
        };
        let us = pos.side;

        let mut rights = 0u8;
        for ch in fields.next().unwrap_or("-").chars() {
            let (c, kingside) = match ch {
                'K' => (Color::White, true),
                'Q' => (Color::White, false),
                'k' => (Color::Black, true),
                'q' => (Color::Black, false),
                '-' => continue,
                _ => return Err(format!("invalid castling character '{ch}'")),
            };
            let cs = castling_side(c, kingside);
            let king_home =
                pos.piece_on(Square::E1.relative(c)) == Some(Piece::new(c, PieceType::King));
            let rook_home = pos.piece_on(cs.rook_from) == Some(Piece::new(c, PieceType::Rook));
            if king_home && rook_home {
                rights |= cs.right;
            }
        }

        let ep_square = match fields.next().unwrap_or("-") {
            "-" => None,
            s => {
                let sq: Square = s.parse()?;
                let them = !us;
                let valid = sq.rank() == if us == Color::White { 5 } else { 2 }
                    && (pawn_attacks_bb(them, sq) & pos.pieces_cp(us, PieceType::Pawn)).any()
                    && pos
                        .pieces_cp(them, PieceType::Pawn)
                        .contains(sq.offset(them.push()))
                    && !pos.pieces().contains(sq)
                    && !pos.pieces().contains(sq.offset(us.push()));
                valid.then_some(sq)
            }
        };

        let parse_num = |field: Option<&str>, default: u32, name: &str| -> Result<u32, String> {
            field.map_or(Ok(default), |s| {
                s.parse().map_err(|_| format!("invalid {name} '{s}'"))
            })
        };
        let rule50 = parse_num(fields.next(), 0, "half-move clock")?;
        let fullmove = parse_num(fields.next(), 1, "full-move number")?.max(1);
        pos.game_ply = 2 * (fullmove - 1) + (us == Color::Black) as u32;

        pos.states.push(StateInfo {
            castling_rights: rights,
            rule50,
            plies_from_null: 0,
            ep_square,
            key: 0,
            checkers: Bitboard::EMPTY,
            blockers_for_king: [Bitboard::EMPTY; 2],
            captured: None,
        });

        if (pos.attackers_to(pos.king_square(!us), pos.pieces()) & pos.pieces_of(us)).any() {
            return Err("the side not to move is in check".into());
        }
        let key = pos.compute_key();
        let checkers = pos.attackers_to(pos.king_square(us), pos.pieces()) & pos.pieces_of(!us);
        let st = pos.st_mut();
        st.key = key;
        st.checkers = checkers;
        pos.set_check_info();
        Ok(pos)
    }

    pub fn fen(&self) -> String {
        let mut s = String::new();
        for rank in (0..8).rev() {
            let mut empty = 0;
            for file in 0..8 {
                match self.piece_on(Square::new(file, rank)) {
                    Some(p) => {
                        if empty > 0 {
                            s.push_str(&empty.to_string());
                            empty = 0;
                        }
                        s.push(p.to_char());
                    }
                    None => empty += 1,
                }
            }
            if empty > 0 {
                s.push_str(&empty.to_string());
            }
            if rank > 0 {
                s.push('/');
            }
        }
        s.push_str(if self.side == Color::White {
            " w "
        } else {
            " b "
        });
        let cr = self.castling_rights();
        let flags: String = [
            (castling::WHITE_OO, 'K'),
            (castling::WHITE_OOO, 'Q'),
            (castling::BLACK_OO, 'k'),
            (castling::BLACK_OOO, 'q'),
        ]
        .iter()
        .filter(|(f, _)| cr & f != 0)
        .map(|&(_, c)| c)
        .collect();
        s.push_str(if flags.is_empty() { "-" } else { &flags });
        match self.ep_square() {
            Some(ep) => s.push_str(&format!(" {ep} ")),
            None => s.push_str(" - "),
        }
        s.push_str(&format!(
            "{} {}",
            self.rule50_count(),
            1 + self.game_ply / 2
        ));
        s
    }

    // ---- accessors ----

    fn st(&self) -> &StateInfo {
        self.states.last().expect("position has no state")
    }

    fn st_mut(&mut self) -> &mut StateInfo {
        self.states.last_mut().expect("position has no state")
    }

    pub fn side_to_move(&self) -> Color {
        self.side
    }

    pub fn piece_on(&self, s: Square) -> Option<Piece> {
        self.board[s.idx()]
    }

    pub fn pieces(&self) -> Bitboard {
        self.by_type[0]
    }

    pub fn pieces_of(&self, c: Color) -> Bitboard {
        self.by_color[c.idx()]
    }

    pub fn pieces_pt(&self, pt: PieceType) -> Bitboard {
        self.by_type[pt.idx()]
    }

    pub fn pieces_cp(&self, c: Color, pt: PieceType) -> Bitboard {
        self.by_color[c.idx()] & self.by_type[pt.idx()]
    }

    pub fn king_square(&self, c: Color) -> Square {
        self.pieces_cp(c, PieceType::King).lsb()
    }

    pub fn checkers(&self) -> Bitboard {
        self.st().checkers
    }

    /// Pieces (of either color) that shield the king of color `c` from a
    /// slider of the other color.
    pub fn blockers_for_king(&self, c: Color) -> Bitboard {
        self.st().blockers_for_king[c.idx()]
    }

    pub fn ep_square(&self) -> Option<Square> {
        self.st().ep_square
    }

    pub fn castling_rights(&self) -> u8 {
        self.st().castling_rights
    }

    pub fn rule50_count(&self) -> u32 {
        self.st().rule50
    }

    pub fn key(&self) -> u64 {
        self.st().key
    }

    pub fn game_ply(&self) -> u32 {
        self.game_ply
    }

    // ---- attacks and legality ----

    /// All pieces of both colors attacking `s` with the given occupancy.
    pub fn attackers_to(&self, s: Square, occupied: Bitboard) -> Bitboard {
        use PieceType::*;
        (pawn_attacks_bb(Color::Black, s) & self.pieces_cp(Color::White, Pawn))
            | (pawn_attacks_bb(Color::White, s) & self.pieces_cp(Color::Black, Pawn))
            | (attacks_bb(Knight, s, occupied) & self.pieces_pt(Knight))
            | (attacks_bb(Rook, s, occupied) & (self.pieces_pt(Rook) | self.pieces_pt(Queen)))
            | (attacks_bb(Bishop, s, occupied) & (self.pieces_pt(Bishop) | self.pieces_pt(Queen)))
            | (attacks_bb(King, s, occupied) & self.pieces_pt(King))
    }

    pub fn is_square_attacked(&self, s: Square, by: Color) -> bool {
        (self.attackers_to(s, self.pieces()) & self.pieces_of(by)).any()
    }

    /// Tests whether a pseudo-legal move leaves the own king safe.
    pub fn legal(&self, m: Move) -> bool {
        use PieceType::*;
        let us = self.side;
        let them = !us;
        let (from, to) = (m.from(), m.to());
        let ksq = self.king_square(us);

        match m.kind() {
            MoveType::EnPassant => {
                let capsq = to.offset(-us.push());
                let occupied = (self.pieces() ^ from.bb() ^ capsq.bb()) | to.bb();
                (attacks_bb(Rook, ksq, occupied)
                    & (self.pieces_cp(them, Queen) | self.pieces_cp(them, Rook)))
                .is_empty()
                    && (attacks_bb(Bishop, ksq, occupied)
                        & (self.pieces_cp(them, Queen) | self.pieces_cp(them, Bishop)))
                    .is_empty()
            }
            MoveType::Castling => {
                // Generated only when not in check; the squares the king
                // crosses and lands on must not be attacked.
                let step: i8 = if to > from { -1 } else { 1 };
                let mut s = to;
                while s != from {
                    if self.is_square_attacked(s, them) {
                        return false;
                    }
                    s = s.offset(step);
                }
                true
            }
            _ if from == ksq => {
                (self.attackers_to(to, self.pieces() ^ from.bb()) & self.pieces_of(them)).is_empty()
            }
            _ => {
                !self.blockers_for_king(us).contains(from)
                    || crate::bitboard::aligned(from, to, ksq)
            }
        }
    }

    // ---- making moves ----

    pub fn do_move(&mut self, m: Move) {
        let z = zobrist();
        let prev = self.st();
        let prev_ep = prev.ep_square;
        let mut st = StateInfo {
            castling_rights: prev.castling_rights,
            rule50: prev.rule50 + 1,
            plies_from_null: prev.plies_from_null + 1,
            ep_square: None,
            key: prev.key ^ z.side,
            checkers: Bitboard::EMPTY,
            blockers_for_king: [Bitboard::EMPTY; 2],
            captured: None,
        };
        self.game_ply += 1;

        let us = self.side;
        let them = !us;
        let (from, to) = (m.from(), m.to());
        let pc = self
            .piece_on(from)
            .expect("do_move: no piece on origin square");
        let mut k = st.key;

        if m.kind() == MoveType::Castling {
            let cs = castling_side(us, to > from);
            self.move_piece(from, to);
            self.move_piece(cs.rook_from, cs.rook_to);
            let rook = Piece::new(us, PieceType::Rook).idx();
            k ^= z.psq[rook][cs.rook_from.idx()] ^ z.psq[rook][cs.rook_to.idx()];
        } else {
            let capsq = if m.kind() == MoveType::EnPassant {
                to.offset(-us.push())
            } else {
                to
            };
            if let Some(captured) = self.piece_on(capsq) {
                self.remove_piece(capsq);
                k ^= z.psq[captured.idx()][capsq.idx()];
                st.rule50 = 0;
                st.captured = Some(captured);
            }
            self.move_piece(from, to);
        }
        k ^= z.psq[pc.idx()][from.idx()] ^ z.psq[pc.idx()][to.idx()];

        if let Some(ep) = prev_ep {
            k ^= z.enpassant[ep.file() as usize];
        }

        let lost = castling_mask(from) | castling_mask(to);
        if st.castling_rights & lost != 0 {
            k ^= z.castling[st.castling_rights as usize];
            st.castling_rights &= !lost;
            k ^= z.castling[st.castling_rights as usize];
        }

        if pc.kind == PieceType::Pawn {
            if from.idx() ^ to.idx() == 16 {
                let ep = to.offset(-us.push());
                if (pawn_attacks_bb(us, ep) & self.pieces_cp(them, PieceType::Pawn)).any() {
                    st.ep_square = Some(ep);
                    k ^= z.enpassant[ep.file() as usize];
                }
            } else if m.kind() == MoveType::Promotion {
                let promo = Piece::new(us, m.promotion());
                self.remove_piece(to);
                self.put_piece(promo, to);
                k ^= z.psq[pc.idx()][to.idx()] ^ z.psq[promo.idx()][to.idx()];
            }
            st.rule50 = 0;
        }

        st.key = k;
        self.side = them;
        self.states.push(st);
        let checkers =
            self.attackers_to(self.king_square(them), self.pieces()) & self.pieces_of(us);
        self.st_mut().checkers = checkers;
        self.set_check_info();
    }

    /// Reverts `m`, which must be the last move made with `do_move`.
    pub fn undo_move(&mut self, m: Move) {
        assert!(
            self.states.len() > 1,
            "undo_move without a matching do_move"
        );
        self.side = !self.side;
        let us = self.side;
        let (from, to) = (m.from(), m.to());
        let st = self.states.pop().expect("checked above");

        if m.kind() == MoveType::Castling {
            let cs = castling_side(us, to > from);
            self.move_piece(to, from);
            self.move_piece(cs.rook_to, cs.rook_from);
        } else {
            if m.kind() == MoveType::Promotion {
                self.remove_piece(to);
                self.put_piece(Piece::new(us, PieceType::Pawn), to);
            }
            self.move_piece(to, from);
            if let Some(captured) = st.captured {
                let capsq = if m.kind() == MoveType::EnPassant {
                    to.offset(-us.push())
                } else {
                    to
                };
                self.put_piece(captured, capsq);
            }
        }
        self.game_ply -= 1;
    }

    // ---- game end ----

    pub fn game_state(&self) -> GameState {
        if generate(self, GenType::Legal).is_empty() {
            return if self.checkers().any() {
                GameState::Checkmate
            } else {
                GameState::Stalemate
            };
        }
        if self.rule50_count() >= 100 {
            GameState::FiftyMoveRule
        } else if self.repetitions() >= 2 {
            GameState::ThreefoldRepetition
        } else if self.insufficient_material() {
            GameState::InsufficientMaterial
        } else {
            GameState::Ongoing
        }
    }

    /// Earlier occurrences of the current position, looking back only as far
    /// as the last irreversible move and only at plies with the same side to
    /// move (Stockfish's repetition walk).
    pub fn repetitions(&self) -> usize {
        let st = self.st();
        let end = st.rule50.min(st.plies_from_null) as usize;
        let n = self.states.len() - 1;
        (4..=end)
            .step_by(2)
            .filter(|&i| self.states[n - i].key == st.key)
            .count()
    }

    /// Dead positions: bare kings, a single minor piece, or only bishops all
    /// on squares of one color.
    pub fn insufficient_material(&self) -> bool {
        use PieceType::*;
        if (self.pieces_pt(Pawn) | self.pieces_pt(Rook) | self.pieces_pt(Queen)).any() {
            return false;
        }
        let (knights, bishops) = (self.pieces_pt(Knight), self.pieces_pt(Bishop));
        if (knights | bishops).count() <= 1 {
            return true;
        }
        knights.is_empty()
            && ((bishops & Bitboard::DARK_SQUARES).is_empty()
                || (bishops & !Bitboard::DARK_SQUARES).is_empty())
    }

    // ---- internals ----

    fn put_piece(&mut self, p: Piece, s: Square) {
        self.board[s.idx()] = Some(p);
        let b = s.bb();
        self.by_type[0] |= b;
        self.by_type[p.kind.idx()] |= b;
        self.by_color[p.color.idx()] |= b;
    }

    fn remove_piece(&mut self, s: Square) -> Piece {
        let p = self.board[s.idx()]
            .take()
            .expect("remove_piece: empty square");
        let b = s.bb();
        self.by_type[0] ^= b;
        self.by_type[p.kind.idx()] ^= b;
        self.by_color[p.color.idx()] ^= b;
        p
    }

    fn move_piece(&mut self, from: Square, to: Square) {
        let p = self.remove_piece(from);
        self.put_piece(p, to);
    }

    fn compute_key(&self) -> u64 {
        let z = zobrist();
        let mut k = 0;
        for s in self.pieces() {
            let p = self.piece_on(s).expect("occupied square");
            k ^= z.psq[p.idx()][s.idx()];
        }
        if let Some(ep) = self.ep_square() {
            k ^= z.enpassant[ep.file() as usize];
        }
        k ^= z.castling[self.castling_rights() as usize];
        if self.side == Color::Black {
            k ^= z.side;
        }
        k
    }

    fn set_check_info(&mut self) {
        let white =
            self.slider_blockers(self.pieces_of(Color::Black), self.king_square(Color::White));
        let black =
            self.slider_blockers(self.pieces_of(Color::White), self.king_square(Color::Black));
        self.st_mut().blockers_for_king = [white, black];
    }

    /// Pieces of either color that alone stand between `s` and one of
    /// `sliders`. Stockfish also returns the pinners; nothing here needs them.
    fn slider_blockers(&self, sliders: Bitboard, s: Square) -> Bitboard {
        use PieceType::*;
        let snipers = ((attacks_bb(Rook, s, Bitboard::EMPTY)
            & (self.pieces_pt(Queen) | self.pieces_pt(Rook)))
            | (attacks_bb(Bishop, s, Bitboard::EMPTY)
                & (self.pieces_pt(Queen) | self.pieces_pt(Bishop))))
            & sliders;
        let occupancy = self.pieces() ^ snipers;
        let mut blockers = Bitboard::EMPTY;
        for sniper in snipers {
            let b = between_bb(s, sniper) & occupancy;
            if b.any() && !b.more_than_one() {
                blockers |= b;
            }
        }
        blockers
    }
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        writeln!(f, " +---+---+---+---+---+---+---+---+")?;
        for rank in (0..8).rev() {
            for file in 0..8 {
                let c = self
                    .piece_on(Square::new(file, rank))
                    .map_or(' ', Piece::to_char);
                write!(f, " | {c}")?;
            }
            writeln!(f, " | {}", rank + 1)?;
            writeln!(f, " +---+---+---+---+---+---+---+---+")?;
        }
        writeln!(f, "   a   b   c   d   e   f   g   h")?;
        writeln!(f)?;
        writeln!(f, "Fen: {}", self.fen())?;
        writeln!(f, "Key: {:016X}", self.key())?;
        let checkers: Vec<String> = self.checkers().map(|s| s.to_string()).collect();
        writeln!(f, "Checkers: {}", checkers.join(" "))
    }
}
