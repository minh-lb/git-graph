use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

pub fn repository_arg(args: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    let mut args = args
        .into_iter()
        .filter(|arg| !arg.as_encoded_bytes().starts_with(b"-psn_"));
    let first = args.next()?;
    (args.next().is_none() && !first.is_empty()).then(|| PathBuf::from(first))
}

pub fn title(path: Option<&Path>) -> String {
    let Some(name) = path.and_then(Path::file_name) else {
        return "Git Graph".into();
    };
    let name: String = name
        .to_string_lossy()
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect();
    if name.is_empty() {
        "Git Graph".into()
    } else {
        format!("Git Graph | {name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn optional_launch_directory_is_one_native_path_not_a_cli_command() {
        let none = std::iter::empty::<OsString>();
        assert!(repository_arg(none).is_none());
        assert_eq!(
            repository_arg([OsString::from("/tmp/Repo có dấu")]),
            Some(PathBuf::from("/tmp/Repo có dấu"))
        );
        assert!(repository_arg(["first", "second"].map(OsString::from)).is_none());
    }

    #[test]
    fn title_reports_the_loaded_repository_without_leaking_the_parent_path() {
        assert_eq!(title(None), "Git Graph");
        assert_eq!(
            title(Some(Path::new("/tmp/work/private-parent/Repo"))),
            "Git Graph | Repo"
        );
    }
}
