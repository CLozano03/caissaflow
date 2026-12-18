//! Iterative deepening negamax with alpha-beta and quiescence search.

use crate::eval::evaluate;
use crate::movegen::{GenType, generate};
use crate::position::Position;
use crate::tt::{Bound, Tt};
use crate::types::{Move, MoveType};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub const MATE: i32 = 32_000;
pub const MAX_PLY: u32 = 128;
const INF: i32 = MATE + 1;

pub struct Limits {
    /// Deepest iteration to run.
    pub depth: u32,
    /// Wall-clock time after which the search stops.
    pub deadline: Option<Instant>,
    /// Node count after which the search stops.
    pub nodes: Option<u64>,
}

struct Searcher<'a> {
    tt: &'a mut Tt,
    stop: &'a AtomicBool,
    deadline: Option<Instant>,
    max_nodes: Option<u64>,
    nodes: u64,
    killers: [[Move; 2]; MAX_PLY as usize + 1],
    /// Quiet-move cutoff scores by [from][to]; fresh for every search.
    history: Vec<i32>,
}

/// Searches `pos` and returns the best move and its score (centipawns, side to
/// move). Prints one UCI `info` line per completed iteration. Returns
/// `Move::NONE` when there are no legal moves. Depth 1 always completes, so a
/// move is returned even if `stop` is already set.
pub fn search(pos: &mut Position, limits: &Limits, stop: &AtomicBool) -> (Move, i32) {
    let (m, score, _) = search_with(pos, limits, stop, &mut Tt::new(16));
    (m, score)
}

/// Like [`search`], using (and filling) the given transposition table.
/// Also returns the node count.
pub fn search_with(
    pos: &mut Position,
    limits: &Limits,
    stop: &AtomicBool,
    tt: &mut Tt,
) -> (Move, i32, u64) {
    let mut s = Searcher {
        tt,
        stop,
        deadline: limits.deadline,
        max_nodes: limits.nodes,
        nodes: 0,
        killers: [[Move::NONE; 2]; MAX_PLY as usize + 1],
        history: vec![0; 64 * 64],
    };
    let start = Instant::now();
    let mut best: (Vec<Move>, i32) = (Vec::new(), 0);

    for depth in 1..=limits.depth.min(MAX_PLY) {
        let mut pv = Vec::new();
        // The previous iteration's best move is searched first.
        let score = s.negamax(pos, depth, 0, -INF, INF, &mut pv, best.0.first().copied());
        if depth > 1 && s.stop.load(Ordering::Relaxed) {
            break; // incomplete iteration: keep the previous result
        }
        best = (pv, score);
        let pv_str: Vec<String> = best.0.iter().map(Move::to_string).collect();
        println!(
            "info depth {depth} score {} nodes {} time {} pv {}",
            uci_score(score),
            s.nodes,
            start.elapsed().as_millis(),
            pv_str.join(" ")
        );
        if best.0.is_empty() || score.abs() >= MATE - depth as i32 {
            break; // no legal moves, or a mate already found within this depth
        }
    }
    (
        best.0.first().copied().unwrap_or(Move::NONE),
        best.1,
        s.nodes,
    )
}

fn uci_score(score: i32) -> String {
    if score.abs() >= MATE - MAX_PLY as i32 {
        let plies = MATE - score.abs();
        let moves = (plies + 1) / 2;
        format!("mate {}", if score > 0 { moves } else { -moves })
    } else {
        format!("cp {score}")
    }
}

/// Mate scores are stored relative to the node, not the root.
fn to_tt(score: i32, ply: u32) -> i32 {
    if score >= MATE - MAX_PLY as i32 {
        score + ply as i32
    } else if score <= -MATE + MAX_PLY as i32 {
        score - ply as i32
    } else {
        score
    }
}

fn from_tt(score: i32, ply: u32) -> i32 {
    if score >= MATE - MAX_PLY as i32 {
        score - ply as i32
    } else if score <= -MATE + MAX_PLY as i32 {
        score + ply as i32
    } else {
        score
    }
}

fn captured_value(pos: &Position, m: Move) -> i32 {
    match m.kind() {
        MoveType::EnPassant => 1,
        _ => pos.piece_on(m.to()).map_or(0, |p| p.kind.idx() as i32),
    }
}

fn is_capture(pos: &Position, m: Move) -> bool {
    captured_value(pos, m) > 0
}

impl Searcher<'_> {
    /// Higher searches first: TT move, captures (MVV-LVA), killers, history.
    fn order_score(
        &self,
        pos: &Position,
        m: Move,
        tt_move: Option<Move>,
        killers: &[Move; 2],
    ) -> i32 {
        if Some(m) == tt_move {
            return 1 << 30;
        }
        let victim = captured_value(pos, m);
        if victim > 0 {
            let attacker = pos.piece_on(m.from()).map_or(0, |p| p.kind.idx() as i32);
            return (1 << 24) + victim * 16 - attacker;
        }
        if m == killers[0] {
            return 1 << 23;
        }
        if m == killers[1] {
            return (1 << 23) - 1;
        }
        self.history[m.from().idx() * 64 + m.to().idx()]
    }

    fn reward_quiet(&mut self, m: Move, ply: u32, depth: u32) {
        let k = &mut self.killers[ply as usize];
        if k[0] != m {
            k[1] = k[0];
            k[0] = m;
        }
        let h = &mut self.history[m.from().idx() * 64 + m.to().idx()];
        *h = (*h + (depth * depth) as i32).min(1 << 22);
    }

    fn should_stop(&mut self) -> bool {
        self.nodes += 1;
        let out_of_time =
            self.nodes.is_multiple_of(2048) && self.deadline.is_some_and(|d| Instant::now() >= d);
        if out_of_time || self.max_nodes.is_some_and(|n| self.nodes >= n) {
            self.stop.store(true, Ordering::Relaxed);
        }
        self.stop.load(Ordering::Relaxed)
    }

    #[allow(clippy::too_many_arguments)]
    fn negamax(
        &mut self,
        pos: &mut Position,
        depth: u32,
        ply: u32,
        mut alpha: i32,
        beta: i32,
        pv: &mut Vec<Move>,
        first: Option<Move>,
    ) -> i32 {
        pv.clear();
        if ply > 0 && self.should_stop() {
            return 0;
        }
        if ply > 0
            && (pos.rule50_count() >= 100 || pos.repetitions() >= 1 || pos.insufficient_material())
        {
            return 0;
        }
        if depth == 0 || ply >= MAX_PLY {
            return self.quiescence(pos, ply, alpha, beta);
        }

        let key = pos.key();
        let mut first = first;
        if let Some(e) = self.tt.probe(key) {
            let score = from_tt(e.score, ply);
            let cut = match e.bound {
                Bound::Exact => true,
                Bound::Lower => score >= beta,
                Bound::Upper => score <= alpha,
            };
            if ply > 0 && e.depth >= depth && cut {
                return score;
            }
            if e.mv != Move::NONE {
                first = Some(e.mv);
            }
        }

        let mut moves: Vec<Move> = generate(pos, GenType::Legal).to_vec();
        if moves.is_empty() {
            return if pos.checkers().any() {
                -MATE + ply as i32
            } else {
                0
            };
        }
        let killers = self.killers[ply as usize];
        moves.sort_by_cached_key(|&m| -self.order_score(pos, m, first, &killers));
        let orig_alpha = alpha;
        let mut best_move = Move::NONE;

        let mut child = Vec::new();
        for m in moves {
            pos.do_move(m);
            let score = -self.negamax(pos, depth - 1, ply + 1, -beta, -alpha, &mut child, None);
            pos.undo_move(m);
            if ply > 0 && self.stop.load(Ordering::Relaxed) {
                return 0;
            }
            if score > alpha {
                alpha = score;
                best_move = m;
                pv.clear();
                pv.push(m);
                pv.extend_from_slice(&child);
                if alpha >= beta {
                    if !is_capture(pos, m) {
                        self.reward_quiet(m, ply, depth);
                    }
                    break;
                }
            }
        }
        let bound = if alpha >= beta {
            Bound::Lower
        } else if alpha > orig_alpha {
            Bound::Exact
        } else {
            Bound::Upper
        };
        self.tt
            .store(key, best_move, to_tt(alpha, ply), depth, bound);
        alpha
    }

    fn quiescence(&mut self, pos: &mut Position, ply: u32, mut alpha: i32, beta: i32) -> i32 {
        if self.should_stop() {
            return 0;
        }
        if ply >= MAX_PLY {
            return evaluate(pos);
        }
        let in_check = pos.checkers().any();
        if !in_check {
            let stand_pat = evaluate(pos);
            if stand_pat >= beta {
                return stand_pat;
            }
            alpha = alpha.max(stand_pat);
        }

        // In check every evasion is searched, so mates are not missed.
        let mut moves: Vec<Move> = if in_check {
            generate(pos, GenType::Legal).to_vec()
        } else {
            generate(pos, GenType::Captures)
                .iter()
                .copied()
                .filter(|&m| pos.legal(m))
                .collect()
        };
        if in_check && moves.is_empty() {
            return -MATE + ply as i32;
        }
        moves.sort_by_cached_key(|&m| -self.order_score(pos, m, None, &[Move::NONE; 2]));

        for m in moves {
            pos.do_move(m);
            let score = -self.quiescence(pos, ply + 1, -beta, -alpha);
            pos.undo_move(m);
            if self.stop.load(Ordering::Relaxed) {
                return 0;
            }
            if score > alpha {
                alpha = score;
                if alpha >= beta {
                    break;
                }
            }
        }
        alpha
    }
}
