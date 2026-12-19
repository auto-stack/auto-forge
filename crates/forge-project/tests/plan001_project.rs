use forge_project::{
    check_path_within_root, normalize_rel_path, Changeset, EditIntent, EditKind, FileEdit,
    FileEditKind, ForgeProject, ProjectError, PublishFault, SourceKey,
};
use std::fs;
use std::path::Path;
use tempfile::TempDir;

const COUNTER_SRC: &str = include_str!("../../../fixtures/plan001/counter/src/front/app.at");
const SHAPES_RES: &str = include_str!("../../../fixtures/plan001/shapes2d/src/resources.at");
const SHAPES_DEF: &str = include_str!("../../../fixtures/plan001/shapes2d/src/shapes.at");
const SHAPES_MAIN: &str = include_str!("../../../fixtures/plan001/shapes2d/src/main.at");

fn copy_counter(root: &Path) {
    let dest = root.join("src/front/app.at");
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::write(dest, COUNTER_SRC).unwrap();
}

fn copy_shapes2d(root: &Path) {
    let src_dir = root.join("src");
    fs::create_dir_all(&src_dir).unwrap();
    fs::write(src_dir.join("resources.at"), SHAPES_RES).unwrap();
    fs::write(src_dir.join("shapes.at"), SHAPES_DEF).unwrap();
    fs::write(src_dir.join("main.at"), SHAPES_MAIN).unwrap();
}

#[test]
fn v_project_open() {
    // 1. Open Counter & 2D multi-instance scene in a Chinese + space path.
    let tmp = TempDir::new().unwrap();
    let cn_counter = tmp.path().join("测试 工程").join("计数器");
    copy_counter(&cn_counter);

    let proj = ForgeProject::open(&cn_counter).expect("open Chinese/space Counter project");
    let pid = proj.revision.project_id.clone();
    let count_key = SourceKey::new(
        &pid,
        "app",
        "App",
        vec![],
        vec!["model".into(), "count".into()],
    );
    assert!(
        proj.source_index.get(&count_key).is_some(),
        "count model field indexed"
    );
    let reset_key = SourceKey::new(
        &pid,
        "app",
        "App",
        vec![],
        vec![
            "view".into(),
            "col[0]".into(),
            "row[0]".into(),
            "button[Reset]".into(),
        ],
    );
    let reset_entry = proj
        .source_index
        .get(&reset_key)
        .expect("Reset button indexed");
    let vspan = reset_entry.value_span.as_ref().expect("Reset label span");
    assert_eq!(&COUNTER_SRC[vspan.start..vspan.end], "\"Reset\"");

    // 2. Open 2D multi-instance project.
    let shapes_dir = tmp.path().join("测试 工程").join("图形 2D");
    copy_shapes2d(&shapes_dir);
    let shapes_proj = ForgeProject::open(&shapes_dir).expect("open 2D shapes");
    let spid = shapes_proj.revision.project_id.clone();
    let red_x_key = SourceKey::new(
        &spid,
        "main",
        "Main",
        vec!["red_disc".into()],
        vec!["x".into()],
    );
    let red_x = shapes_proj
        .source_index
        .get(&red_x_key)
        .expect("red_disc.x indexed");
    let x_span = red_x.value_span.as_ref().unwrap();
    assert_eq!(&SHAPES_MAIN[x_span.start..x_span.end], "-20.0");

    // 3. Bad source reports original file path and span.
    let bad_dir = tmp.path().join("bad_src");
    fs::create_dir_all(bad_dir.join("src")).unwrap();
    fs::write(
        bad_dir.join("src/app.at"),
        "widget Broken { model { var x int = ??? } }",
    )
    .unwrap();
    let err = ForgeProject::open(&bad_dir).unwrap_err();
    match err {
        ProjectError::SourceParseError { rel_path, .. } => {
            assert_eq!(rel_path, "src/app.at");
        }
        other => panic!("expected SourceParseError, got {other:?}"),
    }
}

#[test]
fn v_project_edit() {
    let tmp = TempDir::new().unwrap();
    let counter_dir = tmp.path().join("counter");
    copy_counter(&counter_dir);

    let mut proj = ForgeProject::open(&counter_dir).unwrap();
    let pid = proj.revision.project_id.clone();
    let orig_sha = proj.revision.files["src/front/app.at"].clone();

    // Edit Reset button label -> "Clear"
    let reset_key = SourceKey::new(
        &pid,
        "app",
        "App",
        vec![],
        vec![
            "view".into(),
            "col[0]".into(),
            "row[0]".into(),
            "button[Reset]".into(),
        ],
    );
    let cs = proj
        .plan_edit(&EditIntent {
            base_revision: proj.revision.clone(),
            target: reset_key,
            kind: EditKind::SetLiteralString("Clear".into()),
            commit_token: "tok-edit-1".into(),
        })
        .expect("plan label edit");
    let rev2 = proj.apply_changeset(&cs, None).expect("apply label edit");
    assert_ne!(rev2.files["src/front/app.at"], orig_sha);
    let updated_src = fs::read_to_string(counter_dir.join("src/front/app.at")).unwrap();
    assert!(updated_src.contains("button \"Clear\""));
    assert!(updated_src
        .contains("// Author note: keep this header comment byte-for-byte intact across edits."));

    drop(proj);
    let reopened = ForgeProject::open(&counter_dir).expect("reopen after label edit");
    assert_eq!(reopened.revision.seq, rev2.seq);
    assert!(reopened.source_files["src/front/app.at"].contains("button \"Clear\""));

    // Now test 2D multi-instance edit: only red_disc.x changes, untouched files stay byte-for-byte identical.
    let shapes_dir = tmp.path().join("shapes2d");
    copy_shapes2d(&shapes_dir);
    let mut sproj = ForgeProject::open(&shapes_dir).unwrap();
    let spid = sproj.revision.project_id.clone();
    let res_sha_before = sproj.revision.files["src/resources.at"].clone();
    let shapes_sha_before = sproj.revision.files["src/shapes.at"].clone();

    let red_x_key = SourceKey::new(
        &spid,
        "main",
        "Main",
        vec!["red_disc".into()],
        vec!["x".into()],
    );
    let scs = sproj
        .plan_edit(&EditIntent {
            base_revision: sproj.revision.clone(),
            target: red_x_key,
            kind: EditKind::SetLiteralNumber("12.5".into()),
            commit_token: "tok-shape-1".into(),
        })
        .unwrap();
    let srev2 = sproj.apply_changeset(&scs, None).unwrap();
    assert_eq!(srev2.files["src/resources.at"], res_sha_before);
    assert_eq!(srev2.files["src/shapes.at"], shapes_sha_before);
    let main_after = fs::read_to_string(shapes_dir.join("src/main.at")).unwrap();
    assert!(main_after.contains("x: 12.5"));
    assert!(main_after.contains("x: 25.0"));
    assert!(
        main_after.contains("// Author note: untouched comments must remain intact across edits.")
    );

    // Explicit RenameSymbol on scene instance `red_disc` -> `crimson_disc`
    let red_inst_key = SourceKey::new(&spid, "main", "Main", vec!["red_disc".into()], vec![]);
    let rename_cs = sproj
        .plan_edit(&EditIntent {
            base_revision: sproj.revision.clone(),
            target: red_inst_key,
            kind: EditKind::RenameSymbol {
                from: "red_disc".into(),
                to: "crimson_disc".into(),
            },
            commit_token: "tok-shape-rename".into(),
        })
        .unwrap();
    sproj.apply_changeset(&rename_cs, None).unwrap();
    let crimson_x = SourceKey::new(
        &spid,
        "main",
        "Main",
        vec!["crimson_disc".into()],
        vec!["x".into()],
    );
    assert!(
        sproj.source_index.get(&crimson_x).is_some(),
        "renamed instance key resolves"
    );
}

#[test]
fn v_project_undo() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("shapes_undo");
    copy_shapes2d(&dir);

    let mut proj = ForgeProject::open(&dir).unwrap();
    let pid = proj.revision.project_id.clone();
    let red_x_key = SourceKey::new(
        &pid,
        "main",
        "Main",
        vec!["red_disc".into()],
        vec!["x".into()],
    );

    // Accept #1: -20.0 -> 10.0
    let cs1 = proj
        .plan_edit(&EditIntent {
            base_revision: proj.revision.clone(),
            target: red_x_key.clone(),
            kind: EditKind::SetLiteralNumber("10.0".into()),
            commit_token: "u1".into(),
        })
        .unwrap();
    proj.apply_changeset(&cs1, None).unwrap();

    // Accept #2: 10.0 -> 45.0
    let cs2 = proj
        .plan_edit(&EditIntent {
            base_revision: proj.revision.clone(),
            target: red_x_key.clone(),
            kind: EditKind::SetLiteralNumber("45.0".into()),
            commit_token: "u2".into(),
        })
        .unwrap();
    proj.apply_changeset(&cs2, None).unwrap();
    assert!(proj.source_files["src/main.at"].contains("x: 45.0"));

    // Undo -> 10.0
    let u1 = proj.undo().unwrap();
    assert!(u1.runtime_reset_required);
    assert!(proj.source_files["src/main.at"].contains("x: 10.0"));

    // Redo -> 45.0
    let r1 = proj.redo().unwrap();
    assert!(r1.runtime_reset_required);
    assert!(proj.source_files["src/main.at"].contains("x: 45.0"));

    // Undo twice -> original -20.0
    proj.undo().unwrap();
    proj.undo().unwrap();
    assert!(proj.source_files["src/main.at"].contains("x: -20.0"));

    drop(proj);
    let reopened = ForgeProject::open(&dir).unwrap();
    assert!(reopened.source_files["src/main.at"].contains("x: -20.0"));
}

#[test]
fn v_project_fail() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("fail_proj");
    copy_shapes2d(&dir);

    let mut proj = ForgeProject::open(&dir).unwrap();
    let pid = proj.revision.project_id.clone();
    let stale_rev = proj.revision.clone();
    let red_x_key = SourceKey::new(
        &pid,
        "main",
        "Main",
        vec!["red_disc".into()],
        vec!["x".into()],
    );

    // 1. Apply valid edit #1
    let cs1 = proj
        .plan_edit(&EditIntent {
            base_revision: stale_rev.clone(),
            target: red_x_key.clone(),
            kind: EditKind::SetLiteralNumber("5.0".into()),
            commit_token: "tok-1".into(),
        })
        .unwrap();
    proj.apply_changeset(&cs1, None).unwrap();

    // 2. Duplicate commit token rejected
    let dup_err = proj
        .apply_changeset(
            &Changeset {
                base_revision: proj.revision.clone(),
                edits: vec![],
                assets: vec![],
                description: "dup".into(),
                commit_token: "tok-1".into(),
            },
            None,
        )
        .unwrap_err();
    assert!(matches!(dup_err, ProjectError::AlreadyApplied(_)));

    // 3. Stale revision rejected
    let stale_err = proj
        .plan_edit(&EditIntent {
            base_revision: stale_rev,
            target: red_x_key.clone(),
            kind: EditKind::SetLiteralNumber("99.0".into()),
            commit_token: "tok-stale".into(),
        })
        .unwrap_err();
    assert!(matches!(stale_err, ProjectError::StaleRevision { .. }));

    // 4. Multi-file publish fault on 2nd file -> open refuses until recover -> recover restores old rev -> legal edit succeeds!
    // Keep the candidate compilable so the fault reaches the publishing phase.
    let multi_cs = Changeset {
        base_revision: proj.revision.clone(),
        edits: vec![
            FileEdit {
                rel_path: "src/resources.at".into(),
                kind: FileEditKind::Modify,
                new_bytes: format!("// modified partial\n{SHAPES_RES}").into_bytes(),
                expected_base_sha: proj.revision.files.get("src/resources.at").cloned(),
            },
            FileEdit {
                rel_path: "src/main.at".into(),
                kind: FileEditKind::Modify,
                new_bytes: format!("// second file\n{}", proj.source_files["src/main.at"])
                    .into_bytes(),
                expected_base_sha: proj.revision.files.get("src/main.at").cloned(),
            },
        ],
        assets: vec![],
        description: "two-file fault".into(),
        commit_token: "tok-fault".into(),
    };
    let fault_err = proj
        .apply_changeset(&multi_cs, Some(PublishFault::FailAtFile(1)))
        .unwrap_err();
    assert!(matches!(
        fault_err,
        ProjectError::PublishFailed { index: 1, .. }
    ));

    // Managed reader refuses to open half-committed project before recovery
    assert!(matches!(
        ForgeProject::open(&dir).unwrap_err(),
        ProjectError::RecoveryRequired
    ));

    // Recover restores complete prior revision
    let report = ForgeProject::recover(&dir).unwrap();
    assert!(report.had_pending_journal);
    assert!(report
        .restored_files
        .contains(&"src/resources.at".to_string()));

    let mut recovered = ForgeProject::open(&dir).unwrap();
    assert_eq!(recovered.source_files["src/resources.at"], SHAPES_RES);
    assert!(recovered.source_files["src/main.at"].contains("x: 5.0"));

    // Legal edit succeeds cleanly after recovery
    let cs_ok = recovered
        .plan_edit(&EditIntent {
            base_revision: recovered.revision.clone(),
            target: red_x_key,
            kind: EditKind::SetLiteralNumber("15.0".into()),
            commit_token: "tok-after-recover".into(),
        })
        .unwrap();
    recovered.apply_changeset(&cs_ok, None).unwrap();
    assert!(recovered.source_files["src/main.at"].contains("x: 15.0"));

    // 5. External modification on disk detected and rejected
    fs::write(dir.join("src/resources.at"), "// external edit\n").unwrap();
    let ext_err = recovered
        .apply_file_edit_direct(
            FileEdit {
                rel_path: "src/shapes.at".into(),
                kind: FileEditKind::Modify,
                new_bytes: SHAPES_DEF.as_bytes().to_vec(),
                expected_base_sha: recovered.revision.files.get("src/shapes.at").cloned(),
            },
            "tok-ext",
        )
        .unwrap_err();
    assert!(matches!(ext_err, ProjectError::ExternalModification { .. }));
}

#[test]
fn v_project_auth() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("auth_proj");
    copy_counter(&dir);
    let outside = tmp.path().join("outside_secret.txt");
    fs::write(&outside, "SECRET_DO_NOT_READ").unwrap();

    // Path traversal, drive prefix, and .forge direct write must be rejected.
    for bad in [
        "../outside_secret.txt",
        "..\\outside_secret.txt",
        "/etc/passwd",
        "C:/Windows/System32/drivers/etc/hosts",
        ".forge/manifest.json",
        "src/../../escape.at",
    ] {
        assert!(
            normalize_rel_path(bad).is_err(),
            "expected normalize_rel_path to reject `{bad}`"
        );
        assert!(
            check_path_within_root(&dir, bad).is_err(),
            "expected check_path_within_root to reject `{bad}`"
        );
    }

    // Also test direct Changeset path escape rejection.
    let mut proj = ForgeProject::open(&dir).unwrap();
    let escape_cs = Changeset {
        base_revision: proj.revision.clone(),
        edits: vec![FileEdit {
            rel_path: "../escaped.at".into(),
            kind: FileEditKind::Create,
            new_bytes: b"bad".to_vec(),
            expected_base_sha: None,
        }],
        assets: vec![],
        description: "escape".into(),
        commit_token: "tok-escape".into(),
    };
    assert!(matches!(
        proj.apply_changeset(&escape_cs, None).unwrap_err(),
        ProjectError::PathUnauthorized { .. }
    ));
    assert!(!tmp.path().join("escaped.at").exists());

    // Windows symlink/junction test (if privilege allows creating symlink/junction, verify rejection;
    // on unprivileged Windows, NTFS junction via `cmd /c mklink /J` works without admin!).
    let outside_dir = tmp.path().join("outside_dir");
    fs::create_dir_all(&outside_dir).unwrap();
    fs::write(outside_dir.join("leak.at"), "node Leak {}").unwrap();
    let link_path = dir.join("linked_dir");

    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args([
                "/c",
                "mklink",
                "/J",
                &link_path.to_string_lossy(),
                &outside_dir.to_string_lossy(),
            ])
            .status();
        if let Ok(s) = status {
            if s.success() {
                let err = check_path_within_root(&dir, "linked_dir/leak.at").unwrap_err();
                assert!(
                    matches!(err, ProjectError::SymlinkEscape(_)),
                    "expected SymlinkEscape, got {err:?}"
                );
                assert!(matches!(
                    ForgeProject::open(&dir).unwrap_err(),
                    ProjectError::SymlinkEscape(_)
                ));
                // Clean up junction safely with rmdir (does NOT delete target!)
                let _ = std::process::Command::new("cmd")
                    .args(["/c", "rmdir", &link_path.to_string_lossy()])
                    .status();
            }
        }
    }
}
