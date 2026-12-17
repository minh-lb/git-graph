use std::process::ExitCode;

fn main() -> ExitCode {
    git_graph::cli::run(std::env::args_os().skip(1))
}
