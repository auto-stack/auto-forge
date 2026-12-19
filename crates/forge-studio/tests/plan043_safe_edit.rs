use forge_app::ForgeAppSession;
use forge_runtime::live::PreservationAllowlist;
use forge_studio::workbench::WorkbenchUiState;
use std::fs;

#[test]
fn manual_save_preserves_draft_until_explicit_reset() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir(tmp.path().join("src")).unwrap();
    let file = tmp.path().join("src/main.at");
    let src = r#"widget App {
    msg { Start }
    model {
        var player_x int = 3
        var started bool = false
    }
    view {
        col {
            text `X: ${.player_x}`
            button "Start" { onclick: .Start }
        }
    }
    on {
        .Start -> {
            .started = true
        }
    }
}
"#;
    fs::write(&file, src).unwrap();
    let mut session = ForgeAppSession::open(tmp.path()).unwrap();
    session
        .enable_live_editing(PreservationAllowlist::default_app_and_game(), false)
        .unwrap();
    let mut editor = WorkbenchUiState::default();
    editor.sync_from_project(&session.project);
    let draft = src.replace("player_x int = 3", "player_x str = \"three\"");
    editor.set_editor_buffer(draft.clone());
    assert!(!editor.save_source_editor(&mut session).unwrap());
    assert!(session.pending_reset.is_some(), "{:?}", editor.editor_error);
    session.cancel_incompatible_reset();
    editor.select_file(&session.project, 0);
    assert!(editor.editor_dirty);
    assert_eq!(editor.editor_buffer, draft);
    assert_eq!(fs::read_to_string(&file).unwrap(), src);
    assert!(!editor.save_source_editor(&mut session).unwrap());
    session.confirm_incompatible_reset(None, false).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), draft);
}
