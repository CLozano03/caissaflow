use caissaflow::{Position, START_FEN, divide};
use std::process::ExitCode;

const USAGE: &str = "usage:\n  caissaflow                    UCI engine (reads commands from stdin)\n  caissaflow perft <depth> [fen]\n  caissaflow show [fen]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        caissaflow::uci::run();
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// The FEN may be passed quoted or as separate arguments.
fn position_from(rest: &[String]) -> Result<Position, String> {
    if rest.is_empty() {
        Position::from_fen(START_FEN)
    } else {
        Position::from_fen(&rest.join(" "))
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("show") => {
            print!("{}", position_from(&args[1..])?);
            Ok(())
        }
        Some("perft") => {
            let depth: u32 = args
                .get(1)
                .ok_or(USAGE)?
                .parse()
                .ok()
                .filter(|&d| d >= 1)
                .ok_or("depth must be a positive integer")?;
            let mut pos = position_from(&args[2..])?;
            let mut total = 0;
            for (m, nodes) in divide(&mut pos, depth) {
                println!("{m}: {nodes}");
                total += nodes;
            }
            println!("\nNodes searched: {total}");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}
