use std::{
    ffi::{OsStr, OsString},
    io::{self, Read, Write},
    os::{fd::AsFd, unix::process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use rustix::{
    fs::{Access, OFlags, access, fcntl_getfl, fcntl_setfl},
    process::{Pid, Signal, kill_process_group},
};

use crate::error::Error;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const STDERR_LIMIT: usize = 64 * 1024;
const IDLE_DELAY: Duration = Duration::from_millis(5);
const PIPE_CHUNK: usize = 8192;

#[derive(Debug, Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The read-only verbs used by the Git adapter. Callers supply typed, validated
/// arguments and choose a cap appropriate for the parsed output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Version,
    RevParse,
    SymbolicRef,
    ShowRef,
    Config,
    ForEachRef,
    Log,
    MergeBase,
    CatFile,
    Show,
    DiffTree,
    Diff,
}

impl Operation {
    fn name(self) -> &'static str {
        match self {
            Self::Version => "version",
            Self::RevParse => "rev-parse",
            Self::SymbolicRef => "symbolic-ref",
            Self::ShowRef => "show-ref",
            Self::Config => "config",
            Self::ForEachRef => "for-each-ref",
            Self::Log => "log",
            Self::MergeBase => "merge-base",
            Self::CatFile => "cat-file",
            Self::Show => "show",
            Self::DiffTree => "diff-tree",
            Self::Diff => "diff",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum BranchCommand {
    Local,
    Validate,
    Init,
    Probe,
    Fetch,
    Push,
}

impl BranchCommand {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Local => "branch",
            Self::Validate => "check-ref-format",
            Self::Init => "init",
            Self::Probe => "ls-remote",
            Self::Fetch => "fetch",
            Self::Push => "push",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum SyncCommand {
    Status,
    RevList,
    MergeBase,
    Worktree,
    Merge,
}

impl SyncCommand {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::RevList => "rev-list",
            Self::MergeBase => "merge-base",
            Self::Worktree => "worktree",
            Self::Merge => "merge",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum WorkingCommand {
    Status,
    Diff,
    Hash,
    Files,
    Add,
    Reset,
    Apply,
    WriteTree,
    Commit,
}

impl WorkingCommand {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Diff => "diff",
            Self::Hash => "hash-object",
            Self::Files => "ls-files",
            Self::Add => "add",
            Self::Reset => "reset",
            Self::Apply => "apply",
            Self::WriteTree => "write-tree",
            Self::Commit => "commit",
        }
    }
}

#[derive(Debug)]
pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub status: ExitStatus,
}

impl Output {
    pub fn require_success(self, operation: Operation) -> Result<Self, Error> {
        if self.status.success() {
            Ok(self)
        } else {
            Err(Error::GitFailure {
                operation: operation.name(),
                status: self.status.code(),
                diagnostic: diagnostic(&self.stderr),
            })
        }
    }
}

#[derive(Debug)]
pub struct GitRunner {
    executable: PathBuf,
}

impl GitRunner {
    /// Finder does not inherit a login shell's Homebrew PATH.
    pub fn resolve_desktop() -> Result<Self, Error> {
        #[cfg(target_os = "macos")]
        for path in ["/opt/homebrew/bin/git", "/usr/local/bin/git"] {
            let executable = PathBuf::from(path);
            if executable.is_file() && access(&executable, Access::EXEC_OK).is_ok() {
                return Ok(Self { executable });
            }
        }
        Self::resolve()
    }

    pub fn resolve() -> Result<Self, Error> {
        let cwd = std::env::current_dir()?;
        let path = std::env::var_os("PATH").ok_or(Error::GitMissing)?;
        std::env::split_paths(&path)
            .map(|dir| cwd.join(dir).join("git"))
            .find(|path| path.is_file() && access(path, Access::EXEC_OK).is_ok())
            .map(|executable| Self { executable })
            .ok_or(Error::GitMissing)
    }

    /// Check the Git executable that this app actually found on PATH.
    pub fn require_supported_version(&self, directory: &Path) -> Result<(), Error> {
        let output = self
            .run(
                directory,
                Operation::Version,
                std::iter::empty::<&str>(),
                b"",
                1024,
                &Cancellation::default(),
            )?
            .require_success(Operation::Version)?;
        let (major, minor) = git_version(&output.stdout)
            .ok_or(Error::CorruptData("unexpected Git version output"))?;
        if (major, minor) < (2, 43) {
            return Err(Error::UnsupportedGit { major, minor });
        }
        Ok(())
    }

    pub fn run(
        &self,
        directory: &Path,
        operation: Operation,
        args: impl IntoIterator<Item = impl AsRef<OsStr>>,
        input: &[u8],
        stdout_limit: usize,
        cancellation: &Cancellation,
    ) -> Result<Output, Error> {
        let command = self.command(directory, operation, args);
        execute(command, input, stdout_limit, DEFAULT_TIMEOUT, cancellation)
    }

    pub(crate) fn run_patch(
        &self,
        directory: &Path,
        operation: Operation,
        args: impl IntoIterator<Item = impl AsRef<OsStr>>,
        cap: usize,
        lines: usize,
        cancellation: &Cancellation,
    ) -> Result<(Vec<u8>, bool), Error> {
        let command = self.command(directory, operation, args);
        match execute_capture(
            command,
            b"",
            cap,
            Some(lines),
            DEFAULT_TIMEOUT,
            cancellation,
        )? {
            Capture::Complete(out) => Ok((out.require_success(operation)?.stdout, false)),
            Capture::Truncated(bytes) => Ok((bytes, true)),
        }
    }

    /// Mutation commands are intentionally not exposed through the read-only runner.
    pub(super) fn run_branch(
        &self,
        directory: &Path,
        operation: BranchCommand,
        args: &[&str],
        helpers: &[String],
        file_transport: bool,
    ) -> Result<Output, Error> {
        let mut command = self.base_command(directory);
        command.args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "maintenance.auto=false",
            "-c",
            "gc.auto=0",
        ]);
        if !matches!(operation, BranchCommand::Local | BranchCommand::Validate) {
            // Only commands in the private temporary repository can use transport.
            command.envs([
                ("GIT_CONFIG_NOSYSTEM", "1"),
                ("GIT_CONFIG_GLOBAL", "/dev/null"),
                ("GIT_ASKPASS", "/bin/false"),
                ("SSH_ASKPASS", "/bin/false"),
                (
                    "GIT_SSH_COMMAND",
                    "ssh -oBatchMode=yes -oStrictHostKeyChecking=yes",
                ),
                (
                    "GIT_ALLOW_PROTOCOL",
                    if file_transport { "file" } else { "ssh:https" },
                ),
            ]);
            command.args([
                "-c",
                "credential.helper=",
                "-c",
                "http.followRedirects=false",
                "-c",
                "http.sslVerify=true",
                "-c",
                "submodule.recurse=false",
                "-c",
                "push.recurseSubmodules=no",
                "-c",
                "push.gpgSign=false",
                "-c",
                "fetch.writeCommitGraph=false",
            ]);
            for helper in helpers {
                command.arg("-c").arg(format!("credential.helper={helper}"));
            }
        }
        command.arg(operation.name());
        if file_transport && matches!(operation, BranchCommand::Push) {
            // File origins execute receive-pack on this machine. Keep their
            // hooks and checkout updates disabled too. This command is fixed;
            // the destination and refspecs are separate Git arguments.
            command.arg(
                "--receive-pack=git -c core.hooksPath=/dev/null -c receive.denyCurrentBranch=refuse receive-pack",
            );
        }
        command.args(args);
        execute(
            command,
            b"",
            64 * 1024,
            DEFAULT_TIMEOUT,
            &Cancellation::default(),
        )
    }

    pub(super) fn run_sync_local(
        &self,
        directory: &Path,
        operation: SyncCommand,
        args: &[&str],
    ) -> Result<Output, Error> {
        let mut command = self.base_command(directory);
        command.args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "maintenance.auto=false",
            "-c",
            "gc.auto=0",
            "-c",
            "rerere.enabled=false",
            "-c",
            "submodule.recurse=false",
            "-c",
            "merge.autoStash=false",
        ]);
        command.arg(operation.name()).args(args);
        execute(
            command,
            b"",
            8 * 1024 * 1024,
            DEFAULT_TIMEOUT,
            &Cancellation::default(),
        )
    }

    pub(super) fn update_tracking(&self, directory: &Path, commands: &[u8]) -> Result<(), Error> {
        let mut command = self.base_command(directory);
        command.args([
            "-c",
            "core.hooksPath=/dev/null",
            "update-ref",
            "--no-deref",
            "--stdin",
        ]);
        let out = execute(
            command,
            commands,
            64 * 1024,
            DEFAULT_TIMEOUT,
            &Cancellation::default(),
        )?;
        if out.status.success() {
            Ok(())
        } else {
            Err(Error::CorruptData(
                "origin tracking references changed locally",
            ))
        }
    }

    pub(super) fn run_working<const N: usize>(
        &self,
        directory: &Path,
        operation: WorkingCommand,
        args: &[&OsStr],
        input: &[u8],
        index: Option<&Path>,
        env: [(&str, &OsStr); N],
    ) -> Result<Output, Error> {
        let mut command = self.base_command(directory);
        // Only the explicitly requested commit may execute Git hooks.
        if !matches!(operation, WorkingCommand::Commit) {
            command.args(["-c", "core.hooksPath=/dev/null"]);
        }
        command.args([
            "-c",
            "maintenance.auto=false",
            "-c",
            "gc.auto=0",
            "-c",
            "core.splitIndex=false",
            "-c",
            "submodule.recurse=false",
        ]);
        if let Some(index) = index {
            command.env("GIT_INDEX_FILE", index);
        }
        command.envs(env);
        command.arg(operation.name()).args(args);
        execute(
            command,
            input,
            8 * 1024 * 1024,
            DEFAULT_TIMEOUT,
            &Cancellation::default(),
        )
    }

    pub(super) fn run_commit<const N: usize>(
        &self,
        directory: &Path,
        hooks: &OsStr,
        args: &[&OsStr],
        input: &[u8],
        index: &Path,
        env: [(&str, &OsStr); N],
    ) -> Result<Output, Error> {
        let mut command = self.base_command(directory);
        command.args([
            "-c",
            "maintenance.auto=false",
            "-c",
            "gc.auto=0",
            "-c",
            "core.splitIndex=false",
        ]);
        command
            .arg("-c")
            .arg(hooks)
            .arg(WorkingCommand::Commit.name())
            .args(args);
        command
            .env("GIT_INDEX_FILE", index)
            .env("GIT_GRAPH_GIT", &self.executable)
            .envs(env);
        execute(
            command,
            input,
            64 * 1024,
            DEFAULT_TIMEOUT,
            &Cancellation::default(),
        )
    }

    fn command(
        &self,
        directory: &Path,
        operation: Operation,
        args: impl IntoIterator<Item = impl AsRef<OsStr>>,
    ) -> Command {
        let mut command = self.base_command(directory);
        command.arg(operation.name()).args(args);
        command
    }

    fn base_command(&self, directory: &Path) -> Command {
        let mut command = Command::new(&self.executable);
        command.current_dir(directory).args([
            "--no-pager",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
        ]);
        isolate(&mut command, std::env::vars_os().map(|(key, _)| key));
        command
    }
}

fn git_version(output: &[u8]) -> Option<(u32, u32)> {
    let version = std::str::from_utf8(output)
        .ok()?
        .strip_prefix("git version ")?
        .split_whitespace()
        .next()?;
    let mut parts = version.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

fn isolate(command: &mut Command, keys: impl IntoIterator<Item = OsString>) {
    // Unlike env_clear, keep HOME so Git still applies legitimate system and
    // user configuration, including ownership and safe.directory checks.
    for key in keys {
        if key.as_encoded_bytes().starts_with(b"GIT_") {
            command.env_remove(key);
        }
    }
    command.envs([
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_OPTIONAL_LOCKS", "0"),
        ("GIT_NO_REPLACE_OBJECTS", "1"),
        ("GIT_NO_LAZY_FETCH", "1"),
        ("GIT_ALLOW_PROTOCOL", ""),
        ("LC_ALL", "C"),
    ]);
}

fn nonblocking(fd: impl AsFd) -> io::Result<()> {
    let flags = fcntl_getfl(&fd).map_err(io::Error::from)?;
    fcntl_setfl(fd, flags | OFlags::NONBLOCK).map_err(io::Error::from)
}

/// The process group is created at spawn. It is killed while the leader is
/// unreaped, so descendants retaining pipe descriptors do not block cleanup.
struct Running(Option<Child>);

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            if let Ok(raw) = i32::try_from(child.id()) {
                if let Some(pid) = Pid::from_raw(raw) {
                    let _ = kill_process_group(pid, Signal::Kill);
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

enum Capture {
    Complete(Output),
    Truncated(Vec<u8>),
}

fn execute(
    command: Command,
    input: &[u8],
    stdout_limit: usize,
    timeout: Duration,
    cancellation: &Cancellation,
) -> Result<Output, Error> {
    match execute_capture(command, input, stdout_limit, None, timeout, cancellation)? {
        Capture::Complete(out) => Ok(out),
        Capture::Truncated(_) => unreachable!("strict capture cannot truncate"),
    }
}

fn execute_capture(
    mut command: Command,
    mut input: &[u8],
    stdout_limit: usize,
    mut remaining_lines: Option<usize>,
    timeout: Duration,
    cancellation: &Cancellation,
) -> Result<Capture, Error> {
    if cancellation.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let start = Instant::now();
    let child = command
        .process_group(0)
        .stdin(if input.is_empty() {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut running = Running(Some(child));
    let child = running.0.as_mut().expect("spawned child");
    let mut stdin = child.stdin.take();
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    if let Some(pipe) = stdin.as_ref() {
        nonblocking(pipe)?;
    }
    if let Some(pipe) = stdout.as_ref() {
        nonblocking(pipe)?;
    }
    if let Some(pipe) = stderr.as_ref() {
        nonblocking(pipe)?;
    }

    let mut output = Vec::new();
    let mut diagnostics = Vec::new();
    loop {
        if cancellation.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if start.elapsed() >= timeout {
            return Err(Error::Timeout);
        }
        let mut progressed = if let Some(lines) = remaining_lines.as_mut() {
            match drain_patch(&mut stdout, &mut output, stdout_limit, lines)? {
                Some(progressed) => progressed,
                None => {
                    // Running's drop kills and reaps the process group. Only
                    // return text up to the last complete line.
                    let end = output
                        .iter()
                        .rposition(|&b| b == b'\n')
                        .map_or(0, |i| i + 1);
                    output.truncate(end);
                    return Ok(Capture::Truncated(output));
                }
            }
        } else {
            drain(&mut stdout, &mut output, stdout_limit, "Git stdout")?
        };
        progressed |= drain(&mut stderr, &mut diagnostics, STDERR_LIMIT, "Git stderr")?;
        if let Some(pipe) = stdin.as_mut() {
            match pipe.write(&input[..input.len().min(PIPE_CHUNK)]) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero).into()),
                Ok(n) => {
                    input = &input[n..];
                    progressed = true;
                    if input.is_empty() {
                        stdin = None;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {
                    stdin = None;
                }
                Err(e) if transient(&e) => {}
                Err(e) => return Err(e.into()),
            }
        }

        if stdout.is_none() && stderr.is_none() && stdin.is_none() {
            // Do not reap earlier: a descendant may still hold a pipe open.
            if let Some(status) = child.try_wait()? {
                running.0 = None;
                return Ok(Capture::Complete(Output {
                    stdout: output,
                    stderr: diagnostics,
                    status,
                }));
            }
        }
        if !progressed {
            thread::sleep(IDLE_DELAY.min(timeout.saturating_sub(start.elapsed())));
        }
    }
}

fn drain(
    pipe: &mut Option<impl Read>,
    output: &mut Vec<u8>,
    limit: usize,
    label: &'static str,
) -> Result<bool, Error> {
    let Some(reader) = pipe.as_mut() else {
        return Ok(false);
    };
    let mut buf = [0; PIPE_CHUNK];
    match reader.read(&mut buf) {
        Ok(0) => {
            *pipe = None;
            Ok(true)
        }
        Ok(n) => {
            if n > limit.saturating_sub(output.len()) {
                return Err(Error::ResourceLimit(label));
            }
            output.extend_from_slice(&buf[..n]);
            Ok(true)
        }
        Err(e) if transient(&e) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// None means a structural patch limit was exceeded intentionally.
fn drain_patch(
    pipe: &mut Option<impl Read>,
    output: &mut Vec<u8>,
    byte_limit: usize,
    lines: &mut usize,
) -> Result<Option<bool>, Error> {
    let Some(reader) = pipe.as_mut() else {
        return Ok(Some(false));
    };
    let mut buf = [0; PIPE_CHUNK];
    match reader.read(&mut buf) {
        Ok(0) => {
            *pipe = None;
            Ok(Some(true))
        }
        Ok(n) => {
            let capped = n.min(byte_limit.saturating_sub(output.len()));
            let mut end = capped;
            for (index, &byte) in buf[..capped].iter().enumerate() {
                if *lines == 0 {
                    end = index;
                    break;
                }
                if byte == b'\n' {
                    *lines -= 1;
                }
            }
            output.extend_from_slice(&buf[..end]);
            Ok((end == n).then_some(true))
        }
        Err(e) if transient(&e) => Ok(Some(false)),
        Err(e) => Err(e.into()),
    }
}

fn transient(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

pub(super) fn diagnostic(stderr: &[u8]) -> String {
    // Keep diagnostics single-line, bounded and free of URL credentials.
    String::from_utf8_lossy(stderr)
        .split_whitespace()
        .map(|word| {
            if word.contains("://") {
                "[URL omitted]".into()
            } else {
                word.chars().filter(|c| !c.is_control()).collect()
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
        .chars()
        .take(1024)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_version_parser_covers_upstream_ubuntu_and_apple_builds() {
        assert_eq!(git_version(b"git version 2.43.0\n"), Some((2, 43)));
        assert_eq!(git_version(b"git version 2.34.1\n"), Some((2, 34)));
        assert_eq!(
            git_version(b"git version 2.39.5 (Apple Git-154)\n"),
            Some((2, 39))
        );
        assert_eq!(git_version(b"git version 3.0.0.rc0\n"), Some((3, 0)));
        assert_eq!(git_version(b"unknown\n"), None);
    }

    #[test]
    fn desktop_checks_the_resolved_git_executable_not_the_package_database() {
        let dir = tempfile::tempdir().unwrap();
        // Let a separate shell write and close the test executable. If the
        // multithreaded test process opens it for writing, another test can
        // fork while the fd is open; the child briefly holds the inode and
        // exec returns ETXTBSY even after the writer has closed its own fd.
        let runner = |version: &str| {
            let executable = dir.path().join(format!("git-{version}"));
            let status = Command::new("/bin/sh")
                .args([
                    "-c",
                    r#"printf '%s' "$2" > "$1" && chmod 700 "$1""#,
                    "git-fixture",
                ])
                .arg(&executable)
                .arg(format!("#!/bin/sh\nprintf 'git version {version}\\n'\n"))
                .status()
                .unwrap();
            assert!(status.success());
            GitRunner { executable }
        };
        assert!(matches!(
            runner("2.34.1").require_supported_version(dir.path()),
            Err(Error::UnsupportedGit {
                major: 2,
                minor: 34
            })
        ));
        runner("2.43.0")
            .require_supported_version(dir.path())
            .unwrap();
    }

    #[test]
    fn patch_limit_preserves_complete_lines_and_distinguishes_exact_limit() {
        let timeout = Duration::from_secs(2);
        let cancel = Cancellation::default();
        let result = execute_capture(
            shell("printf 'a\nb\nxxxx'; sleep 30"),
            b"",
            8,
            Some(2),
            timeout,
            &cancel,
        )
        .unwrap();
        assert!(matches!(result, Capture::Truncated(bytes) if bytes == b"a\nb\n"));
        let result =
            execute_capture(shell("printf 'a\nb\n'"), b"", 4, Some(2), timeout, &cancel).unwrap();
        assert!(
            matches!(result, Capture::Complete(out) if out.stdout == b"a\nb\n" && out.status.success())
        );
        let result = execute_capture(
            shell("printf 'line\npartial'; sleep 30"),
            b"",
            8,
            Some(20),
            timeout,
            &cancel,
        )
        .unwrap();
        assert!(matches!(result, Capture::Truncated(bytes) if bytes == b"line\n"));
    }

    fn shell(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn reads_both_pipes_and_writes_stdin_without_deadlock() {
        let input = vec![b'x'; 200_000];
        let command = shell("printf progress >&2; cat; printf tail >&2");
        let out = execute(
            command,
            &input,
            input.len(),
            Duration::from_secs(5),
            &Cancellation::default(),
        )
        .unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout, input);
        assert_eq!(out.stderr, b"progresstail");
    }

    #[test]
    fn stdout_and_stderr_caps_are_hard() {
        let token = Cancellation::default();
        let t = Duration::from_secs(5);
        assert!(matches!(
            execute(shell("printf 1234"), b"", 3, t, &token),
            Err(Error::ResourceLimit("Git stdout"))
        ));
        assert!(matches!(
            execute(shell("yes x >&2"), b"", 1, t, &token),
            Err(Error::ResourceLimit("Git stderr"))
        ));
    }

    #[test]
    fn timeout_cleans_up_background_pipe_holder() {
        let start = Instant::now();
        let out = execute(
            shell("sleep 20 & exit"),
            b"",
            10,
            Duration::from_millis(100),
            &Cancellation::default(),
        );
        assert!(matches!(out, Err(Error::Timeout)));
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn cancellation_is_observed_even_without_pipe_activity() {
        let token = Cancellation::default();
        let trigger = token.clone();
        let cancelled = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            trigger.cancel();
        });
        let out = execute(shell("sleep 20"), b"", 10, Duration::from_secs(5), &token);
        cancelled.join().unwrap();
        assert!(matches!(out, Err(Error::Cancelled)));
        assert!(matches!(
            execute(shell("exit 12"), b"", 10, Duration::from_secs(5), &token),
            Err(Error::Cancelled)
        ));
    }

    #[test]
    fn isolation_clears_repository_config_trace_and_external_diff_overrides() {
        let names = [
            "GIT_DIR",
            "GIT_INDEX_FILE",
            "GIT_CONFIG_COUNT",
            "GIT_CONFIG_KEY_0",
            "GIT_TRACE2_EVENT",
            "GIT_EXTERNAL_DIFF",
        ];
        let mut command = shell("env");
        for name in names {
            command.env(name, "sentinel");
        }
        isolate(&mut command, names.into_iter().map(OsString::from));
        let out = execute(
            command,
            b"",
            64 * 1024,
            Duration::from_secs(5),
            &Cancellation::default(),
        )
        .unwrap();
        let env = String::from_utf8(out.stdout).unwrap();
        assert!(!env.contains("sentinel"));
        for entry in [
            "GIT_TERMINAL_PROMPT=0",
            "GIT_NO_REPLACE_OBJECTS=1",
            "GIT_ALLOW_PROTOCOL=",
            "GIT_NO_LAZY_FETCH=1",
        ] {
            assert!(env.lines().any(|line| line == entry), "{entry}");
        }
    }

    #[test]
    fn nonzero_exit_keeps_status_and_safe_diagnostic() {
        let command =
            shell("printf '\\033[31m bad https://secret@example.invalid/\\n' >&2; exit 7");
        let out = execute(
            command,
            b"",
            1024,
            Duration::from_secs(5),
            &Cancellation::default(),
        )
        .unwrap();
        match out.require_success(Operation::RevParse).unwrap_err() {
            Error::GitFailure {
                operation,
                status,
                diagnostic,
            } => {
                assert_eq!(operation, "rev-parse");
                assert_eq!(status, Some(7));
                assert!(!diagnostic.contains("secret"));
                assert!(!diagnostic.chars().any(char::is_control));
                assert!(diagnostic.contains("bad"));
            }
            error => panic!("{error}"),
        }
    }
}
