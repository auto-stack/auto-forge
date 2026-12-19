use forge_app::ForgeAppSession;
use forge_project::{EditIntent, EditKind, ForgeProject, ProjectError, SourceKey};
use forge_runtime::{LanguagePort, Selection, VerifiedKind, VerifiedWidgetElement};
use std::fs;

const SOURCE: &str = "src/front/app.at";
const VIEW: &str = r#"widget App {
    msg { Add, Reset }
    model { var count int = 0 }
    view {
        col {
            text "首页"
            text "任务" { style: "text-xl" }
            text `数量 ${.count}`
            text "完成"
            row {
                button "操作" { onclick: .Add }
                button "操作" { onclick: .Reset }
            }
            input "输入" { placeholder: "只改这里" }
        }
    }
    on {
        .Add -> { .count += 1 }
        .Reset -> { .count = 0 }
    }
}
"#;

fn fixture() -> (tempfile::TempDir, ForgeAppSession) {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("src/front")).unwrap();
    fs::write(tmp.path().join(SOURCE), VIEW).unwrap();
    let session = ForgeAppSession::open(tmp.path()).unwrap();
    (tmp, session)
}

fn selection(session: &ForgeAppSession, node: &VerifiedWidgetElement) -> Selection {
    Selection {
        project_id: session.project.revision.project_id.clone(),
        session_id: session.live.session_id,
        revision_seq: session.project.revision.seq,
        frame_seq: session.live.frame_seq,
        source_key: session.live.ui_source_key(&node.member_path),
        instance_path: vec![node.tag.clone()],
        is_readonly: false,
        readonly_reason: None,
    }
}

fn candidate(project: &ForgeProject, key: SourceKey) -> Result<String, ProjectError> {
    let change = project.plan_edit(&EditIntent {
        base_revision: project.revision.clone(),
        target: key,
        kind: EditKind::SetLiteralString("修改".into()),
        commit_token: "edit".into(),
    })?;
    Ok(project.preview_files_for_changeset(&change)?[SOURCE].clone())
}

#[test]
fn duplicated_buttons_and_direct_properties_rewrite_only_the_selected_span() {
    let (_tmp, session) = fixture();
    let col = &session.live.view_tree()[0];
    let row = col.children.iter().find(|n| n.tag == "row").unwrap();
    let first = selection(&session, &row.children[0]);
    let second = selection(&session, &row.children[1]);
    assert_ne!(first.source_key, second.source_key);
    let panel = session.build_inspector(&second);
    assert_eq!(panel.properties.len(), 1);
    assert_eq!(panel.properties[0].value_text, "操作");
    assert!(panel.properties[0].editable);
    let edited = candidate(&session.project, panel.properties[0].key.clone()).unwrap();
    assert_eq!(
        edited,
        VIEW.replace(r#""操作" { onclick: .Reset"#, r#""修改" { onclick: .Reset"#)
    );
    assert!(session
        .build_inspector(&selection(&session, col))
        .properties
        .is_empty());
    let input = col.children.iter().find(|n| n.tag == "input").unwrap();
    let input_panel = session.build_inspector(&selection(&session, input));
    let placeholder = input_panel
        .properties
        .iter()
        .find(|p| p.label == "placeholder")
        .unwrap();
    assert_eq!(
        candidate(&session.project, placeholder.key.clone()).unwrap(),
        VIEW.replace("只改这里", "修改")
    );
    let mut readonly = second;
    readonly.is_readonly = true;
    assert!(session
        .build_inspector(&readonly)
        .properties
        .iter()
        .all(|prop| !prop.editable));
}

#[test]
fn plain_and_styled_text_use_av_leaf_indices_and_dynamic_text_is_read_only() {
    let (_tmp, mut session) = fixture();
    let observation = session.live.observe().unwrap();
    let nodes: Vec<_> = session.live.view_tree()[0]
        .children
        .iter()
        .filter(|n| n.tag == "text")
        .collect();
    assert_eq!(nodes.len(), 4);
    for (idx, expected) in ["首页", "任务", "数量 0", "完成"].iter().enumerate() {
        assert_eq!(nodes[idx].text_index, Some(idx));
        assert_eq!(observation.texts[idx], *expected);
        let selected = selection(&session, nodes[idx]);
        let panel = session.build_inspector(&selected);
        let field = &panel.properties[0];
        let edit = candidate(&session.project, field.key.clone());
        if idx == 2 {
            assert!(!field.editable);
            assert!(panel.readonly_reason.is_some());
            assert!(matches!(edit, Err(ProjectError::UnsupportedEdit { .. })));
        } else {
            assert!(field.editable);
            assert_eq!(edit.unwrap(), VIEW.replace(*expected, "修改"));
        }
    }
}

#[test]
fn opposite_conditional_branches_with_the_same_label_have_different_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let src = r#"widget App {
    msg { Reset }
    model { var n int = 0 }
    view {
        col { if .n == 1 { text "值" } else { text "值" } }
    }
    on { .Reset -> { .n = 0 } }
}"#;
    fs::create_dir_all(tmp.path().join("src/front")).unwrap();
    fs::write(tmp.path().join(SOURCE), src).unwrap();
    let project = ForgeProject::open(tmp.path()).unwrap();
    let verified = LanguagePort::verify_project(&project.source_files).unwrap();
    let VerifiedKind::UiWidget { view_tree, .. } = verified.kind else {
        panic!("expected UI widget")
    };
    let cond = &view_tree[0].children[0];
    assert_eq!(cond.cond.as_deref(), Some("n == 1"));
    assert_ne!(
        cond.children[0].member_path,
        cond.else_children[0].member_path
    );
    let key = SourceKey::new(
        &project.revision.project_id,
        "app",
        "App",
        vec![],
        cond.else_children[0].member_path.clone(),
    );
    assert_eq!(
        candidate(&project, key).unwrap(),
        src.replace("else { text \"值\"", "else { text \"修改\"")
    );
}
