use std::{env, path::PathBuf};

pub fn directory() -> Option<PathBuf> {
    let home = || {
        env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let state = if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support")
    } else {
        env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| home().map(|home| home.join(".local/state")))?
    };
    Some(state.join("git-graph"))
}

/// The v0.4.0 Tauri app's app-data catalog (not WebView local storage).
pub fn legacy_catalog() -> Option<PathBuf> {
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());
    let data = if cfg!(target_os = "macos") {
        home?.join("Library/Application Support")
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| home.map(|p| p.join(".local/share")))?
    };
    Some(
        data.join("io.github.minh-lb.git-graph")
            .join("recent-repositories.json"),
    )
}
