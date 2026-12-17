use std::process::Command;

fn git_graph() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_git-graph"));
    command.current_dir(std::env::temp_dir()).env("PATH", "");
    command
}

#[test]
fn help_works_without_git() {
    let output = git_graph().arg("--help").output().unwrap();
    assert!(output.status.success());
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Usage: git-graph")
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn version_works_without_git() {
    let output = git_graph().arg("--version").output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim_end(),
        concat!("git-graph ", env!("CARGO_PKG_VERSION"))
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn unexpected_arguments_return_usage_error() {
    for args in [&["--unknown"][..], &["--help", "--unknown"][..]] {
        let output = git_graph().args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8(output.stderr).unwrap().contains("--help"));
    }
}
