//! UCI protocol loop. The search runs on its own thread so `stop`, `isready`
//! and `quit` are answered while it thinks.

use crate::book::Book;
use crate::movegen::{GenType, generate};
use crate::position::{Position, START_FEN};
use crate::search::{Limits, MAX_PLY, search_with};
use crate::tt::Tt;
use crate::types::Color;
use std::io::{self, BufRead};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DEFAULT_HASH_MB: usize = 16;

/// Reads UCI commands from stdin until `quit` or end of input.
pub fn run() {
    let mut pos = Position::from_fen(START_FEN).expect("start position is valid");
    let stop = Arc::new(AtomicBool::new(false));
    let tt = Arc::new(Mutex::new(Tt::new(DEFAULT_HASH_MB)));
    let mut worker: Option<JoinHandle<()>> = None;
    let mut book: Option<Arc<Book>> = None;

    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let tokens: Vec<&str> = line.split_whitespace().collect();
        match tokens.first().copied() {
            Some("uci") => {
                println!("id name CaissaFlow {}", env!("CARGO_PKG_VERSION"));
                println!("id author CaissaFlow developers");
                println!("option name Hash type spin default {DEFAULT_HASH_MB} min 0 max 4096");
                println!("option name BookFile type string default <empty>");
                println!("uciok");
            }
            Some("isready") => println!("readyok"),
            Some("ucinewgame") => {
                finish(&stop, &mut worker);
                pos = Position::from_fen(START_FEN).expect("start position is valid");
                tt.lock().unwrap().clear();
            }
            Some("position") => {
                finish(&stop, &mut worker);
                match parse_position(&tokens[1..]) {
                    Ok(p) => pos = p,
                    Err(e) => println!("info string {e}"),
                }
            }
            Some("setoption") => {
                finish(&stop, &mut worker);
                match tokens.get(2).copied() {
                    // setoption name Hash value N
                    Some(n) if n.eq_ignore_ascii_case("Hash") => {
                        if let Some(Ok(mb)) = tokens.get(4).map(|v| v.parse::<usize>()) {
                            tt.lock().unwrap().resize(mb.min(4096));
                        }
                    }
                    // setoption name BookFile value <path>
                    Some(n) if n.eq_ignore_ascii_case("BookFile") => {
                        let path = tokens.iter().position(|&x| x == "value").map(|i| tokens[i + 1..].join(" "));
                        book = match path.as_deref().map(str::trim).filter(|p| !p.is_empty() && *p != "<empty>") {
                            None => None,
                            Some(p) => Book::load(std::path::Path::new(p))
                                .map_err(|e| println!("info string {e}"))
                                .ok()
                                .map(Arc::new),
                        };
                    }
                    _ => {}
                }
            }
            Some("go") => {
                finish(&stop, &mut worker);
                stop.store(false, Ordering::Relaxed);
                let (limits, infinite) = parse_go(&tokens[1..], pos.side_to_move());
                let (mut pos, stop, book, tt) = (pos.clone(), Arc::clone(&stop), book.clone(), Arc::clone(&tt));
                worker = Some(thread::spawn(move || {
                    let roll = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
                    let best = match book.and_then(|b| b.pick(&pos, roll)) {
                        Some(m) => m,
                        None => search_with(&mut pos, &limits, &stop, &mut tt.lock().unwrap()).0,
                    };
                    // UCI: in infinite mode, bestmove is sent only after `stop`.
                    while infinite && !stop.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(1));
                    }
                    println!("bestmove {best}");
                }));
            }
            Some("stop") => finish(&stop, &mut worker),
            Some("quit") => break,
            _ => {}
        }
    }
    finish(&stop, &mut worker);
}

/// Stops the running search, if any, and waits for its `bestmove`.
fn finish(stop: &AtomicBool, worker: &mut Option<JoinHandle<()>>) {
    stop.store(true, Ordering::Relaxed);
    if let Some(handle) = worker.take() {
        handle.join().expect("search thread panicked");
    }
}

/// `startpos | fen <fen>` followed by optional `moves <uci>...`.
fn parse_position(t: &[&str]) -> Result<Position, String> {
    let moves_at = t.iter().position(|&x| x == "moves").unwrap_or(t.len());
    let mut pos = match t.first() {
        Some(&"startpos") => Position::from_fen(START_FEN),
        Some(&"fen") => Position::from_fen(&t[1..moves_at].join(" ")),
        _ => Err("position: expected startpos or fen".into()),
    }?;
    for &uci in t.get(moves_at + 1..).unwrap_or(&[]) {
        let m = generate(&pos, GenType::Legal)
            .iter()
            .copied()
            .find(|m| m.to_string() == uci)
            .ok_or_else(|| format!("position: illegal move {uci}"))?;
        pos.do_move(m);
    }
    Ok(pos)
}

/// Returns the search limits and whether the search is infinite (no time,
/// movetime, depth, nodes or mate given, or `infinite`). `mate N` searches
/// to depth `2N - 1`, enough to find a mate in N.
fn parse_go(t: &[&str], us: Color) -> (Limits, bool) {
    let num = |key: &str| -> Option<u64> {
        let i = t.iter().position(|&x| x == key)?;
        // Clocks can be negative when a GUI reports overstepped time.
        t.get(i + 1)?.parse::<i64>().ok().map(|v| v.max(0) as u64)
    };
    let (time, inc) = if us == Color::White { ("wtime", "winc") } else { ("btime", "binc") };
    let budget_ms = num("movetime").or_else(|| {
        num(time).map(|left| {
            let share = left / num("movestogo").unwrap_or(30).max(1) + num(inc).unwrap_or(0) / 2;
            share.min(left.saturating_sub(50)) // keep a safety margin for GUI lag
        })
    });
    let depth =
        num("depth").or_else(|| num("mate").map(|n| 2 * n.max(1) - 1)).map(|d| d.clamp(1, MAX_PLY as u64) as u32);
    let nodes = num("nodes");
    let infinite = t.contains(&"infinite") || (budget_ms.is_none() && depth.is_none() && nodes.is_none());
    let deadline = if infinite { None } else { budget_ms.map(|ms| Instant::now() + Duration::from_millis(ms)) };
    (Limits { depth: depth.unwrap_or(MAX_PLY), deadline, nodes }, infinite)
}
