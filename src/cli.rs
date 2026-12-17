use std::{ffi::OsString, process::ExitCode};

const HELP: &str =
    "git-graph: read-only Git history explorer\n\nUsage: git-graph [--help | --version]";

pub fn run(mut args: impl Iterator<Item = OsString>) -> ExitCode {
    let first = args.next();
    if args.next().is_some() {
        eprintln!("Unexpected arguments. Run git-graph --help.");
        return ExitCode::from(2);
    }
    match first.as_deref().and_then(|arg| arg.to_str()) {
        Some("--help" | "-h") => println!("{HELP}"),
        Some("--version" | "-V") => println!("git-graph {}", env!("CARGO_PKG_VERSION")),
        _ if first.is_none() => {
            eprintln!("Git history is not available yet. Run git-graph --help.");
            return ExitCode::FAILURE;
        }
        _ => {
            eprintln!("Unknown argument. Run git-graph --help.");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
