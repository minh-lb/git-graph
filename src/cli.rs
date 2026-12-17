use std::{
    ffi::OsString,
    io::{self, IsTerminal},
    path::PathBuf,
    process::ExitCode,
};

use clap::{Parser, error::ErrorKind};

use crate::{
    domain::{HistoryLimit, Scope},
    error::{Error, Exit},
    git::{
        history::load_history,
        process::{Cancellation, GitRunner},
        repository::discover,
    },
    graph::{layout, route},
    plain::{safe_line, write_graph},
};

#[derive(Debug, Parser)]
#[command(version, about = "Read-only Git history explorer")]
pub struct Args {
    /// Show commits reachable from HEAD, branches, and commit-pointing tags.
    #[arg(long, conflicts_with = "branch")]
    pub all: bool,
    /// Show commits reachable from this exact branch.
    #[arg(long, value_name = "NAME", value_parser = clap::builder::NonEmptyStringValueParser::new())]
    pub branch: Option<String>,
    /// Maximum number of commits to display.
    #[arg(long, default_value_t = HistoryLimit::DEFAULT.get(), value_parser = clap::value_parser!(u32).range(1..=i64::from(HistoryLimit::MAX)))]
    limit: u32,
    /// Directory to inspect (defaults to the working directory).
    #[arg(long, value_name = "DIRECTORY", default_value = ".")]
    pub path: PathBuf,
    /// Force non-interactive text output.
    #[arg(long)]
    pub plain: bool,
    /// Use ASCII graph glyphs.
    #[arg(long)]
    pub ascii: bool,
    /// Disable colors.
    #[arg(long)]
    pub no_color: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Plain,
    Interactive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayOptions {
    pub mode: Mode,
    pub ascii: bool,
    pub color: bool,
}

impl Args {
    pub fn scope(&self) -> Scope {
        if let Some(branch) = &self.branch {
            Scope::Branch(branch.clone())
        } else if self.all {
            Scope::All
        } else {
            Scope::Head
        }
    }

    pub fn history_limit(&self) -> HistoryLimit {
        HistoryLimit::new(self.limit).expect("clap validates the same history limit")
    }

    pub fn display(&self, input_tty: bool, output_tty: bool, no_color_env: bool) -> DisplayOptions {
        DisplayOptions {
            mode: if self.plain || !input_tty || !output_tty {
                Mode::Plain
            } else {
                Mode::Interactive
            },
            ascii: self.ascii,
            color: output_tty && !self.no_color && !no_color_env,
        }
    }
}

struct SignalHandler(signal_hook::SigId);

impl Drop for SignalHandler {
    fn drop(&mut self) {
        signal_hook::low_level::unregister(self.0);
    }
}

pub fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    let parsed = match Args::try_parse_from(args) {
        Ok(args) => args,
        Err(error) => {
            let exit = match error.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => Exit::Success,
                _ => Exit::UsageError,
            };
            let _ = error.print();
            return exit.into();
        }
    };
    let display = parsed.display(
        std::io::stdin().is_terminal(),
        std::io::stdout().is_terminal(),
        std::env::var_os("NO_COLOR").is_some(),
    );
    let cancellation = Cancellation::default();
    let result = (|| {
        let _cancel_signal = SignalHandler(signal_hook::flag::register(
            signal_hook::consts::SIGINT,
            cancellation.signal_flag(),
        )?);
        let runner = GitRunner::resolve()?;
        let repository = discover(&runner, &parsed.path, &cancellation)?;
        let history = load_history(
            &runner,
            &repository,
            parsed.scope(),
            parsed.history_limit(),
            &cancellation,
        )?;
        let layout = layout(&history)?;
        let rows = route(&layout)?;
        if display.mode == Mode::Interactive {
            let mut preview = Vec::new();
            write_graph(
                &mut preview,
                &history,
                &layout,
                &rows[..rows.len().min(160)],
                DisplayOptions {
                    color: false,
                    ..display
                },
            )?;
            return crate::terminal::run(&String::from_utf8_lossy(&preview), &cancellation);
        }
        // Git has been reaped and plain output owns no terminal state. Exit
        // immediately on SIGINT even when a downstream consumer blocks write.
        let _plain_signal = SignalHandler(signal_hook::flag::register_conditional_shutdown(
            signal_hook::consts::SIGINT,
            i32::from(Exit::Interrupted as u8),
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
        )?);
        if cancellation.is_cancelled() {
            return Err(Error::Cancelled);
        }
        write_graph(
            io::BufWriter::new(io::stdout().lock()),
            &history,
            &layout,
            &rows,
            display,
        )
        .map_err(Error::Io)
    })();
    if cancellation.is_cancelled() {
        return Exit::Interrupted.into();
    }
    match result {
        Ok(()) => Exit::Success,
        Err(Error::Cancelled) => Exit::Interrupted,
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::BrokenPipe => Exit::Success,
        Err(error) => {
            eprintln!("{}", safe_line(&error.to_string(), 512));
            Exit::RuntimeError
        }
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_default_scope_limit_and_path() {
        let args = Args::try_parse_from(["git-graph"]).unwrap();
        assert_eq!(args.scope(), Scope::Head);
        assert_eq!(args.history_limit(), HistoryLimit::DEFAULT);
        assert_eq!(args.path, PathBuf::from("."));
    }

    #[test]
    fn flags_resolve_scope_display_and_color_independently() {
        let args =
            Args::try_parse_from(["git-graph", "--branch", "refs/remotes/origin/main"]).unwrap();
        assert_eq!(
            args.scope(),
            Scope::Branch("refs/remotes/origin/main".into())
        );
        assert_eq!(args.display(true, true, false).mode, Mode::Interactive);
        assert!(args.display(true, true, false).color);
        assert_eq!(args.display(false, true, false).mode, Mode::Plain);
        assert_eq!(args.display(true, false, false).mode, Mode::Plain);
        assert!(!args.display(true, false, false).color);
        assert!(!args.display(true, true, true).color);

        let args = Args::try_parse_from(["git-graph", "--all", "--plain", "--no-color", "--ascii"])
            .unwrap();
        assert_eq!(args.scope(), Scope::All);
        assert_eq!(
            args.display(true, true, false),
            DisplayOptions {
                mode: Mode::Plain,
                ascii: true,
                color: false
            }
        );
    }

    #[cfg(unix)]
    #[test]
    fn path_retains_os_native_bytes() {
        use std::os::unix::ffi::OsStringExt;
        let path = OsString::from_vec(vec![b'd', 0xff]);
        let args =
            Args::try_parse_from([OsString::from("git-graph"), "--path".into(), path.clone()])
                .unwrap();
        assert_eq!(args.path.as_os_str(), path);
    }
}
