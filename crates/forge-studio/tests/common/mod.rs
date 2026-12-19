//! Test processes consume the prebuilt player. Builds belong to the preparation stage.
use std::path::PathBuf;

pub fn ensure_player_exe() -> PathBuf {
    let candidate = std::env::current_exe()
        .expect("locate test")
        .parent()
        .and_then(|deps| deps.parent())
        .expect("locate profile directory")
        .join("forge-player.exe");
    assert!(
        candidate.is_file(),
        "Missing {}. Prepare with cargo build -p forge-player before integration tests.",
        candidate.display()
    );
    candidate
}
