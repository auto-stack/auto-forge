use forge_project::{
    export_source_package, import_source_package, AssetEdit, Changeset, FileEdit, FileEditKind,
    ForgeProject, ProjectError, PublishFault, SourcePackageError,
};
use std::{collections::BTreeMap, fs, path::Path};

const SOURCE: &str = "src/front/app.at";
const COUNTER: &str = include_str!("../../../fixtures/plan001/counter/src/front/app.at");
const ASSET: &str = "assets/logo.png";

fn create_project(root: &Path) {
    fs::create_dir_all(root.join("src/front")).unwrap();
    fs::create_dir_all(root.join("assets")).unwrap();
    fs::write(root.join(SOURCE), COUNTER).unwrap();
}

fn edit(project: &ForgeProject, token: &str) -> Changeset {
    Changeset {
        base_revision: project.revision.clone(),
        edits: vec![],
        assets: vec![],
        description: token.to_string(),
        commit_token: token.to_string(),
    }
}

fn replace_source(project: &ForgeProject, text: &str) -> FileEdit {
    FileEdit {
        kind: FileEditKind::Modify,
        rel_path: SOURCE.into(),
        expected_base_sha: Some(project.revision.files[SOURCE].clone()),
        new_bytes: text.as_bytes().to_vec(),
    }
}

#[test]
fn source_history_preserves_runtime_data_and_independent_design_saves() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    create_project(root);
    let data = root.join("app_data.json");
    let map = root.join("assets/level.json");
    fs::write(&data, b"{}").unwrap();
    fs::write(&map, b"{}").unwrap();
    let licenses = BTreeMap::from([("assets/level.json".to_string(), "MIT".to_string())]);
    let mut project = ForgeProject::open_with_asset_licenses(root, &licenses).unwrap();
    assert_eq!(project.asset_licenses().unwrap(), licenses);
    let mut change = edit(&project, "change-title");
    change
        .edits
        .push(replace_source(&project, &COUNTER.replace("Reset", "Clear")));
    let tasks = r#"{"tasks":["准备测试"]}"#;
    fs::write(&data, tasks).unwrap();
    fs::write(&map, b"[]").unwrap();
    project.apply_changeset(&change, None).unwrap();
    assert_eq!(project.asset_files["app_data.json"], tasks.as_bytes());
    assert!(project.asset_licenses().unwrap().is_empty());

    let latest = r#"{"tasks":["准备测试","发布"]}"#;
    fs::write(&data, latest).unwrap();
    fs::write(&map, b"[1]").unwrap();
    project.undo().unwrap();
    let mut reopened = ForgeProject::open(root).unwrap();
    assert_eq!(reopened.source_files[SOURCE], COUNTER);
    assert_eq!(reopened.asset_files["app_data.json"], latest.as_bytes());
    assert_eq!(reopened.asset_files["assets/level.json"], b"[1]");
    assert!(reopened.asset_licenses().unwrap().is_empty());
    reopened.redo().unwrap();
    assert!(reopened.asset_licenses().unwrap().is_empty());
    assert!(reopened.source_files[SOURCE].contains("Clear"));
    assert_eq!(fs::read_to_string(&data).unwrap(), latest);
    assert_eq!(fs::read(&map).unwrap(), b"[1]");

    let mut stale = edit(&reopened, "old-data");
    stale.assets.push(AssetEdit {
        rel_path: "app_data.json".into(),
        new_bytes: b"{}".to_vec(),
        license: "MIT".into(),
    });
    fs::write(&data, b"[2]").unwrap();
    assert!(matches!(
        reopened.apply_changeset(&stale, None),
        Err(ProjectError::ExternalModification { .. })
    ));
    assert_eq!(fs::read(&data).unwrap(), b"[2]");
}

#[test]
fn provenance_survives_reopen_undo_redo_and_source_package_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("author");
    create_project(&root);
    fs::write(root.join(ASSET), b"template").unwrap();
    let declared = BTreeMap::from([(ASSET.to_owned(), "BSD-2-Clause".to_owned())]);
    let mut project = ForgeProject::open_with_asset_licenses(&root, &declared).unwrap();
    assert_eq!(project.asset_licenses().unwrap(), declared);
    let mut change = edit(&project, "import");
    change.assets.push(AssetEdit {
        rel_path: ASSET.into(),
        new_bytes: b"replacement".to_vec(),
        license: "MIT".into(),
    });
    project.apply_changeset(&change, None).unwrap();
    let mut project = ForgeProject::open(&root).unwrap();
    assert_eq!(project.asset_licenses().unwrap()[ASSET], "MIT");
    project.undo().unwrap();
    assert_eq!(project.asset_files[ASSET], b"template");
    assert_eq!(project.asset_licenses().unwrap(), declared);
    project.redo().unwrap();
    assert_eq!(project.asset_files[ASSET], b"replacement");
    assert_eq!(project.asset_licenses().unwrap()[ASSET], "MIT");

    let pkg = dir.path().join("pkg");
    for license in ["MIT", "NOASSERTION", "not-an-allowed-license"] {
        let licenses = BTreeMap::from([(ASSET.to_owned(), (license.to_owned(), "studio".into()))]);
        let result = export_source_package(&project, &licenses, &[], &pkg);
        if license == "not-an-allowed-license" {
            assert!(matches!(
                result,
                Err(SourcePackageError::MissingAssetLicense { .. })
            ));
            continue;
        }
        result.unwrap();
        let (_, imported) = import_source_package(&pkg, &dir.path().join(license)).unwrap();
        assert_eq!(imported.asset_licenses().unwrap()[ASSET], license);
    }
    fs::write(root.join(ASSET), b"external replacement").unwrap();
    assert!(ForgeProject::open(&root)
        .unwrap()
        .asset_licenses()
        .unwrap()
        .is_empty());
}

#[test]
fn invalid_candidate_and_interrupted_metadata_commit_leave_prior_state_recoverable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    create_project(root);
    let mut project = ForgeProject::open(root).unwrap();
    let baseline = project.revision.clone();
    let mut bad = edit(&project, "bad");
    bad.edits.push(replace_source(
        &project,
        "widget Broken { model { var x int = ??? } }",
    ));
    assert!(matches!(
        project.apply_changeset(&bad, None),
        Err(ProjectError::SourceParseError { .. })
    ));
    assert_eq!(fs::read_to_string(root.join(SOURCE)).unwrap(), COUNTER);
    assert_eq!(ForgeProject::open(root).unwrap().revision, baseline);

    let mut valid = edit(&project, "import");
    valid.assets.push(AssetEdit {
        rel_path: ASSET.into(),
        new_bytes: b"logo".to_vec(),
        license: "MIT".into(),
    });
    // File 0 publishes the asset, 1 replaces history, 2 interrupts the manifest.
    assert!(matches!(
        project.apply_changeset(&valid, Some(PublishFault::FailAtFile(2))),
        Err(ProjectError::PublishFailed { index: 2, .. })
    ));
    assert!(matches!(
        project.apply_changeset(&valid, None),
        Err(ProjectError::RecoveryRequired)
    ));
    ForgeProject::recover(root).unwrap();
    let mut reopened = ForgeProject::open(root).unwrap();
    assert_eq!(reopened.revision, baseline);
    assert!(!root.join(ASSET).exists());
    assert!(reopened.asset_licenses().unwrap().is_empty());
    assert!(matches!(reopened.undo(), Err(ProjectError::NothingToUndo)));
    reopened.apply_changeset(&valid, None).unwrap();
    assert_eq!(reopened.asset_licenses().unwrap()[ASSET], "MIT");
}

#[test]
fn legacy_manifest_and_unmanaged_files_are_not_assigned_licenses() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    create_project(root);
    fs::write(root.join(ASSET), b"old").unwrap();
    for path in ["dist", ".forge-publish-123"] {
        fs::create_dir_all(root.join(path)).unwrap();
        fs::write(root.join(path).join("app.at"), "widget Broken {").unwrap();
    }
    let project = ForgeProject::open(root).unwrap();
    assert_eq!(project.source_files.len(), 1);
    let plain = forge_project::journal::read_manifest(root)
        .unwrap()
        .unwrap();
    fs::write(
        root.join(".forge/manifest.json"),
        serde_json::to_vec(&plain).unwrap(),
    )
    .unwrap();
    let mut legacy = ForgeProject::open(root).unwrap();
    assert!(legacy.asset_licenses().unwrap().is_empty());
    let source = replace_source(&legacy, &COUNTER.replace("Reset", "Clear"));
    legacy
        .apply_file_edit_direct(source, "legacy/src/app.at")
        .unwrap();
    legacy.undo().unwrap();
    assert_eq!(legacy.source_files[SOURCE], COUNTER);
    assert_eq!(legacy.asset_files[ASSET], b"old");
    assert!(legacy.asset_licenses().unwrap().is_empty());
}
