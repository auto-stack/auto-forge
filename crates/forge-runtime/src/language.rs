use ace_av::age_package::{observe_lighting_env, ExecLimits, ObservedLightingEnvScene};
use ace_core::source::age_component::{
    compile_component_event_program, project_component_candidates, ComponentViewItem,
};
use ace_core::source::age_h0::LegacyWidgetAlias;
use ace_core::source::age_package::{
    compile_age_package, AgePackageCompilation, AgeResourceTarget, AgeSceneElement, AgeSceneValue,
};
use ace_core::source::ast::{BinOp, ExprKind, UnaryOp};
use ace_core::source::packages::{PackageModuleInput, PACKAGES_CAPABILITY};
use forge_project::model::sha256_hex;
use forge_project::source_map::{module_name_from_rel_path, view_member_segments};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDiagnostic {
    pub rel_path: String,
    pub stage: String,
    pub code: String,
    pub start: usize,
    pub end: usize,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectProfileKind {
    UiWidget,
    Scene2D,
    View3d,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VerifiedWidgetElement {
    pub tag: String,
    pub label: Option<String>,
    pub is_input: bool,
    pub onclick_msg: Option<String>,
    pub member_path: Vec<String>,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub bind_field: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub text_index: Option<usize>,
    #[serde(default)]
    pub src: Option<String>,
    #[serde(default)]
    pub cond: Option<String>,
    #[serde(default)]
    pub for_var: Option<String>,
    #[serde(default)]
    pub for_source: Option<String>,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub min_val: Option<f32>,
    #[serde(default)]
    pub max_val: Option<f32>,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub else_children: Vec<VerifiedWidgetElement>,
    #[serde(default)]
    pub children: Vec<VerifiedWidgetElement>,
}

/// Extract optional `// @theme <family> [dark|light]` directive from `.at` sources.
pub fn extract_project_theme_directive(
    files: &BTreeMap<String, String>,
) -> (Option<String>, Option<String>) {
    for src in files.values() {
        for line in src.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("// @theme") {
                let mut parts = rest.split_whitespace();
                let family = parts.next().map(|s| s.to_string());
                let mode = parts.next().map(|s| s.to_string());
                if family.is_some() {
                    return (family, mode);
                }
            }
        }
    }
    (None, None)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VerifiedSceneShape {
    pub instance_name: String,
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub rgba: [f32; 4],
    pub visible: bool,
}

pub enum VerifiedKind {
    UiWidget {
        entry_rel_path: String,
        source: String,
        node_name: String,
        elements: Vec<VerifiedWidgetElement>,
        view_tree: Vec<VerifiedWidgetElement>,
    },
    Scene2D {
        modules: Vec<(String, String)>,
        entry_module: String,
        compilation: Box<AgePackageCompilation>,
        node_name: String,
        shapes: Vec<VerifiedSceneShape>,
    },
    View3d {
        modules: Vec<(String, String)>,
        entry_module: String,
        compilation: Box<AgePackageCompilation>,
        node_name: String,
        observed: Box<ObservedLightingEnvScene>,
    },
}

pub struct VerifiedProject {
    pub profile: ProjectProfileKind,
    pub input_hash: String,
    pub kind: VerifiedKind,
}

pub struct LanguagePort;

impl LanguagePort {
    pub fn verify_project(
        files: &BTreeMap<String, String>,
    ) -> Result<VerifiedProject, Vec<SourceDiagnostic>> {
        if files.is_empty() {
            return Err(vec![SourceDiagnostic {
                rel_path: String::new(),
                stage: "bind".into(),
                code: "forge.empty-project".into(),
                start: 0,
                end: 0,
                message: "project contains no .at source files".into(),
            }]);
        }

        // Determine if this is a 3D AGE package (`view-3d`), 2D AGE package (`view-2d`),
        // or a single/entry UI widget (`widget App`).
        if files.values().any(|s| s.contains("view-3d")) {
            Self::verify_view3d(files)
        } else if files.values().any(|s| s.contains("view-2d")) {
            Self::verify_scene_2d(files)
        } else {
            Self::verify_ui_widget(files)
        }
    }

    fn verify_ui_widget(
        files: &BTreeMap<String, String>,
    ) -> Result<VerifiedProject, Vec<SourceDiagnostic>> {
        let (entry_rel_path, source) = files
            .iter()
            .find(|(p, _)| p.ends_with("app.at"))
            .or_else(|| files.iter().find(|(p, _)| p.ends_with(".at")))
            .ok_or_else(|| {
                vec![SourceDiagnostic {
                    rel_path: String::new(),
                    stage: "bind".into(),
                    code: "forge.no-entry".into(),
                    start: 0,
                    end: 0,
                    message: "no UI .at entry found".into(),
                }]
            })?;

        let caps = [
            "ac.runtime.text.v1".to_string(),
            "json.value/1".to_string(),
            "av.text.scan/1".to_string(),
        ];
        let _compiled = compile_component_event_program(
            source,
            entry_rel_path,
            LegacyWidgetAlias::Accept,
            &caps,
            None,
            true,
        )
        .map_err(|diags| {
            diags
                .into_iter()
                .map(|d| SourceDiagnostic {
                    rel_path: entry_rel_path.clone(),
                    stage: d.stage.as_str().to_string(),
                    code: d.code,
                    start: d.span.start,
                    end: d.span.end,
                    message: d.message,
                })
                .collect::<Vec<_>>()
        })?;
        let input_hash = sha256_hex(source.as_bytes());

        let candidates = project_component_candidates(source).map_err(|diags| {
            diags
                .into_iter()
                .map(|d| SourceDiagnostic {
                    rel_path: entry_rel_path.clone(),
                    stage: d.stage.as_str().to_string(),
                    code: d.code,
                    start: d.span.start,
                    end: d.span.end,
                    message: d.message,
                })
                .collect::<Vec<_>>()
        })?;

        let node = candidates.first().ok_or_else(|| {
            vec![SourceDiagnostic {
                rel_path: entry_rel_path.clone(),
                stage: "bind".into(),
                code: "forge.no-component".into(),
                start: 0,
                end: 0,
                message: "no component node found in entry".into(),
            }]
        })?;

        let mut elements = Vec::new();
        // The AV text list includes both plain and styled text, and excludes
        // for-loop bodies. Bind to its projected spans rather than incrementing
        // a second independent cursor through a different tree.
        let text_indices = node
            .view
            .texts
            .iter()
            .enumerate()
            .map(|(idx, text)| ((text.span.start, text.span.end), idx))
            .collect();
        let view_tree = collect_widget_tree(
            &node.view.tree,
            &["view".into()],
            &mut elements,
            &text_indices,
        );

        Ok(VerifiedProject {
            profile: ProjectProfileKind::UiWidget,
            input_hash,
            kind: VerifiedKind::UiWidget {
                entry_rel_path: entry_rel_path.clone(),
                source: source.clone(),
                node_name: node.name.name.clone(),
                elements,
                view_tree,
            },
        })
    }

    fn verify_scene_2d(
        files: &BTreeMap<String, String>,
    ) -> Result<VerifiedProject, Vec<SourceDiagnostic>> {
        let mut modules: Vec<(String, String)> = Vec::new();
        let mut module_to_rel: BTreeMap<String, String> = BTreeMap::new();
        for (rel_path, src) in files {
            if !rel_path.ends_with(".at") || rel_path == "pac.at" {
                continue;
            }
            let mod_id = module_name_from_rel_path(rel_path);
            module_to_rel.insert(mod_id.clone(), rel_path.clone());
            modules.push((mod_id, src.clone()));
        }
        let entry_module = if module_to_rel.contains_key("main") {
            "main".to_string()
        } else if module_to_rel.contains_key("app") {
            "app".to_string()
        } else {
            modules
                .first()
                .map(|(m, _)| m.clone())
                .unwrap_or_else(|| "main".into())
        };

        let inputs: Vec<PackageModuleInput> = modules
            .iter()
            .map(|(id, src)| PackageModuleInput {
                package: "app".into(),
                version: "1.0.0".into(),
                id: id.clone(),
                source: src.clone(),
                provider: None,
            })
            .collect();
        let caps = [PACKAGES_CAPABILITY.to_string()];
        let compiled = compile_age_package(
            &inputs,
            &format!("app::{entry_module}"),
            LegacyWidgetAlias::Accept,
            &caps,
        )
        .map_err(|diags| {
            diags
                .into_iter()
                .map(|d| {
                    let rel = module_to_rel
                        .get(&entry_module)
                        .cloned()
                        .unwrap_or_default();
                    SourceDiagnostic {
                        rel_path: rel,
                        stage: d.stage.as_str().to_string(),
                        code: d.code,
                        start: d.span.start,
                        end: d.span.end,
                        message: d.message,
                    }
                })
                .collect::<Vec<_>>()
        })?;

        let main_comp = compiled
            .description
            .components
            .iter()
            .find(|c| c.module == format!("app::{entry_module}"))
            .or_else(|| compiled.description.components.first())
            .ok_or_else(|| {
                vec![SourceDiagnostic {
                    rel_path: module_to_rel
                        .get(&entry_module)
                        .cloned()
                        .unwrap_or_default(),
                    stage: "bind".into(),
                    code: "forge.no-scene-component".into(),
                    start: 0,
                    end: 0,
                    message: "no scene component found".into(),
                }]
            })?;

        let shapes = extract_scene_shapes(&compiled, main_comp);
        let input_hash = compiled.input_hash.clone();
        let node_name = main_comp.name.clone();

        Ok(VerifiedProject {
            profile: ProjectProfileKind::Scene2D,
            input_hash,
            kind: VerifiedKind::Scene2D {
                modules,
                entry_module,
                compilation: Box::new(compiled),
                node_name,
                shapes,
            },
        })
    }

    fn verify_view3d(
        files: &BTreeMap<String, String>,
    ) -> Result<VerifiedProject, Vec<SourceDiagnostic>> {
        let mut modules: Vec<(String, String)> = Vec::new();
        let mut module_to_rel: BTreeMap<String, String> = BTreeMap::new();
        for (rel_path, src) in files {
            if !rel_path.ends_with(".at") || rel_path == "pac.at" {
                continue;
            }
            let mod_id = module_name_from_rel_path(rel_path);
            module_to_rel.insert(mod_id.clone(), rel_path.clone());
            modules.push((mod_id, src.clone()));
        }
        let entry_module = if module_to_rel.contains_key("main") {
            "main".to_string()
        } else if module_to_rel.contains_key("app") {
            "app".to_string()
        } else {
            modules
                .first()
                .map(|(m, _)| m.clone())
                .unwrap_or_else(|| "main".into())
        };

        let inputs: Vec<PackageModuleInput> = modules
            .iter()
            .map(|(id, src)| PackageModuleInput {
                package: "app".into(),
                version: "1.0.0".into(),
                id: id.clone(),
                source: src.clone(),
                provider: None,
            })
            .collect();
        let caps = [
            PACKAGES_CAPABILITY.to_string(),
            "age3d.resource".to_string(),
            "age3d.scene-asset.v1".to_string(),
            "age3d.opaque-pbr.v1".to_string(),
            "age3d.procedural-instancing.v1".to_string(),
            "age3d.lighting-env.v1".to_string(),
            "age3d.interaction-camera.v1".to_string(),
            "age3d.materials-postfx.v1".to_string(),
        ];
        let compiled = compile_age_package(
            &inputs,
            &format!("app::{entry_module}"),
            LegacyWidgetAlias::Accept,
            &caps,
        )
        .map_err(|diags| {
            diags
                .into_iter()
                .map(|d| {
                    let rel = module_to_rel
                        .get(&entry_module)
                        .cloned()
                        .unwrap_or_default();
                    SourceDiagnostic {
                        rel_path: rel,
                        stage: d.stage.as_str().to_string(),
                        code: d.code,
                        start: d.span.start,
                        end: d.span.end,
                        message: d.message,
                    }
                })
                .collect::<Vec<_>>()
        })?;

        let comp_idx = compiled
            .description
            .components
            .iter()
            .position(|c| c.module == format!("app::{entry_module}"))
            .or(if compiled.description.components.is_empty() {
                None
            } else {
                Some(0)
            })
            .ok_or_else(|| {
                vec![SourceDiagnostic {
                    rel_path: module_to_rel
                        .get(&entry_module)
                        .cloned()
                        .unwrap_or_default(),
                    stage: "bind".into(),
                    code: "forge.no-view3d-component".into(),
                    start: 0,
                    end: 0,
                    message: "no 3D scene component found".into(),
                }]
            })?;

        let node_name = compiled.description.components[comp_idx].name.clone();
        let input_hash = compiled.input_hash.clone();
        let observed = observe_lighting_env(&compiled, comp_idx, 0, None, &ExecLimits::default())
            .map_err(|msg| {
                vec![SourceDiagnostic {
                    rel_path: module_to_rel
                        .get(&entry_module)
                        .cloned()
                        .unwrap_or_default(),
                    stage: "observe".into(),
                    code: "forge.view3d-observe-failed".into(),
                    start: 0,
                    end: 0,
                    message: msg,
                }]
            })?
            .ok_or_else(|| {
                vec![SourceDiagnostic {
                    rel_path: module_to_rel
                        .get(&entry_module)
                        .cloned()
                        .unwrap_or_default(),
                    stage: "observe".into(),
                    code: "forge.view3d-empty".into(),
                    start: 0,
                    end: 0,
                    message: "view-3d scene produced no lighting/procedural content".into(),
                }]
            })?;

        Ok(VerifiedProject {
            profile: ProjectProfileKind::View3d,
            input_hash,
            kind: VerifiedKind::View3d {
                modules,
                entry_module,
                compilation: Box::new(compiled),
                node_name,
                observed: Box::new(observed),
            },
        })
    }
}

fn extract_expr_string(expr: &ace_core::source::ast::Expr) -> Option<String> {
    match &expr.kind {
        ExprKind::StrLit(s) => Some(s.clone()),
        ExprKind::IntLit(n) => Some(n.to_string()),
        ExprKind::BoolLit(b) => Some(b.to_string()),
        ExprKind::Var(v) => Some(v.name.clone()),
        ExprKind::Field { base, name } => {
            if matches!(&base.kind, ExprKind::Var(v) if v.name == "self") {
                Some(name.name.clone())
            } else {
                extract_expr_string(base).map(|b| format!("{b}.{}", name.name))
            }
        }
        ExprKind::TypedLit { ty, bits } => {
            let _ = ty;
            let f = f64::from_bits(*bits);
            if f.is_finite() {
                Some(f.to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Only pass conditions understood by AppDataStore::eval_condition.
fn view_condition(expr: &ace_core::source::ast::Expr) -> Option<String> {
    match &expr.kind {
        ExprKind::Binary { op, lhs, rhs } if matches!(op, BinOp::Eq | BinOp::Ne) => {
            let operator = if *op == BinOp::Eq { "==" } else { "!=" };
            Some(format!(
                "{} {operator} {}",
                extract_expr_string(lhs)?,
                extract_expr_string(rhs)?
            ))
        }
        ExprKind::Unary {
            op: UnaryOp::Not,
            operand,
        } => Some(format!("!{}", extract_expr_string(operand)?)),
        _ => extract_expr_string(expr),
    }
}

fn collect_widget_tree(
    items: &[ComponentViewItem],
    prefix: &[String],
    flat_inputs_buttons: &mut Vec<VerifiedWidgetElement>,
    text_indices: &BTreeMap<(usize, usize), usize>,
) -> Vec<VerifiedWidgetElement> {
    let mut tree = Vec::new();
    for (item, segment) in items.iter().zip(view_member_segments(items)) {
        let mut member = prefix.to_vec();
        member.push(segment);
        match item {
            ComponentViewItem::Text(text) => {
                tree.push(VerifiedWidgetElement {
                    tag: "text".into(),
                    label: extract_expr_string(&text.expr),
                    member_path: member,
                    text_index: text_indices.get(&(text.span.start, text.span.end)).copied(),
                    ..Default::default()
                });
            }
            ComponentViewItem::Element(el) => {
                let label = el.label.as_ref().and_then(|e| match &e.kind {
                    ExprKind::StrLit(s) => Some(s.clone()),
                    _ => extract_expr_string(e),
                });
                let mut onclick_msg = None;
                let mut placeholder = None;
                let mut bind_field = None;
                let mut style = None;
                let mut src = None;
                let mut cond = None;
                let mut for_var = None;
                let mut for_source = None;
                let mut options: Vec<String> = Vec::new();
                let mut min_val = None;
                let mut max_val = None;
                let mut page_id = None;

                for child in &el.items {
                    if let ComponentViewItem::Entry(entry) = child {
                        match entry.key.as_str() {
                            "onclick" | "onaction" | "onchange" | "ontoggle" | "onsubmit"
                            | "on_submit" => {
                                if let Some((ident, _)) = entry.message_call() {
                                    onclick_msg = Some(ident.name.clone());
                                } else if let ace_core::source::age_component::ComponentEntryValue::Expr(expr) = &entry.value {
                                    onclick_msg = extract_expr_string(expr);
                                }
                            }
                            "placeholder" => {
                                if let ace_core::source::age_component::ComponentEntryValue::Expr(
                                    expr,
                                ) = &entry.value
                                {
                                    placeholder = extract_expr_string(expr);
                                }
                            }
                            "style" | "class" => match &entry.value {
                                ace_core::source::age_component::ComponentEntryValue::Expr(
                                    expr,
                                ) => {
                                    if let ExprKind::StrLit(s) = &expr.kind {
                                        style = Some(s.clone());
                                    }
                                }
                                ace_core::source::age_component::ComponentEntryValue::ClassList(
                                    parts,
                                ) => {
                                    let joined: Vec<String> = parts
                                        .iter()
                                        .filter_map(|p| match p {
                                            ace_core::source::age_component::ComponentClassPart::Value(expr) => {
                                                match &expr.kind {
                                                    ExprKind::StrLit(s) => Some(s.clone()),
                                                    _ => None,
                                                }
                                            }
                                            _ => None,
                                        })
                                        .collect();
                                    if !joined.is_empty() {
                                        style = Some(joined.join(" "));
                                    }
                                }
                                _ => {}
                            },
                            "value" | "bind" | "text" | "model" | "checked" | "field" => {
                                if let ace_core::source::age_component::ComponentEntryValue::Expr(
                                    expr,
                                ) = &entry.value
                                {
                                    bind_field = extract_expr_string(expr);
                                }
                            }
                            "src" => {
                                if let ace_core::source::age_component::ComponentEntryValue::Expr(
                                    expr,
                                ) = &entry.value
                                {
                                    src = extract_expr_string(expr);
                                }
                            }
                            "when" | "visible" | "if_cond" | "cond" => {
                                if let ace_core::source::age_component::ComponentEntryValue::Expr(
                                    expr,
                                ) = &entry.value
                                {
                                    cond = extract_expr_string(expr);
                                }
                            }
                            "source" | "items" | "each" => {
                                if let ace_core::source::age_component::ComponentEntryValue::Expr(
                                    expr,
                                ) = &entry.value
                                {
                                    for_source = extract_expr_string(expr);
                                }
                            }
                            "var" | "as" => {
                                if let ace_core::source::age_component::ComponentEntryValue::Expr(
                                    expr,
                                ) = &entry.value
                                {
                                    for_var = extract_expr_string(expr);
                                }
                            }
                            "options" => {
                                if let ace_core::source::age_component::ComponentEntryValue::Expr(
                                    expr,
                                ) = &entry.value
                                {
                                    if let Some(raw) = extract_expr_string(expr) {
                                        let sep = if raw.contains('|') { '|' } else { ',' };
                                        options = raw
                                            .split(sep)
                                            .map(|s| s.trim().to_string())
                                            .filter(|s| !s.is_empty())
                                            .collect();
                                    }
                                }
                            }
                            "min" => {
                                if let ace_core::source::age_component::ComponentEntryValue::Expr(
                                    expr,
                                ) = &entry.value
                                {
                                    min_val = extract_expr_string(expr)
                                        .and_then(|s| s.parse::<f32>().ok());
                                }
                            }
                            "max" => {
                                if let ace_core::source::age_component::ComponentEntryValue::Expr(
                                    expr,
                                ) = &entry.value
                                {
                                    max_val = extract_expr_string(expr)
                                        .and_then(|s| s.parse::<f32>().ok());
                                }
                            }
                            "page" | "route" | "id" => {
                                if let ace_core::source::age_component::ComponentEntryValue::Expr(
                                    expr,
                                ) = &entry.value
                                {
                                    page_id = extract_expr_string(expr);
                                }
                            }
                            _ => {}
                        }
                    }
                }

                let is_input = matches!(el.tag.as_str(), "input" | "text_input");
                let text_index = if el.tag == "text" {
                    text_indices.get(&(el.span.start, el.span.end)).copied()
                } else {
                    None
                };

                let flat_node = VerifiedWidgetElement {
                    tag: el.tag.clone(),
                    label: label.clone(),
                    is_input,
                    onclick_msg: onclick_msg.clone(),
                    member_path: member.clone(),
                    placeholder: placeholder.clone().or_else(|| {
                        if is_input {
                            label.clone()
                        } else {
                            None
                        }
                    }),
                    bind_field: bind_field.clone(),
                    style: style.clone(),
                    text_index,
                    src,
                    cond,
                    for_var,
                    for_source,
                    options,
                    min_val,
                    max_val,
                    page_id,
                    else_children: Vec::new(),
                    children: Vec::new(),
                };
                if el.tag == "button" || is_input {
                    flat_inputs_buttons.push(flat_node.clone());
                }

                let children =
                    collect_widget_tree(&el.items, &member, flat_inputs_buttons, text_indices);
                tree.push(VerifiedWidgetElement {
                    children,
                    ..flat_node
                });
            }
            ComponentViewItem::Cond(c) => {
                let mut branch = member.clone();
                branch.push("then".into());
                let then_children =
                    collect_widget_tree(&c.then_items, &branch, flat_inputs_buttons, text_indices);
                branch.pop();
                branch.push("else".into());
                let else_children =
                    collect_widget_tree(&c.else_items, &branch, flat_inputs_buttons, text_indices);
                tree.push(VerifiedWidgetElement {
                    tag: "if".to_string(),
                    label: None,
                    is_input: false,
                    onclick_msg: None,
                    member_path: member,
                    placeholder: None,
                    bind_field: None,
                    style: None,
                    text_index: None,
                    src: None,
                    cond: view_condition(&c.cond),
                    for_var: None,
                    for_source: None,
                    options: Vec::new(),
                    min_val: None,
                    max_val: None,
                    page_id: None,
                    else_children,
                    children: then_children,
                });
            }
            ComponentViewItem::For(f) => {
                let children =
                    collect_widget_tree(&f.items, &member, flat_inputs_buttons, text_indices);
                tree.push(VerifiedWidgetElement {
                    tag: "for".to_string(),
                    label: None,
                    is_input: false,
                    onclick_msg: None,
                    member_path: member,
                    placeholder: None,
                    bind_field: None,
                    style: None,
                    text_index: None,
                    src: None,
                    cond: None,
                    for_var: Some(f.value.clone()),
                    for_source: extract_expr_string(&f.iter),
                    options: Vec::new(),
                    min_val: None,
                    max_val: None,
                    page_id: None,
                    else_children: Vec::new(),
                    children,
                });
            }
            ComponentViewItem::Entry(_) => {}
        }
    }
    tree
}

fn extract_scene_shapes(
    compiled: &AgePackageCompilation,
    comp: &ace_core::source::age_package::AgePackageComponent,
) -> Vec<VerifiedSceneShape> {
    let mut out = Vec::new();
    for row in &comp.scene {
        let mut x = 0.0_f32;
        let mut y = 0.0_f32;
        let mut width = 20.0_f32;
        let mut height = 20.0_f32;
        let mut visible = true;
        let mut rgba = [0.7_f32, 0.7, 0.7, 1.0];

        for (k, v) in &row.cpu {
            match (k.as_str(), v) {
                ("x", AgeSceneValue::Float(f)) => x = *f,
                ("y", AgeSceneValue::Float(f)) => y = *f,
                ("diameter", AgeSceneValue::Float(d)) => {
                    width = *d;
                    height = *d;
                }
                ("position", AgeSceneValue::Floats(vals)) if vals.len() >= 2 => {
                    x = vals[0];
                    y = vals[1];
                }
                ("size", AgeSceneValue::Floats(vals)) if vals.len() >= 2 => {
                    width = vals[0];
                    height = vals[1];
                }
                ("visible", AgeSceneValue::Bool(b)) => visible = *b,
                _ => {}
            }
        }

        // Also resolve color from checked `compiled.description.resources`.
        for rref in &comp.resource_refs {
            if rref.row == row.name {
                if let AgeResourceTarget::Resource { module, name, .. } = &rref.target {
                    if let Some(res) = compiled
                        .description
                        .resources
                        .iter()
                        .find(|r| &r.name == name && &r.module == module)
                    {
                        if res.args.len() == 4 {
                            if let (
                                ace_core::source::age_package::AgeResourceArg::Float(r),
                                ace_core::source::age_package::AgeResourceArg::Float(g),
                                ace_core::source::age_package::AgeResourceArg::Float(b),
                                ace_core::source::age_package::AgeResourceArg::Float(a),
                            ) = (&res.args[0], &res.args[1], &res.args[2], &res.args[3])
                            {
                                rgba = [*r, *g, *b, *a];
                            }
                        }
                    }
                }
            }
        }

        let resolved_kind = match &row.element {
            AgeSceneElement::Shape2d => "shape2d".to_string(),
            AgeSceneElement::Node { node, .. } => node.clone(),
            _ => row.kind.clone(),
        };

        out.push(VerifiedSceneShape {
            instance_name: row.name.clone(),
            kind: resolved_kind,
            x,
            y,
            width,
            height,
            rgba,
            visible,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_extended_app_controls_and_metadata() {
        let src = r#"// @theme Solarized dark
widget TaskFlow {
    msg {
        Refresh
    }
    model {
        var count int = 2
    }
    on {
        .Refresh -> { .count += 1 }
    }
    view {
        col {
            style: "p-4 gap-3"
            row {
                image "Logo" {
                    src: "assets/logo.png"
                }
                text "TaskFlow · Page #{kv.active_page} · #{todos.done}/#{todos.total}" {
                    style: "text-xl"
                }
                progress "Done" {
                    bind: "@todos.ratio"
                    min: 0
                    max: 1
                }
            }
            tabs {
                options: "tasks|settings"
                page "Tasks" {
                    id: "tasks"
                    card {
                        row {
                            input "Add task..." {
                                bind: "new_task"
                                placeholder: "Write a task..."
                            }
                            button "Add" {
                                onclick: "@list:add:todos:new_task"
                            }
                        }
                        select "Filter" {
                            bind: "filter"
                            options: "All|Active|Done"
                        }
                        scrollable {
                            list {
                                source: "todos"
                            }
                        }
                    }
                }
                page "Settings" {
                    id: "settings"
                    checkbox "Compact Mode" {
                        bind: "compact_mode"
                    }
                    switch "Desktop Notifications" {
                        bind: "notify_enabled"
                    }
                    slider "Font Size" {
                        bind: "font_scale"
                        min: 12
                        max: 24
                    }
                    text "Compact UI active" {
                        when: "compact_mode == true"
                    }
                }
            }
        }
    }
}
"#;
        let mut files = BTreeMap::new();
        files.insert("src/main.at".to_string(), src.to_string());
        let verified = LanguagePort::verify_project(&files)
            .unwrap_or_else(|diags| panic!("verify_project failed: {diags:?}"));
        let VerifiedKind::UiWidget { view_tree, .. } = verified.kind else {
            panic!("expected UiWidget");
        };
        assert_eq!(view_tree[0].tag, "col");
        let tabs = view_tree[0]
            .children
            .iter()
            .find(|n| n.tag == "tabs")
            .expect("tabs node");
        assert_eq!(tabs.options, vec!["tasks", "settings"]);
        assert_eq!(tabs.children.len(), 2);
        assert_eq!(tabs.children[0].page_id.as_deref(), Some("tasks"));
        assert_eq!(tabs.children[1].page_id.as_deref(), Some("settings"));
        let settings_children = &tabs.children[1].children;
        assert!(settings_children
            .iter()
            .any(|n| n.tag == "slider" && n.min_val == Some(12.0) && n.max_val == Some(24.0)));
        assert!(settings_children
            .iter()
            .any(|n| n.tag == "text" && n.cond.as_deref() == Some("compact_mode == true")));
    }
}
