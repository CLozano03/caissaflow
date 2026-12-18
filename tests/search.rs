use caissaflow::{Limits, MATE, Position, START_FEN, evaluate, search};
use std::sync::atomic::AtomicBool;

fn best(fen: &str, depth: u32) -> (String, i32) {
    let mut pos = Position::from_fen(fen).unwrap();
    let (m, score) = search(&mut pos, &Limits { depth, deadline: None, nodes: None }, &AtomicBool::new(false));
    (m.to_string(), score)
}

#[test]
fn start_position_is_balanced() {
    assert_eq!(evaluate(&Position::from_fen(START_FEN).unwrap()), 0);
}

#[test]
fn evaluation_is_color_symmetric() {
    let white = Position::from_fen("4k3/8/8/8/8/8/3Q4/4K3 w - - 0 1").unwrap();
    let black = Position::from_fen("4k3/3q4/8/8/8/8/8/4K3 b - - 0 1").unwrap();
    assert!(evaluate(&white) > 800);
    assert_eq!(evaluate(&white), evaluate(&black));
}

#[test]
fn finds_back_rank_mate_in_one() {
    assert_eq!(best("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", 3), ("a1a8".into(), MATE - 1));
}

#[test]
fn finds_mate_in_two() {
    // 1. Nf6+ gxf6 2. Bxf7#
    let fen = "r2qkb1r/pp2nppp/3p4/2pNN1B1/2BnP3/3P4/PPP2PPP/R2bK2R w KQkq - 1 1";
    assert_eq!(best(fen, 4), ("d5f6".into(), MATE - 3));
}

#[test]
fn captures_a_free_queen() {
    assert_eq!(best("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1", 3).0, "d1d5");
}

#[test]
fn does_not_leave_the_queen_en_prise() {
    // The queen on e4 is attacked by the d5 pawn, which is defended by c6.
    let (m, score) = best("7k/8/2p5/3p4/4Q3/8/8/4K3 w - - 0 1", 4);
    assert!(m.starts_with("e4") && m != "e4d5", "played {m}");
    assert!(score > 500, "score {score}");
}

#[test]
fn stalemate_and_checkmate_return_no_move() {
    assert_eq!(best("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1", 3), ("0000".into(), 0));
    assert_eq!(best("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1", 3).0, "0000");
}

#[test]
fn transposition_table_cuts_nodes_without_changing_result() {
    use caissaflow::{Tt, search_with};
    let fen = "r1bq1rk1/pp2bppp/2n1pn2/2pp4/3P1B2/2PBPN2/PP1N1PPP/R2QK2R w KQ - 0 8";
    let run = |mb| {
        let mut pos = Position::from_fen(fen).unwrap();
        let lim = Limits { depth: 6, deadline: None, nodes: None };
        search_with(&mut pos, &lim, &AtomicBool::new(false), &mut Tt::new(mb))
    };
    let (off, on) = (run(0), run(16));
    assert!(on.2 < off.2 * 9 / 10, "nodes with TT {} vs without {}", on.2, off.2);
    assert_eq!(on.0, off.0);
}

#[test]
fn move_ordering_cuts_nodes_without_changing_result() {
    use caissaflow::{Tt, search_with};
    // (fen, depth-6 nodes with only TT-move + MVV ordering, best move)
    let cases = [
        ("r1bq1rk1/pp2bppp/2n1pn2/2pp4/3P1B2/2PBPN2/PP1N1PPP/R2QK2R w KQ - 0 8", 811727u64, "e1g1"),
        ("2rq1rk1/pp3ppp/2n1pn2/3p4/2PP4/P1N1PN2/1B3PPP/R2QKB1R w KQ - 0 10", 1152590, "c4c5"),
    ];
    for (fen, base, mv) in cases {
        let mut pos = Position::from_fen(fen).unwrap();
        let lim = Limits { depth: 6, deadline: None, nodes: None };
        let r = search_with(&mut pos, &lim, &AtomicBool::new(false), &mut Tt::new(16));
        assert_eq!(r.0.to_string(), mv);
        assert!(r.2 < base * 9 / 10, "nodes {} vs baseline {base}", r.2);
    }
}

#[test]
fn aborted_search_does_not_poison_tt() {
    use caissaflow::{Tt, search_with};
    let fen = "r1bq1rk1/pp2bppp/2n1pn2/2pp4/3P1B2/2PBPN2/PP1N1PPP/R2QK2R w KQ - 0 1";
    let run = |tt: &mut Tt, depth, nodes| {
        let mut pos = Position::from_fen(fen).unwrap();
        let lim = Limits { depth, deadline: None, nodes };
        let (m, s, _) = search_with(&mut pos, &lim, &AtomicBool::new(false), tt);
        (m.to_string(), s)
    };
    let fresh = run(&mut Tt::new(16), 5, None);
    let mut tt = Tt::new(16);
    run(&mut tt, 12, Some(20_000));
    assert_eq!(run(&mut tt, 5, None).1, fresh.1);
}
