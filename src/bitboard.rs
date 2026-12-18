//! Bitboards, precomputed attack tables and magic bitboards (Stockfish's
//! `bitboard.cpp`). Tables are built lazily on first use.

use crate::types::{Color, PieceType, Square};
use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Not};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Bitboard(pub u64);

macro_rules! bit_ops {
    ($($Tr:ident $f:ident $TrA:ident $fa:ident $op:tt;)*) => {$(
        impl $Tr for Bitboard {
            type Output = Bitboard;
            fn $f(self, rhs: Bitboard) -> Bitboard { Bitboard(self.0 $op rhs.0) }
        }
        impl $TrA for Bitboard {
            fn $fa(&mut self, rhs: Bitboard) { self.0 = self.0 $op rhs.0; }
        }
    )*};
}

bit_ops! {
    BitAnd bitand BitAndAssign bitand_assign &;
    BitOr bitor BitOrAssign bitor_assign |;
    BitXor bitxor BitXorAssign bitxor_assign ^;
}

impl Not for Bitboard {
    type Output = Bitboard;
    fn not(self) -> Bitboard {
        Bitboard(!self.0)
    }
}

pub const NORTH: i8 = 8;
pub const SOUTH: i8 = -8;
pub const EAST: i8 = 1;
pub const WEST: i8 = -1;
pub const NORTH_EAST: i8 = 9;
pub const NORTH_WEST: i8 = 7;
pub const SOUTH_EAST: i8 = -7;
pub const SOUTH_WEST: i8 = -9;

impl Bitboard {
    pub const EMPTY: Bitboard = Bitboard(0);
    pub const FILE_A: Bitboard = Bitboard(0x0101_0101_0101_0101);
    pub const FILE_H: Bitboard = Bitboard(0x0101_0101_0101_0101 << 7);
    pub const RANK_1: Bitboard = Bitboard(0xFF);
    pub const DARK_SQUARES: Bitboard = Bitboard(0xAA55_AA55_AA55_AA55);

    pub const fn rank(r: u8) -> Bitboard {
        Bitboard(0xFF << (8 * r))
    }

    pub const fn file(f: u8) -> Bitboard {
        Bitboard(0x0101_0101_0101_0101 << f)
    }

    pub const fn any(self) -> bool {
        self.0 != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }

    pub const fn more_than_one(self) -> bool {
        self.0 & self.0.wrapping_sub(1) != 0
    }

    pub const fn contains(self, s: Square) -> bool {
        self.0 & (1 << s.idx()) != 0
    }

    /// Least significant square. The bitboard must not be empty.
    pub fn lsb(self) -> Square {
        assert!(self.any(), "lsb of empty bitboard");
        Square::from_index(self.0.trailing_zeros() as u8)
    }

    /// Stockfish's `shift<D>`: moves every bit one step, dropping bits that
    /// would wrap around a file edge.
    pub const fn shift(self, d: i8) -> Bitboard {
        let b = self.0;
        let not_a = !Self::FILE_A.0;
        let not_h = !Self::FILE_H.0;
        Bitboard(match d {
            NORTH => b << 8,
            SOUTH => b >> 8,
            EAST => (b & not_h) << 1,
            WEST => (b & not_a) >> 1,
            NORTH_EAST => (b & not_h) << 9,
            NORTH_WEST => (b & not_a) << 7,
            SOUTH_EAST => (b & not_h) >> 7,
            SOUTH_WEST => (b & not_a) >> 9,
            _ => panic!("invalid shift direction"),
        })
    }
}

impl Square {
    pub const fn bb(self) -> Bitboard {
        Bitboard(1 << self.idx())
    }
}

/// Iterates over the set squares, lowest first.
impl Iterator for Bitboard {
    type Item = Square;
    fn next(&mut self) -> Option<Square> {
        if self.is_empty() {
            return None;
        }
        let s = Square::from_index(self.0.trailing_zeros() as u8);
        self.0 &= self.0 - 1;
        Some(s)
    }
}

/// Stockfish's xorshift64* PRNG, used for magics and Zobrist keys.
pub(crate) struct Prng(u64);

impl Prng {
    pub(crate) fn new(seed: u64) -> Prng {
        assert!(seed != 0);
        Prng(seed)
    }

    pub(crate) fn rand(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(2_685_821_657_736_338_717)
    }

    /// Numbers with ~1/8 of their bits set, good magic candidates.
    fn sparse_rand(&mut self) -> u64 {
        self.rand() & self.rand() & self.rand()
    }
}

struct Magic {
    mask: Bitboard,
    magic: u64,
    offset: usize,
    shift: u32,
}

impl Magic {
    fn index(&self, occupied: Bitboard) -> usize {
        self.offset + ((occupied.0 & self.mask.0).wrapping_mul(self.magic) >> self.shift) as usize
    }
}

struct Tables {
    pawn_attacks: [[Bitboard; 64]; 2],
    pseudo_attacks: [[Bitboard; 64]; 7],
    line: [[Bitboard; 64]; 64],
    between: [[Bitboard; 64]; 64],
    rook_magics: Vec<Magic>,
    rook_table: Vec<Bitboard>,
    bishop_magics: Vec<Magic>,
    bishop_table: Vec<Bitboard>,
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Box<Tables>> = OnceLock::new();
    TABLES.get_or_init(build_tables)
}

/// Squares reachable by stepping (df, dr) once from `s`, if on the board.
fn step(s: Square, df: i8, dr: i8) -> Option<Square> {
    let (f, r) = (s.file() as i8 + df, s.rank() as i8 + dr);
    ((0..8).contains(&f) && (0..8).contains(&r)).then(|| Square::new(f as u8, r as u8))
}

const ROOK_DIRS: [(i8, i8); 4] = [(0, 1), (0, -1), (1, 0), (-1, 0)];
const BISHOP_DIRS: [(i8, i8); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];

/// Slow reference slider attacks, used only to build the magic tables.
fn sliding_attack(pt: PieceType, s: Square, occupied: Bitboard) -> Bitboard {
    let dirs = if pt == PieceType::Rook {
        ROOK_DIRS
    } else {
        BISHOP_DIRS
    };
    let mut attacks = Bitboard::EMPTY;
    for (df, dr) in dirs {
        let mut cur = s;
        while let Some(next) = step(cur, df, dr) {
            attacks |= next.bb();
            if occupied.contains(next) {
                break;
            }
            cur = next;
        }
    }
    attacks
}

/// Stockfish's `init_magics`: finds magics by trial with fixed per-rank
/// seeds, so the search is deterministic and fast.
fn init_magics(pt: PieceType) -> (Vec<Magic>, Vec<Bitboard>) {
    const SEEDS: [u64; 8] = [728, 10316, 55013, 32803, 12281, 15100, 16645, 255];
    let mut magics = Vec::with_capacity(64);
    let mut table = Vec::new();

    for s in Square::all() {
        let edges = ((Bitboard::RANK_1 | Bitboard::rank(7)) & !Bitboard::rank(s.rank()))
            | ((Bitboard::FILE_A | Bitboard::FILE_H) & !Bitboard::file(s.file()));
        let mask = sliding_attack(pt, s, Bitboard::EMPTY) & !edges;
        let shift = 64 - mask.count();
        let offset = table.len();

        // Carry-Rippler enumeration of every subset of the mask.
        let (mut occupancy, mut reference) = (Vec::new(), Vec::new());
        let mut b = 0u64;
        loop {
            occupancy.push(b);
            reference.push(sliding_attack(pt, s, Bitboard(b)));
            b = b.wrapping_sub(mask.0) & mask.0;
            if b == 0 {
                break;
            }
        }
        let size = occupancy.len();
        table.resize(offset + size, Bitboard::EMPTY);

        let mut rng = Prng::new(SEEDS[s.rank() as usize]);
        let mut epoch = vec![0u32; size];
        let mut attempt = 0u32;
        let magic = 'search: loop {
            let magic = loop {
                let m = rng.sparse_rand();
                if (m.wrapping_mul(mask.0) >> 56).count_ones() >= 6 {
                    break m;
                }
            };
            attempt += 1;
            for i in 0..size {
                let idx = (occupancy[i].wrapping_mul(magic) >> shift) as usize;
                if epoch[idx] < attempt {
                    epoch[idx] = attempt;
                    table[offset + idx] = reference[i];
                } else if table[offset + idx] != reference[i] {
                    continue 'search;
                }
            }
            break magic;
        };
        magics.push(Magic {
            mask,
            magic,
            offset,
            shift,
        });
    }
    (magics, table)
}

fn build_tables() -> Box<Tables> {
    let (rook_magics, rook_table) = init_magics(PieceType::Rook);
    let (bishop_magics, bishop_table) = init_magics(PieceType::Bishop);
    let mut t = Box::new(Tables {
        pawn_attacks: [[Bitboard::EMPTY; 64]; 2],
        pseudo_attacks: [[Bitboard::EMPTY; 64]; 7],
        line: [[Bitboard::EMPTY; 64]; 64],
        between: [[Bitboard::EMPTY; 64]; 64],
        rook_magics,
        rook_table,
        bishop_magics,
        bishop_table,
    });

    let leaper = |s: Square, steps: &[(i8, i8)]| {
        steps
            .iter()
            .filter_map(|&(df, dr)| step(s, df, dr))
            .fold(Bitboard::EMPTY, |b, to| b | to.bb())
    };
    for s in Square::all() {
        t.pawn_attacks[Color::White.idx()][s.idx()] =
            s.bb().shift(NORTH_WEST) | s.bb().shift(NORTH_EAST);
        t.pawn_attacks[Color::Black.idx()][s.idx()] =
            s.bb().shift(SOUTH_WEST) | s.bb().shift(SOUTH_EAST);
        t.pseudo_attacks[PieceType::Knight.idx()][s.idx()] = leaper(
            s,
            &[
                (1, 2),
                (2, 1),
                (2, -1),
                (1, -2),
                (-1, -2),
                (-2, -1),
                (-2, 1),
                (-1, 2),
            ],
        );
        t.pseudo_attacks[PieceType::King.idx()][s.idx()] = leaper(
            s,
            &[
                (1, 1),
                (1, 0),
                (1, -1),
                (0, -1),
                (-1, -1),
                (-1, 0),
                (-1, 1),
                (0, 1),
            ],
        );
        let bishop = sliding_attack(PieceType::Bishop, s, Bitboard::EMPTY);
        let rook = sliding_attack(PieceType::Rook, s, Bitboard::EMPTY);
        t.pseudo_attacks[PieceType::Bishop.idx()][s.idx()] = bishop;
        t.pseudo_attacks[PieceType::Rook.idx()][s.idx()] = rook;
        t.pseudo_attacks[PieceType::Queen.idx()][s.idx()] = bishop | rook;
    }

    for s1 in Square::all() {
        for pt in [PieceType::Bishop, PieceType::Rook] {
            for s2 in t.pseudo_attacks[pt.idx()][s1.idx()] {
                t.line[s1.idx()][s2.idx()] = (sliding_attack(pt, s1, Bitboard::EMPTY)
                    & sliding_attack(pt, s2, Bitboard::EMPTY))
                    | s1.bb()
                    | s2.bb();
                t.between[s1.idx()][s2.idx()] =
                    sliding_attack(pt, s1, s2.bb()) & sliding_attack(pt, s2, s1.bb());
            }
        }
        for s2 in Square::all() {
            t.between[s1.idx()][s2.idx()] |= s2.bb();
        }
    }
    t
}

/// Attacks of a piece of type `pt` (not a pawn) on `s` given `occupied`.
pub fn attacks_bb(pt: PieceType, s: Square, occupied: Bitboard) -> Bitboard {
    let t = tables();
    match pt {
        PieceType::Bishop => t.bishop_table[t.bishop_magics[s.idx()].index(occupied)],
        PieceType::Rook => t.rook_table[t.rook_magics[s.idx()].index(occupied)],
        PieceType::Queen => {
            attacks_bb(PieceType::Bishop, s, occupied) | attacks_bb(PieceType::Rook, s, occupied)
        }
        PieceType::Pawn => panic!("use pawn_attacks_bb for pawns"),
        _ => t.pseudo_attacks[pt.idx()][s.idx()],
    }
}

pub fn pawn_attacks_bb(c: Color, s: Square) -> Bitboard {
    tables().pawn_attacks[c.idx()][s.idx()]
}

/// Squares strictly between `s1` and `s2`, plus `s2` itself. When the squares
/// are not on a common line, just `s2` (Stockfish semantics).
pub fn between_bb(s1: Square, s2: Square) -> Bitboard {
    tables().between[s1.idx()][s2.idx()]
}

/// The full line through both squares, or empty if not aligned.
pub fn line_bb(s1: Square, s2: Square) -> Bitboard {
    tables().line[s1.idx()][s2.idx()]
}

pub fn aligned(s1: Square, s2: Square, s3: Square) -> bool {
    line_bb(s1, s2).contains(s3)
}
