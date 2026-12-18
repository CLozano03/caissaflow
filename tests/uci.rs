use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// How long a test waits for an expected line before failing instead of hanging.
const TIMEOUT: Duration = Duration::from_secs(10);

struct Engine {
    child: Child,
    stdin: ChildStdin,
    out: Receiver<String>,
}

impl Engine {
    fn start() -> Engine {
        let mut child = Command::new(env!("CARGO_BIN_EXE_caissaflow"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let (tx, out) = channel();
        std::thread::spawn(move || {
            stdout
                .lines()
                .map_while(Result::ok)
                .try_for_each(|l| tx.send(l))
        });
        Engine { child, stdin, out }
    }

    fn send(&mut self, cmd: &str) {
        writeln!(self.stdin, "{cmd}").unwrap();
    }

    /// Reads lines until one starts with `prefix`; returns every line read.
    fn until(&mut self, prefix: &str) -> Vec<String> {
        let mut lines = Vec::new();
        loop {
            let line = self.out.recv_timeout(TIMEOUT).unwrap_or_else(|e| {
                let _ = self.child.kill();
                panic!("no {prefix} ({e}): {lines:?}")
            });
            let done = line.starts_with(prefix);
            lines.push(line);
            if done {
                return lines;
            }
        }
    }

    fn quit(mut self) {
        self.send("quit");
        assert!(self.child.wait().unwrap().success());
    }
}

#[test]
fn handshake_and_depth_limited_search() {
    let mut e = Engine::start();
    e.send("uci");
    let lines = e.until("uciok");
    assert!(lines.iter().any(|l| l.starts_with("id name CaissaFlow")));
    e.send("isready");
    e.until("readyok");

    // Black to move after 1.e4; only black moves are legal answers.
    e.send("position startpos moves e2e4");
    e.send("go depth 3");
    let lines = e.until("bestmove");
    assert!(
        lines.iter().any(|l| l.starts_with("info depth 3 ")),
        "{lines:?}"
    );
    let best = lines
        .last()
        .unwrap()
        .strip_prefix("bestmove ")
        .unwrap()
        .to_string();
    assert!(
        best.as_bytes()[1] == b'7' || best.as_bytes()[1] == b'8',
        "{best}"
    );
    e.quit();
}

#[test]
fn position_fen_finds_the_mate() {
    let mut e = Engine::start();
    e.send("position fen 6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1");
    e.send("go movetime 200");
    let lines = e.until("bestmove");
    assert_eq!(lines.last().unwrap(), "bestmove a1a8");
    assert!(
        lines.iter().any(|l| l.contains("score mate 1")),
        "{lines:?}"
    );
    e.quit();
}

#[test]
fn stop_ends_an_infinite_search() {
    let mut e = Engine::start();
    e.send("position startpos");
    e.send("go infinite");
    std::thread::sleep(std::time::Duration::from_millis(100));
    e.send("isready");
    e.until("readyok"); // answered while searching
    e.send("stop");
    let lines = e.until("bestmove");
    assert_ne!(lines.last().unwrap(), "bestmove 0000");
    e.quit();
}

#[test]
fn clock_search_returns_in_time() {
    let mut e = Engine::start();
    e.send("position startpos");
    let start = std::time::Instant::now();
    e.send("go wtime 3000 btime 3000 winc 0 binc 0");
    e.until("bestmove");
    // 3000 / 30 = 100 ms budget, with slack for slow CI.
    assert!(start.elapsed().as_millis() < 1000, "{:?}", start.elapsed());
    e.quit();
}

#[test]
fn illegal_move_is_reported_and_keeps_the_position() {
    let mut e = Engine::start();
    e.send("position startpos moves e2e5");
    e.send("go depth 1");
    let lines = e.until("bestmove");
    assert!(
        lines
            .iter()
            .any(|l| l == "info string position: illegal move e2e5"),
        "{lines:?}"
    );
    e.quit();
}

#[test]
fn node_and_mate_limits_end_the_search() {
    let mut e = Engine::start();
    e.send("position startpos");
    e.send("go nodes 20000");
    e.until("bestmove");
    e.send("position fen 6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1");
    e.send("go mate 1");
    assert_eq!(e.until("bestmove").last().unwrap(), "bestmove a1a8");
    e.quit();
}

#[test]
fn book_move_is_played_and_bad_book_falls_back() {
    // One entry: start position -> d2d4 (Polyglot key 463b96181691fc9c).
    let mut bin = 0x463b96181691fc9cu64.to_be_bytes().to_vec();
    bin.extend_from_slice(&(3u16 | 3 << 3 | 3 << 6 | 1 << 9).to_be_bytes());
    bin.extend_from_slice(&[0, 1, 0, 0, 0, 0]);
    let path = std::env::temp_dir().join(format!("cf_book_{}.bin", std::process::id()));
    std::fs::write(&path, bin).unwrap();

    let mut e = Engine::start();
    e.send(&format!("setoption name BookFile value {}", path.display()));
    e.send("position startpos");
    e.send("go depth 1");
    assert!(e.until("bestmove").last().unwrap().starts_with("bestmove d2d4"));

    e.send("setoption name BookFile value /nonexistent/x.bin");
    e.send("go depth 1");
    assert!(e.until("bestmove").last().unwrap().starts_with("bestmove "));
    e.send("quit");
    let _ = std::fs::remove_file(path);
}

#[test]
fn hash_option_is_advertised_and_accepted() {
    let mut e = Engine::start();
    e.send("uci");
    let lines = e.until("uciok");
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("option name Hash type spin")),
        "{lines:?}"
    );
    e.send("setoption name Hash value 1");
    e.send("ucinewgame");
    e.send("position startpos");
    e.send("go depth 3");
    e.until("bestmove");
    e.quit();
}
