use caissaflow::bitboard::attacks_bb;
use caissaflow::{
    Bitboard, Color, GameState, GenType, Move, MoveType, PieceType, Position, START_FEN, generate,
};

fn sq(s: &str) -> caissaflow::Square {
    s.parse().unwrap()
}

fn find(pos: &Position, uci: &str) -> Move {
    *generate(pos, GenType::Legal)
        .iter()
        .find(|m| m.to_string() == uci)
        .unwrap_or_else(|| panic!("{uci} not legal"))
}

fn play(pos: &mut Position, moves: &str) {
    for uci in moves.split_whitespace() {
        let m = find(pos, uci);
        pos.do_move(m);
    }
}

#[test]
fn fen_round_trips() {
    for fen in [
        START_FEN,
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        "rnbqkbnr/ppp1p1pp/8/3pPp2/8/8/PPPP1PPP/RNBQKBNR w KQkq f6 0 3",
    ] {
        assert_eq!(Position::from_fen(fen).unwrap().fen(), fen);
    }
}

#[test]
fn invalid_fens_are_errors() {
    for fen in [
        "",
        "8/8/8 w - - 0 1",
        "rnbqkbnr/pppppppp/9/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNX w KQkq - 0 1",
        "8/8/8/8/8/8/8/K7 w - - 0 1",
        "4k3/8/8/8/8/8/8/4K3 x - - 0 1",
        "4k3/8/8/8/8/8/8/4K3 w X - 0 1",
        // Side not to move in check.
        "k3r3/8/8/8/8/8/8/4K3 b - - 0 1",
    ] {
        assert!(
            Position::from_fen(fen).is_err(),
            "{fen:?} should be rejected"
        );
    }
}

#[test]
fn impossible_castling_and_en_passant_are_dropped() {
    // No rook on h1, and no white pawn can capture on e6.
    let pos = Position::from_fen("4k3/8/8/4p3/8/8/8/4K3 w K e6 0 1").unwrap();
    assert_eq!(pos.fen(), "4k3/8/8/4p3/8/8/8/4K3 w - - 0 1");
}

#[test]
fn slider_attacks() {
    assert_eq!(
        attacks_bb(PieceType::Rook, sq("d4"), Bitboard::EMPTY).count(),
        14
    );
    assert_eq!(
        attacks_bb(PieceType::Bishop, sq("d4"), Bitboard::EMPTY).count(),
        13
    );
    assert_eq!(
        attacks_bb(PieceType::Knight, sq("a1"), Bitboard::EMPTY).count(),
        2
    );
    let blockers = sq("d6").bb() | sq("f4").bb();
    let rook = attacks_bb(PieceType::Rook, sq("d4"), blockers);
    assert!(rook.contains(sq("d6")) && !rook.contains(sq("d7")));
    assert!(rook.contains(sq("f4")) && !rook.contains(sq("g4")));
}

#[test]
fn square_attacked() {
    let pos = Position::from_fen(START_FEN).unwrap();
    assert!(pos.is_square_attacked(sq("f3"), Color::White));
    assert!(!pos.is_square_attacked(sq("e4"), Color::White));
    assert!(pos.is_square_attacked(sq("f6"), Color::Black));
}

#[test]
fn castling_through_attacked_square_is_illegal() {
    // Black rook on f8 covers f1: no kingside castling; queenside is fine.
    let pos = Position::from_fen("4kr2/8/8/8/8/8/8/R3K2R w KQ - 0 1").unwrap();
    let castles: Vec<String> = generate(&pos, GenType::Legal)
        .iter()
        .filter(|m| m.kind() == MoveType::Castling)
        .map(|m| m.to_string())
        .collect();
    assert_eq!(castles, ["e1c1"]);

    // Same for Black, which the C++ version never checked.
    let pos = Position::from_fen("r3k2r/8/8/8/8/8/8/3RK3 b kq - 0 1").unwrap();
    let castles: Vec<String> = generate(&pos, GenType::Legal)
        .iter()
        .filter(|m| m.kind() == MoveType::Castling)
        .map(|m| m.to_string())
        .collect();
    assert_eq!(castles, ["e8g8"]);
}

#[test]
fn castling_moves_the_rook_and_undo_restores() {
    let mut pos = Position::from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap();
    let before = pos.fen();
    let m = find(&pos, "e1g1");
    pos.do_move(m);
    assert_eq!(pos.fen(), "r3k2r/8/8/8/8/8/8/R4RK1 b kq - 1 1");
    pos.undo_move(m);
    assert_eq!(pos.fen(), before);
}

#[test]
fn en_passant_and_promotion() {
    let mut pos = Position::from_fen("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1").unwrap();
    play(&mut pos, "e5d6");
    assert_eq!(pos.fen(), "4k3/8/3P4/8/8/8/8/4K3 b - - 0 1");

    let mut pos = Position::from_fen("1n2k3/P7/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    play(&mut pos, "a7b8n");
    assert_eq!(pos.fen(), "1N2k3/8/8/8/8/8/8/4K3 b - - 0 1");
}

#[test]
fn checkmate_and_stalemate() {
    // Fool's mate.
    let mut pos = Position::from_fen(START_FEN).unwrap();
    play(&mut pos, "f2f3 e7e5 g2g4 d8h4");
    assert_eq!(pos.game_state(), GameState::Checkmate);

    let pos = Position::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
    assert_eq!(pos.game_state(), GameState::Stalemate);

    assert_eq!(
        Position::from_fen(START_FEN).unwrap().game_state(),
        GameState::Ongoing
    );
}

#[test]
fn fifty_move_rule() {
    let mut pos = Position::from_fen("4k3/8/8/8/8/8/8/R3K3 w - - 99 80").unwrap();
    assert_eq!(pos.game_state(), GameState::Ongoing);
    play(&mut pos, "a1a2");
    assert_eq!(pos.game_state(), GameState::FiftyMoveRule);

    // Checkmate on the 100th ply wins over the fifty-move rule.
    let mut pos = Position::from_fen("6k1/5ppp/8/8/8/8/8/R5K1 w - - 99 80").unwrap();
    play(&mut pos, "a1a8");
    assert_eq!(pos.game_state(), GameState::Checkmate);
}

#[test]
fn threefold_repetition() {
    let mut pos = Position::from_fen(START_FEN).unwrap();
    play(&mut pos, "g1f3 g8f6 f3g1 f6g8");
    assert_eq!(pos.repetitions(), 1);
    assert_eq!(pos.game_state(), GameState::Ongoing);
    play(&mut pos, "g1f3 g8f6 f3g1 f6g8");
    assert_eq!(pos.game_state(), GameState::ThreefoldRepetition);
}

#[test]
fn insufficient_material() {
    for fen in [
        "4k3/8/8/8/8/8/8/4K3 w - - 0 1",
        "4k3/8/8/8/8/8/8/4KB2 w - - 0 1",
        "4k3/8/8/8/8/8/8/4KN2 w - - 0 1",
        // Bishops on same-colored squares (f1 and c8 are both light).
        "2b1k3/8/8/8/8/8/8/4KB2 w - - 0 1",
    ] {
        assert_eq!(
            Position::from_fen(fen).unwrap().game_state(),
            GameState::InsufficientMaterial,
            "{fen}"
        );
    }
    for fen in [
        "4k3/8/8/8/8/8/8/3NKN2 w - - 0 1",
        "1b2k3/8/8/8/8/8/8/4KB2 w - - 0 1",
        "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1",
    ] {
        assert_eq!(
            Position::from_fen(fen).unwrap().game_state(),
            GameState::Ongoing,
            "{fen}"
        );
    }
}
