//! Perft results from https://www.chessprogramming.org/Perft_Results.
//! Deep runs: `cargo test --release -- --ignored`.

use caissaflow::{Position, perft};

const KIWIPETE: &str = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
const POS3: &str = "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1";
const POS4: &str = "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1";
const POS4_MIRRORED: &str = "r2q1rk1/pP1p2pp/Q4n2/bbp1p3/Np6/1B3NBn/pPPP1PPP/R3K2R b KQ - 0 1";
const POS5: &str = "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8";
const POS6: &str = "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10";

fn check(fen: &str, expected: &[u64]) {
    let mut pos = Position::from_fen(fen).unwrap();
    let before = pos.fen();
    let key = pos.key();
    for (depth, &nodes) in expected.iter().enumerate() {
        assert_eq!(
            perft(&mut pos, depth as u32 + 1),
            nodes,
            "{fen} depth {}",
            depth + 1
        );
    }
    // do_move/undo_move must restore the position exactly.
    assert_eq!(pos.fen(), before);
    assert_eq!(pos.key(), key);
}

#[test]
fn startpos() {
    check(caissaflow::START_FEN, &[20, 400, 8_902, 197_281]);
}

#[test]
fn kiwipete() {
    check(KIWIPETE, &[48, 2_039, 97_862]);
}

#[test]
fn position3() {
    check(POS3, &[14, 191, 2_812, 43_238]);
}

#[test]
fn position4() {
    check(POS4, &[6, 264, 9_467]);
    check(POS4_MIRRORED, &[6, 264, 9_467]);
}

#[test]
fn position5() {
    check(POS5, &[44, 1_486, 62_379]);
}

#[test]
fn position6() {
    check(POS6, &[46, 2_079, 89_890]);
}

#[test]
#[ignore]
fn deep() {
    check(
        caissaflow::START_FEN,
        &[20, 400, 8_902, 197_281, 4_865_609, 119_060_324],
    );
    check(KIWIPETE, &[48, 2_039, 97_862, 4_085_603, 193_690_690]);
    check(POS3, &[14, 191, 2_812, 43_238, 674_624, 11_030_083]);
    check(POS4, &[6, 264, 9_467, 422_333, 15_833_292]);
    check(POS5, &[44, 1_486, 62_379, 2_103_487, 89_941_194]);
    check(POS6, &[46, 2_079, 89_890, 3_894_594, 164_075_551]);
}
