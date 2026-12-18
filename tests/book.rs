use caissaflow::book::{Book, polyglot_key};
use caissaflow::{GenType, Position, START_FEN, generate};

fn pos(fen: &str) -> Position {
    Position::from_fen(fen).unwrap()
}

fn entry(key: u64, mv: u16, weight: u16) -> Vec<u8> {
    [&key.to_be_bytes()[..], &mv.to_be_bytes(), &weight.to_be_bytes(), &[0; 4]].concat()
}

// Polyglot move: to_file | to_row<<3 | from_file<<6 | from_row<<9
const E2E4: u16 = 4 | 3 << 3 | 4 << 6 | 1 << 9;
const D2D4: u16 = 3 | 3 << 3 | 3 << 6 | 1 << 9;

#[test]
fn reference_keys() {
    // Values from the Polyglot format spec.
    assert_eq!(polyglot_key(&pos(START_FEN)), 0x463b96181691fc9c);
    assert_eq!(polyglot_key(&pos("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1")), 0x823c9b50fd114196);
}

#[test]
fn weighted_pick() {
    let k = polyglot_key(&pos(START_FEN));
    let bytes = [entry(k, E2E4, 3), entry(k, D2D4, 1)].concat();
    let book = Book::from_bytes(&bytes).unwrap();
    let p = pos(START_FEN);
    let got: Vec<String> = (0..4).map(|r| book.pick(&p, r).unwrap().to_string()).collect();
    assert_eq!(got, ["e2e4", "e2e4", "e2e4", "d2d4"]);
    assert!(generate(&p, GenType::Legal).iter().any(|m| m.to_string() == got[0]));
}

#[test]
fn miss_and_illegal_entries_give_none() {
    let k = polyglot_key(&pos(START_FEN));
    let illegal = 4 | 4 << 3 | 4 << 6 | 1 << 9; // e2e5
    let book = Book::from_bytes(&entry(k, illegal, 1)).unwrap();
    assert!(book.pick(&pos(START_FEN), 0).is_none());
    assert!(book.pick(&pos("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1"), 0).is_none());
}

#[test]
fn bad_files_are_errors() {
    assert!(Book::from_bytes(&[1, 2, 3]).is_err());
    assert!(Book::load(std::path::Path::new("/nonexistent/book.bin")).is_err());
}
