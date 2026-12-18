use std::fmt;
use std::ops::Not;
use std::str::FromStr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Color {
    White,
    Black,
}

impl Color {
    pub const ALL: [Color; 2] = [Color::White, Color::Black];

    pub const fn idx(self) -> usize {
        self as usize
    }

    /// Pawn push direction, in square-index units.
    pub const fn push(self) -> i8 {
        match self {
            Color::White => 8,
            Color::Black => -8,
        }
    }
}

impl Not for Color {
    type Output = Color;
    fn not(self) -> Color {
        match self {
            Color::White => Color::Black,
            Color::Black => Color::White,
        }
    }
}

/// Discriminants match Stockfish: index 0 of `by_type` holds all pieces.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PieceType {
    Pawn = 1,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl PieceType {
    pub const fn idx(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Piece {
    pub color: Color,
    pub kind: PieceType,
}

impl Piece {
    pub const fn new(color: Color, kind: PieceType) -> Piece {
        Piece { color, kind }
    }

    /// Dense index 0..12, used for Zobrist keys.
    pub const fn idx(self) -> usize {
        self.color.idx() * 6 + self.kind.idx() - 1
    }

    pub fn from_char(c: char) -> Option<Piece> {
        let kind = match c.to_ascii_lowercase() {
            'p' => PieceType::Pawn,
            'n' => PieceType::Knight,
            'b' => PieceType::Bishop,
            'r' => PieceType::Rook,
            'q' => PieceType::Queen,
            'k' => PieceType::King,
            _ => return None,
        };
        let color = if c.is_ascii_uppercase() {
            Color::White
        } else {
            Color::Black
        };
        Some(Piece::new(color, kind))
    }

    pub fn to_char(self) -> char {
        let c = b"pnbrqk"[self.kind.idx() - 1] as char;
        match self.color {
            Color::White => c.to_ascii_uppercase(),
            Color::Black => c,
        }
    }
}

/// Square index 0..64, a1 = 0, h8 = 63.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Square(u8);

impl Square {
    pub const A1: Square = Square(0);
    pub const B1: Square = Square(1);
    pub const C1: Square = Square(2);
    pub const D1: Square = Square(3);
    pub const E1: Square = Square(4);
    pub const F1: Square = Square(5);
    pub const G1: Square = Square(6);
    pub const H1: Square = Square(7);

    pub const fn new(file: u8, rank: u8) -> Square {
        debug_assert!(file < 8 && rank < 8);
        Square(rank * 8 + file)
    }

    pub const fn from_index(i: u8) -> Square {
        debug_assert!(i < 64);
        Square(i)
    }

    pub const fn idx(self) -> usize {
        self.0 as usize
    }

    pub const fn file(self) -> u8 {
        self.0 & 7
    }

    pub const fn rank(self) -> u8 {
        self.0 >> 3
    }

    /// Stockfish's `relative_square`: mirrors vertically for Black.
    pub const fn relative(self, c: Color) -> Square {
        match c {
            Color::White => self,
            Color::Black => Square(self.0 ^ 56),
        }
    }

    /// Caller guarantees the result stays on the board.
    pub const fn offset(self, delta: i8) -> Square {
        Square::from_index((self.0 as i8 + delta) as u8)
    }

    pub fn all() -> impl Iterator<Item = Square> {
        (0..64).map(Square)
    }
}

impl FromStr for Square {
    type Err = String;
    fn from_str(s: &str) -> Result<Square, String> {
        match s.as_bytes() {
            &[f @ b'a'..=b'h', r @ b'1'..=b'8'] => Ok(Square::new(f - b'a', r - b'1')),
            _ => Err(format!("invalid square '{s}'")),
        }
    }
}

impl fmt::Display for Square {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{}{}",
            (b'a' + self.file()) as char,
            (b'1' + self.rank()) as char
        )
    }
}

/// Castling right bit flags (Stockfish's `CastlingRights`).
pub mod castling {
    use super::Color;

    pub const WHITE_OO: u8 = 1;
    pub const WHITE_OOO: u8 = 2;
    pub const BLACK_OO: u8 = 4;
    pub const BLACK_OOO: u8 = 8;

    pub const fn kingside(c: Color) -> u8 {
        match c {
            Color::White => WHITE_OO,
            Color::Black => BLACK_OO,
        }
    }

    pub const fn queenside(c: Color) -> u8 {
        match c {
            Color::White => WHITE_OOO,
            Color::Black => BLACK_OOO,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MoveType {
    Normal,
    Promotion,
    EnPassant,
    Castling,
}

/// Stockfish layout: bits 0-5 destination, 6-11 origin, 12-13 promotion
/// piece (knight..queen), 14-15 move type. Unlike Stockfish (which encodes
/// castling as "king captures rook" for Chess960), castling stores the
/// king's destination square.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Move(u16);

impl Move {
    pub const NONE: Move = Move(0);

    pub const fn new(from: Square, to: Square) -> Move {
        Move((from.0 as u16) << 6 | to.0 as u16)
    }

    /// `promo` is ignored unless `kind` is `Promotion`; pass `Knight` otherwise.
    pub const fn make(kind: MoveType, from: Square, to: Square, promo: PieceType) -> Move {
        let promo_bits = (promo as u16).saturating_sub(PieceType::Knight as u16) & 3;
        Move((kind as u16) << 14 | promo_bits << 12 | (from.0 as u16) << 6 | to.0 as u16)
    }

    pub const fn from(self) -> Square {
        Square(((self.0 >> 6) & 0x3F) as u8)
    }

    pub const fn to(self) -> Square {
        Square((self.0 & 0x3F) as u8)
    }

    pub const fn kind(self) -> MoveType {
        match self.0 >> 14 {
            0 => MoveType::Normal,
            1 => MoveType::Promotion,
            2 => MoveType::EnPassant,
            _ => MoveType::Castling,
        }
    }

    pub const fn promotion(self) -> PieceType {
        match (self.0 >> 12) & 3 {
            0 => PieceType::Knight,
            1 => PieceType::Bishop,
            2 => PieceType::Rook,
            _ => PieceType::Queen,
        }
    }
}

/// UCI notation, e.g. `e2e4`, `e7e8q`.
impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if *self == Move::NONE {
            return write!(f, "0000");
        }
        write!(f, "{}{}", self.from(), self.to())?;
        if self.kind() == MoveType::Promotion {
            write!(
                f,
                "{}",
                Piece::new(Color::Black, self.promotion()).to_char()
            )?;
        }
        Ok(())
    }
}
