use crate::auth::check_path_within_root;
use crate::model::{
    Changeset, EditIntent, EditKind, FileEdit, FileEditKind, ProjectError, ProjectRevision,
    SourceKey, SourceSpan,
};
use ace_core::atom_text::Span;
use ace_core::source::age_component::{
    project_component_candidates, ComponentEntryValue, ComponentNode, ComponentSceneInstance,
    ComponentViewItem,
};
use ace_core::source::age_h0::LegacyWidgetAlias;
use ace_core::source::age_package::compile_age_package;
use ace_core::source::ast::ExprKind;
use ace_core::source::packages::{PackageModuleInput, PACKAGES_CAPABILITY};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceEntryKind {
    ComponentDecl {
        head_role: String,
    },
    ModelField {
        ty: String,
        init_text: String,
    },
    ViewText {
        role: String,
        expr_text: String,
    },
    ViewElement {
        tag: String,
        label_text: Option<String>,
    },
    ViewEntry {
        key: String,
        value_text: String,
    },
    SceneInstance {
        kind: String,
        name: String,
    },
    SceneAttr {
        key: String,
        value_text: String,
    },
    MsgVariant {
        name: String,
    },
    Handler {
        msg: String,
    },
}

#[derive(Clone, Debug)]
pub struct SourceEntry {
    pub key: SourceKey,
    pub kind: SourceEntryKind,
    pub span: SourceSpan,
    /// Span of the editable literal/value (e.g. button label or model init or scene attr value),
    /// if directly editable via `EditKind::SetLiteral*`.
    pub value_span: Option<SourceSpan>,
    pub readonly_reason: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SourceIndex {
    pub entries: Vec<SourceEntry>,
    pub by_key: BTreeMap<String, usize>,
}

/// One path segment per sibling in the projected ACE tree. The runtime must
/// use the same segments, including the non-rendered property rows. Keep
/// unique, literal labels addressable by the original `button[Reset]` keys.
pub fn view_member_segments(items: &[ComponentViewItem]) -> Vec<String> {
    let mut ordinals = BTreeMap::<&str, usize>::new();
    let mut occurrences = BTreeMap::<String, usize>::new();
    let mut segments = Vec::with_capacity(items.len());
    for item in items {
        let (tag, label) = match item {
            ComponentViewItem::Element(el) => (el.tag.as_str(), el.label.as_ref()),
            ComponentViewItem::Text(_) => ("text", None),
            ComponentViewItem::Cond(_) => ("if", None),
            ComponentViewItem::For(_) => ("for", None),
            ComponentViewItem::Entry(entry) => {
                *occurrences.entry(entry.key.clone()).or_default() += 1;
                segments.push(entry.key.clone());
                continue;
            }
        };
        let ordinal = ordinals.entry(tag).or_default();
        let id = match label.map(|expr| &expr.kind) {
            // Text leaves with and without style blocks share one ordinal
            // space. Dynamic labels must not be keyed by their current value.
            Some(ExprKind::StrLit(value)) if tag != "text" => value
                .replace('%', "%25")
                .replace('.', "%2E")
                .replace(']', "%5D"),
            _ => ordinal.to_string(),
        };
        *ordinal += 1;
        let segment = format!("{tag}[{id}]");
        *occurrences.entry(segment.clone()).or_default() += 1;
        segments.push(segment);
    }
    // No sibling gets the ambiguous old key. This also handles collisions
    // between a numeric label and an unlabeled sibling's ordinal.
    for (i, segment) in segments.iter_mut().enumerate() {
        if occurrences.get(segment).is_some_and(|count| *count > 1) {
            segment.push_str(&format!("~{i}"));
        }
    }
    segments
}

impl SourceIndex {
    pub fn get(&self, key: &SourceKey) -> Option<&SourceEntry> {
        self.by_key
            .get(&key.canonical())
            .and_then(|&i| self.entries.get(i))
            .filter(|entry| entry.key == *key)
    }

    pub fn build(
        package: &str,
        revision_seq: u64,
        files: &BTreeMap<String, String>,
    ) -> Result<Self, ProjectError> {
        let mut index = SourceIndex::default();
        let is_multi_or_package = files.values().any(|s| {
            s.contains("view-2d")
                || s.contains("view-3d")
                || s.lines().any(|l| l.trim_start().starts_with("use "))
        });

        if is_multi_or_package {
            let mut module_to_rel: BTreeMap<String, String> = BTreeMap::new();
            let mut inputs = Vec::new();
            for (rel_path, src) in files {
                if !rel_path.ends_with(".at") || rel_path == "pac.at" {
                    continue;
                }
                let mod_id = module_name_from_rel_path(rel_path);
                module_to_rel.insert(mod_id.clone(), rel_path.clone());
                inputs.push(PackageModuleInput {
                    package: "app".into(),
                    version: "1.0.0".into(),
                    id: mod_id,
                    source: src.clone(),
                    provider: None,
                });
            }
            let entry_module = if module_to_rel.contains_key("main") {
                "main".to_string()
            } else if module_to_rel.contains_key("app") {
                "app".to_string()
            } else {
                inputs
                    .first()
                    .map(|m| m.id.clone())
                    .unwrap_or_else(|| "main".into())
            };
            let has_view3d = files.values().any(|s| s.contains("view-3d"));
            let mut caps = vec![PACKAGES_CAPABILITY.to_string()];
            if has_view3d {
                caps.extend([
                    "age3d.resource".to_string(),
                    "age3d.scene-asset.v1".to_string(),
                    "age3d.opaque-pbr.v1".to_string(),
                    "age3d.procedural-instancing.v1".to_string(),
                    "age3d.lighting-env.v1".to_string(),
                    "age3d.interaction-camera.v1".to_string(),
                    "age3d.materials-postfx.v1".to_string(),
                ]);
            }
            let compiled = compile_age_package(
                &inputs,
                &format!("app::{entry_module}"),
                LegacyWidgetAlias::Accept,
                &caps,
            )
            .map_err(|diags| {
                let d = &diags[0];
                let rel = module_to_rel
                    .get(&entry_module)
                    .cloned()
                    .unwrap_or_default();
                ProjectError::SourceParseError {
                    rel_path: rel,
                    start: d.span.start,
                    end: d.span.end,
                    message: d.message.clone(),
                }
            })?;

            for comp in &compiled.description.components {
                let mod_id = comp.module.strip_prefix("app::").unwrap_or(&comp.module);
                let rel_path = module_to_rel
                    .get(mod_id)
                    .cloned()
                    .unwrap_or_else(|| format!("src/{mod_id}.at"));
                let src = files.get(&rel_path).map(String::as_str).unwrap_or("");
                index.collect_package_component(
                    package,
                    mod_id,
                    &rel_path,
                    revision_seq,
                    src,
                    comp,
                );
            }
            return Ok(index);
        }

        for (rel_path, src) in files {
            if !rel_path.ends_with(".at") {
                continue;
            }
            let module = module_name_from_rel_path(rel_path);
            let nodes = match project_component_candidates(src) {
                Ok(nodes) => nodes,
                Err(diags) => {
                    if src.contains("node ") || src.contains("widget ") {
                        let d = &diags[0];
                        return Err(ProjectError::SourceParseError {
                            rel_path: rel_path.clone(),
                            start: d.span.start,
                            end: d.span.end,
                            message: d.message.clone(),
                        });
                    }
                    Vec::new()
                }
            };
            for node in nodes {
                index.collect_node(package, &module, rel_path, revision_seq, src, &node);
            }
        }
        Ok(index)
    }

    fn collect_package_component(
        &mut self,
        package: &str,
        module: &str,
        rel_path: &str,
        rev: u64,
        src: &str,
        comp: &ace_core::source::age_package::AgePackageComponent,
    ) {
        let decl = comp.name.clone();
        self.push(SourceEntry {
            key: SourceKey::new(package, module, &decl, vec![], vec![]),
            kind: SourceEntryKind::ComponentDecl {
                head_role: "node".into(),
            },
            span: to_source_span(rel_path, rev, src, comp.head_span),
            value_span: None,
            readonly_reason: None,
        });

        for (field_name, ty) in &comp.fields {
            if let Some((_, init_expr)) = comp.field_inits.iter().find(|(n, _)| n == field_name) {
                let val_span = adjust_value_span(src, init_expr, init_expr.span);
                self.push(SourceEntry {
                    key: SourceKey::new(
                        package,
                        module,
                        &decl,
                        vec![],
                        vec!["model".into(), field_name.clone()],
                    ),
                    kind: SourceEntryKind::ModelField {
                        ty: ty.clone(),
                        init_text: slice_safe(src, val_span),
                    },
                    span: to_source_span(rel_path, rev, src, init_expr.span),
                    value_span: Some(to_source_span(rel_path, rev, src, val_span)),
                    readonly_reason: None,
                });
            }
        }

        for row in &comp.scene {
            let instance_path = vec![row.name.clone()];
            self.push(SourceEntry {
                key: SourceKey::new(package, module, &decl, instance_path.clone(), vec![]),
                kind: SourceEntryKind::SceneInstance {
                    kind: row.kind.clone(),
                    name: row.name.clone(),
                },
                span: to_source_span(rel_path, rev, src, row.span),
                value_span: None,
                readonly_reason: None,
            });
            for (attr_key, expr) in &row.attrs {
                let val_span = adjust_value_span(src, expr, expr.span);
                self.push(SourceEntry {
                    key: SourceKey::new(
                        package,
                        module,
                        &decl,
                        instance_path.clone(),
                        vec![attr_key.clone()],
                    ),
                    kind: SourceEntryKind::SceneAttr {
                        key: attr_key.clone(),
                        value_text: slice_safe(src, val_span),
                    },
                    span: to_source_span(rel_path, rev, src, expr.span),
                    value_span: Some(to_source_span(rel_path, rev, src, val_span)),
                    readonly_reason: None,
                });
            }
        }
    }

    fn push(&mut self, entry: SourceEntry) {
        let idx = self.entries.len();
        self.by_key.insert(entry.key.canonical(), idx);
        self.entries.push(entry);
    }

    fn collect_node(
        &mut self,
        package: &str,
        module: &str,
        rel_path: &str,
        rev: u64,
        src: &str,
        node: &ComponentNode,
    ) {
        let map = DesugarOffsetMap::build(src);
        let decl = node.name.name.clone();
        self.push(SourceEntry {
            key: SourceKey::new(package, module, &decl, vec![], vec![]),
            kind: SourceEntryKind::ComponentDecl {
                head_role: node.head_role.clone(),
            },
            span: to_source_span_mapped(rel_path, rev, src, &map, node.span),
            value_span: None,
            readonly_reason: None,
        });

        for field in &node.fields {
            let val_span = map.map_span(field.init.span);
            let init_text = slice_safe(src, val_span);
            self.push(SourceEntry {
                key: SourceKey::new(
                    package,
                    module,
                    &decl,
                    vec![],
                    vec!["model".into(), field.name.clone()],
                ),
                kind: SourceEntryKind::ModelField {
                    ty: field.ty.clone(),
                    init_text,
                },
                span: to_source_span_mapped(rel_path, rev, src, &map, field.span),
                value_span: Some(to_source_span(rel_path, rev, src, val_span)),
                readonly_reason: None,
            });
        }

        for msg in &node.messages {
            self.push(SourceEntry {
                key: SourceKey::new(
                    package,
                    module,
                    &decl,
                    vec![],
                    vec!["msg".into(), msg.name.clone()],
                ),
                kind: SourceEntryKind::MsgVariant {
                    name: msg.name.clone(),
                },
                span: to_source_span_mapped(rel_path, rev, src, &map, msg.span),
                value_span: None,
                readonly_reason: None,
            });
        }

        for handler in &node.handlers {
            self.push(SourceEntry {
                key: SourceKey::new(
                    package,
                    module,
                    &decl,
                    vec![],
                    vec!["on".into(), handler.msg.clone()],
                ),
                kind: SourceEntryKind::Handler {
                    msg: handler.msg.clone(),
                },
                span: to_source_span_mapped(rel_path, rev, src, &map, handler.span),
                value_span: None,
                readonly_reason: None,
            });
        }

        self.collect_view_items(
            package,
            module,
            &decl,
            rel_path,
            rev,
            src,
            &map,
            &node.view.tree,
            &mut vec!["view".into()],
        );

        for inst in &node.view.scene_components {
            self.collect_scene_instance(package, module, &decl, rel_path, rev, src, &map, inst);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_view_items(
        &mut self,
        package: &str,
        module: &str,
        decl: &str,
        rel_path: &str,
        rev: u64,
        src: &str,
        map: &DesugarOffsetMap,
        items: &[ComponentViewItem],
        prefix: &mut Vec<String>,
    ) {
        let generated = prefix.iter().any(|segment| segment.starts_with("for["));
        for (item, segment) in items.iter().zip(view_member_segments(items)) {
            let mut member = prefix.clone();
            member.push(segment);
            match item {
                ComponentViewItem::Text(t) => {
                    let val_span = map.map_span(t.expr.span);
                    let is_lit = !generated && map.is_static_string(src, &t.expr);
                    self.push(SourceEntry {
                        key: SourceKey::new(package, module, decl, vec![], member),
                        kind: SourceEntryKind::ViewText {
                            role: t.role.clone(),
                            expr_text: slice_safe(src, val_span),
                        },
                        span: to_source_span_mapped(rel_path, rev, src, map, t.span),
                        value_span: is_lit.then(|| to_source_span(rel_path, rev, src, val_span)),
                        readonly_reason: (!is_lit)
                            .then(|| "generated or computed text".to_string()),
                    });
                }
                ComponentViewItem::Element(el) => {
                    let label_span = el.label.as_ref().map(|e| map.map_span(e.span));
                    let label_text = label_span.map(|sp| slice_safe(src, sp));
                    let readonly = generated
                        || el
                            .label
                            .as_ref()
                            .is_some_and(|expr| !map.is_static_string(src, expr));
                    self.push(SourceEntry {
                        key: SourceKey::new(package, module, decl, vec![], member.clone()),
                        kind: SourceEntryKind::ViewElement {
                            tag: el.tag.clone(),
                            label_text,
                        },
                        span: to_source_span_mapped(rel_path, rev, src, map, el.span),
                        value_span: label_span
                            .filter(|_| !readonly)
                            .map(|sp| to_source_span(rel_path, rev, src, sp)),
                        readonly_reason: readonly
                            .then(|| "generated element or computed label".into()),
                    });

                    self.collect_view_items(
                        package,
                        module,
                        decl,
                        rel_path,
                        rev,
                        src,
                        map,
                        &el.items,
                        &mut member,
                    );
                }
                ComponentViewItem::Entry(entry) => {
                    let val_span = match &entry.value {
                        ComponentEntryValue::Expr(e)
                            if !entry.is_event
                                && !generated
                                && (map.is_static_string(src, e)
                                    || matches!(
                                        e.kind,
                                        ExprKind::IntLit(_)
                                            | ExprKind::TypedLit { .. }
                                            | ExprKind::BoolLit(_)
                                    )) =>
                        {
                            Some(map.map_span(e.span))
                        }
                        _ => None,
                    };
                    let value_text = val_span
                        .map(|sp| slice_safe(src, sp))
                        .unwrap_or_else(|| slice_safe(src, map.map_span(entry.span)));
                    self.push(SourceEntry {
                        key: SourceKey::new(package, module, decl, vec![], member),
                        kind: SourceEntryKind::ViewEntry {
                            key: entry.key.clone(),
                            value_text,
                        },
                        span: to_source_span_mapped(rel_path, rev, src, map, entry.span),
                        value_span: val_span.map(|sp| to_source_span(rel_path, rev, src, sp)),
                        readonly_reason: val_span
                            .is_none()
                            .then(|| "event, generated or computed property".to_string()),
                    });
                }
                ComponentViewItem::Cond(c) => {
                    member.push("then".into());
                    self.collect_view_items(
                        package,
                        module,
                        decl,
                        rel_path,
                        rev,
                        src,
                        map,
                        &c.then_items,
                        &mut member,
                    );
                    member.pop();
                    member.push("else".into());
                    self.collect_view_items(
                        package,
                        module,
                        decl,
                        rel_path,
                        rev,
                        src,
                        map,
                        &c.else_items,
                        &mut member,
                    );
                }
                ComponentViewItem::For(f) => {
                    self.collect_view_items(
                        package,
                        module,
                        decl,
                        rel_path,
                        rev,
                        src,
                        map,
                        &f.items,
                        &mut member,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_scene_instance(
        &mut self,
        package: &str,
        module: &str,
        decl: &str,
        rel_path: &str,
        rev: u64,
        src: &str,
        map: &DesugarOffsetMap,
        inst: &ComponentSceneInstance,
    ) {
        let instance_path = vec![inst.name.clone()];
        self.push(SourceEntry {
            key: SourceKey::new(package, module, decl, instance_path.clone(), vec![]),
            kind: SourceEntryKind::SceneInstance {
                kind: inst.kind.clone(),
                name: inst.name.clone(),
            },
            span: to_source_span_mapped(rel_path, rev, src, map, inst.span),
            value_span: None,
            readonly_reason: None,
        });

        for attr in &inst.attrs {
            let val_span = adjust_value_span(src, &attr.value, map.map_span(attr.value.span));
            self.push(SourceEntry {
                key: SourceKey::new(
                    package,
                    module,
                    decl,
                    instance_path.clone(),
                    vec![attr.key.clone()],
                ),
                kind: SourceEntryKind::SceneAttr {
                    key: attr.key.clone(),
                    value_text: slice_safe(src, val_span),
                },
                span: to_source_span_mapped(rel_path, rev, src, map, attr.span),
                value_span: Some(to_source_span(rel_path, rev, src, val_span)),
                readonly_reason: None,
            });
        }
    }
}

pub fn module_name_from_rel_path(rel_path: &str) -> String {
    let file = Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("main");
    file.to_string()
}

fn adjust_value_span(src: &str, expr: &ace_core::source::ast::Expr, raw_span: Span) -> Span {
    let mut sp = clamp_span(src, raw_span);
    if matches!(
        expr.kind,
        ExprKind::Unary { .. } | ExprKind::TypedLit { .. } | ExprKind::IntLit(_)
    ) {
        let before = src[..sp.start].trim_end_matches(' ');
        if before.ends_with('-') {
            sp.start = before.len() - 1;
        }
    }
    sp
}

fn clamp_span(src: &str, span: Span) -> Span {
    let start = span.start.min(src.len());
    let end = span.end.min(src.len()).max(start);
    Span { start, end }
}

fn slice_safe(src: &str, span: Span) -> String {
    let sp = clamp_span(src, span);
    src.get(sp.start..sp.end).unwrap_or("").to_string()
}

fn to_source_span(rel_path: &str, revision_seq: u64, src: &str, span: Span) -> SourceSpan {
    let sp = clamp_span(src, span);
    SourceSpan {
        rel_path: rel_path.to_string(),
        start: sp.start,
        end: sp.end,
        revision_seq,
    }
}

#[derive(Clone, Debug, Default)]
struct OffsetAnchor {
    orig_end: usize,
    desugared_end: usize,
}

#[derive(Clone, Debug)]
struct DesugarOffsetMap {
    anchors: Vec<OffsetAnchor>,
    desugared: String,
    orig_len: usize,
}

impl DesugarOffsetMap {
    fn build(orig: &str) -> Self {
        let Ok(desugared) = ace_core::source::fstr::desugar_widget_source(orig) else {
            return Self {
                anchors: Vec::new(),
                desugared: orig.to_string(),
                orig_len: orig.len(),
            };
        };
        if desugared == orig {
            return Self {
                anchors: Vec::new(),
                desugared,
                orig_len: orig.len(),
            };
        }
        // Build monotonic anchors between unchanged segments in `orig` and `desugared`.
        // Backtick f-strings only expand inside `` `...` `` regions, leaving surrounding
        // lines and literals verbatim. We scan backtick regions in `orig` and match the
        // following literal segments in `desugared`.
        let mut anchors = Vec::new();
        let mut oi = 0usize;
        let mut di = 0usize;
        let ob = orig.as_bytes();
        while oi < ob.len() {
            if ob[oi] == b'`' {
                // Find closing backtick in orig
                let mut o_close = oi + 1;
                while o_close < ob.len() && ob[o_close] != b'`' {
                    o_close += 1;
                }
                if o_close < ob.len() {
                    o_close += 1;
                    // Find a short unchanged suffix right after the backtick in orig
                    let suffix_end = orig.floor_char_boundary(o_close + 16);
                    let suffix = &orig[o_close..suffix_end];
                    if !suffix.is_empty() {
                        if let Some(rel) = desugared[di..].find(suffix) {
                            di += rel;
                            oi = o_close;
                            anchors.push(OffsetAnchor {
                                orig_end: oi,
                                desugared_end: di,
                            });
                            continue;
                        }
                    }
                }
            }
            // Also record anchor when bytes match sequentially from oi/di
            let o_ch = orig[oi..].chars().next().unwrap();
            let d_ch = desugared[di..].chars().next();
            if d_ch == Some(o_ch) {
                oi += o_ch.len_utf8();
                di += o_ch.len_utf8();
            } else {
                // Advance past promoted expression until next matching newline
                if let Some(o_nl) = orig[oi..].find('\n') {
                    let line_tail_start = oi + o_nl;
                    let tail =
                        &orig[line_tail_start..orig.floor_char_boundary(line_tail_start + 16)];
                    if !tail.is_empty() {
                        if let Some(d_pos) = desugared[di..].find(tail) {
                            oi = line_tail_start;
                            di += d_pos;
                            anchors.push(OffsetAnchor {
                                orig_end: oi,
                                desugared_end: di,
                            });
                            continue;
                        }
                    }
                }
                break;
            }
        }
        Self {
            anchors,
            desugared,
            orig_len: orig.len(),
        }
    }

    fn map_pos(&self, desugared_pos: usize) -> usize {
        if self.anchors.is_empty() {
            return desugared_pos.min(self.orig_len);
        }
        let mut orig_base = 0usize;
        let mut des_base = 0usize;
        for a in &self.anchors {
            if desugared_pos >= a.desugared_end {
                orig_base = a.orig_end;
                des_base = a.desugared_end;
            } else {
                break;
            }
        }
        let delta = desugared_pos.saturating_sub(des_base);
        (orig_base + delta).min(self.orig_len)
    }

    fn map_span(&self, span: Span) -> Span {
        if self.anchors.is_empty() {
            return clamp_span_len(self.orig_len, span);
        }
        let start = self.map_pos(span.start);
        let end = self.map_pos(span.end).max(start);
        Span { start, end }
    }

    fn is_static_string(&self, src: &str, expr: &ace_core::source::ast::Expr) -> bool {
        let ExprKind::StrLit(value) = &expr.kind else {
            return false;
        };
        if value.contains("#{") || value.contains("${") {
            return false;
        }
        let mapped = self.map_span(expr.span);
        src.get(mapped.start..mapped.end).is_some_and(|literal| {
            literal.starts_with('"')
                && literal.ends_with('"')
                && self.desugared.get(expr.span.start..expr.span.end) == Some(literal)
        })
    }
}

fn clamp_span_len(len: usize, span: Span) -> Span {
    let start = span.start.min(len);
    let end = span.end.min(len).max(start);
    Span { start, end }
}

#[allow(dead_code)]
fn _desugared_len_check(map: &DesugarOffsetMap) -> usize {
    map.desugared.len()
}

fn to_source_span_mapped(
    rel_path: &str,
    revision_seq: u64,
    src: &str,
    map: &DesugarOffsetMap,
    span: Span,
) -> SourceSpan {
    let sp = map.map_span(span);
    let sp = clamp_span(src, sp);
    SourceSpan {
        rel_path: rel_path.to_string(),
        start: sp.start,
        end: sp.end,
        revision_seq,
    }
}

/// Plan a minimal, span-preserving [`Changeset`] from an [`EditIntent`].
///
/// Only the targeted span (or targeted declaration/handler block) is modified;
/// untouched lines, author comments, and unrelated files remain byte-for-byte intact.
pub fn plan_changeset_from_intent(
    root: &Path,
    current_rev: &ProjectRevision,
    source_files: &BTreeMap<String, String>,
    index: &SourceIndex,
    intent: &EditIntent,
) -> Result<Changeset, ProjectError> {
    if intent.base_revision.seq != current_rev.seq
        || intent.base_revision.content_digest() != current_rev.content_digest()
    {
        return Err(ProjectError::StaleRevision {
            expected: intent.base_revision.seq,
            actual: current_rev.seq,
            expected_digest: intent.base_revision.content_digest(),
            actual_digest: current_rev.content_digest(),
        });
    }

    match &intent.kind {
        EditKind::CreateFile(content) => {
            let rel_path = intent.target.module.clone();
            check_path_within_root(root, &rel_path)?;
            return Ok(Changeset {
                base_revision: current_rev.clone(),
                edits: vec![FileEdit {
                    rel_path,
                    kind: FileEditKind::Create,
                    new_bytes: content.as_bytes().to_vec(),
                    expected_base_sha: None,
                }],
                assets: vec![],
                description: format!("create {}", intent.target.module),
                commit_token: intent.commit_token.clone(),
            });
        }
        EditKind::ReplaceFileContent(content) => {
            let entry = index
                .get(&intent.target)
                .ok_or_else(|| ProjectError::TargetNotFound(intent.target.canonical()))?;
            let rel_path = entry.span.rel_path.clone();
            check_path_within_root(root, &rel_path)?;
            return Ok(Changeset {
                base_revision: current_rev.clone(),
                edits: vec![FileEdit {
                    rel_path: rel_path.clone(),
                    kind: FileEditKind::Modify,
                    new_bytes: content.as_bytes().to_vec(),
                    expected_base_sha: current_rev.files.get(&rel_path).cloned(),
                }],
                assets: vec![],
                description: format!("update {}", intent.target.canonical()),
                commit_token: intent.commit_token.clone(),
            });
        }
        _ => {}
    }

    let entry = index
        .get(&intent.target)
        .ok_or_else(|| ProjectError::TargetNotFound(intent.target.canonical()))?;

    if let Some(reason) = &entry.readonly_reason {
        return Err(ProjectError::UnsupportedEdit {
            key: intent.target.canonical(),
            op: format!("{:?}", intent.kind),
            reason: reason.clone(),
        });
    }

    let rel_path = entry.span.rel_path.clone();
    check_path_within_root(root, &rel_path)?;
    let orig = source_files
        .get(&rel_path)
        .ok_or_else(|| ProjectError::TargetNotFound(rel_path.clone()))?;

    let updated = match &intent.kind {
        EditKind::SetLiteralString(new_str) => {
            let val_span =
                entry
                    .value_span
                    .as_ref()
                    .ok_or_else(|| ProjectError::UnsupportedEdit {
                        key: intent.target.canonical(),
                        op: "SetLiteralString".into(),
                        reason: "target has no editable literal span".into(),
                    })?;
            let escaped = escape_auto_string(new_str);
            replace_span(
                orig,
                val_span.start,
                val_span.end,
                &format!("\"{escaped}\""),
            )?
        }
        EditKind::SetLiteralNumber(num_literal) => {
            if num_literal.trim().is_empty()
                || !num_literal
                    .trim()
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c == '+')
            {
                return Err(ProjectError::UnsupportedEdit {
                    key: intent.target.canonical(),
                    op: "SetLiteralNumber".into(),
                    reason: format!("invalid numeric literal `{num_literal}`"),
                });
            }
            let val_span =
                entry
                    .value_span
                    .as_ref()
                    .ok_or_else(|| ProjectError::UnsupportedEdit {
                        key: intent.target.canonical(),
                        op: "SetLiteralNumber".into(),
                        reason: "target has no editable value span".into(),
                    })?;
            replace_span(orig, val_span.start, val_span.end, num_literal.trim())?
        }
        EditKind::SetLiteralBool(b) => {
            let val_span =
                entry
                    .value_span
                    .as_ref()
                    .ok_or_else(|| ProjectError::UnsupportedEdit {
                        key: intent.target.canonical(),
                        op: "SetLiteralBool".into(),
                        reason: "target has no editable bool span".into(),
                    })?;
            let lit = if *b { "true" } else { "false" };
            replace_span(orig, val_span.start, val_span.end, lit)?
        }
        EditKind::SetTuple2(a, b) => {
            let val_span =
                entry
                    .value_span
                    .as_ref()
                    .ok_or_else(|| ProjectError::UnsupportedEdit {
                        key: intent.target.canonical(),
                        op: "SetTuple2".into(),
                        reason: "target has no editable tuple span".into(),
                    })?;
            replace_span(
                orig,
                val_span.start,
                val_span.end,
                &format!("({}, {})", a.trim(), b.trim()),
            )?
        }
        EditKind::SetTuple3(a, b, c) => {
            let val_span =
                entry
                    .value_span
                    .as_ref()
                    .ok_or_else(|| ProjectError::UnsupportedEdit {
                        key: intent.target.canonical(),
                        op: "SetTuple3".into(),
                        reason: "target has no editable 3-tuple span".into(),
                    })?;
            replace_span(
                orig,
                val_span.start,
                val_span.end,
                &format!("({}, {}, {})", a.trim(), b.trim(), c.trim()),
            )?
        }
        EditKind::ReplaceNodeElement(fragment) => {
            replace_span(orig, entry.span.start, entry.span.end, fragment)?
        }
        EditKind::InsertHandlerFragment {
            msg_variant,
            handler_body,
            view_snippet,
        } => insert_handler_fragment(
            orig,
            entry,
            msg_variant,
            handler_body,
            view_snippet.as_deref(),
        )?,
        EditKind::RenameSymbol { from, to } => {
            if to.trim().is_empty() || !to.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(ProjectError::UnsupportedEdit {
                    key: intent.target.canonical(),
                    op: format!("RenameSymbol({from}->{to})"),
                    reason: "invalid target identifier".into(),
                });
            }
            match &entry.kind {
                SourceEntryKind::SceneInstance { name, .. } if name == from => {
                    let header = &orig[entry.span.start..entry.span.end];
                    let Some(rel_off) = header.find(from.as_str()) else {
                        return Err(ProjectError::UnsupportedEdit {
                            key: intent.target.canonical(),
                            op: "RenameSymbol".into(),
                            reason: "scene instance identifier not found at AST span".into(),
                        });
                    };
                    let abs_start = entry.span.start + rel_off;
                    let abs_end = abs_start + from.len();
                    replace_span(orig, abs_start, abs_end, to)?
                }
                _ => {
                    return Err(ProjectError::UnsupportedEdit {
                        key: intent.target.canonical(),
                        op: format!("RenameSymbol({from}->{to})"),
                        reason: "explicit rename supported only for uniquely bound scene instance targets".into(),
                    });
                }
            }
        }
        EditKind::CreateFile(_) | EditKind::ReplaceFileContent(_) => unreachable!(),
    };

    Ok(Changeset {
        base_revision: current_rev.clone(),
        edits: vec![FileEdit {
            rel_path: rel_path.clone(),
            kind: FileEditKind::Modify,
            new_bytes: updated.into_bytes(),
            expected_base_sha: current_rev.files.get(&rel_path).cloned(),
        }],
        assets: vec![],
        description: format!("edit {}", intent.target.canonical()),
        commit_token: intent.commit_token.clone(),
    })
}

fn replace_span(
    src: &str,
    start: usize,
    end: usize,
    replacement: &str,
) -> Result<String, ProjectError> {
    if start > end || end > src.len() || !src.is_char_boundary(start) || !src.is_char_boundary(end)
    {
        return Err(ProjectError::UnsupportedEdit {
            key: format!("{start}..{end}"),
            op: "replace_span".into(),
            reason: "span out of bounds or not on char boundary".into(),
        });
    }
    let mut out = String::with_capacity(src.len() - (end - start) + replacement.len());
    out.push_str(&src[..start]);
    out.push_str(replacement);
    out.push_str(&src[end..]);
    Ok(out)
}

fn escape_auto_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn insert_handler_fragment(
    src: &str,
    decl_entry: &SourceEntry,
    msg_variant: &str,
    handler_body: &str,
    view_snippet: Option<&str>,
) -> Result<String, ProjectError> {
    let nodes =
        project_component_candidates(src).map_err(|diags| ProjectError::SourceParseError {
            rel_path: decl_entry.span.rel_path.clone(),
            start: diags[0].span.start,
            end: diags[0].span.end,
            message: diags[0].message.clone(),
        })?;
    let node = nodes
        .into_iter()
        .find(|n| n.name.name == decl_entry.key.decl)
        .ok_or_else(|| ProjectError::TargetNotFound(decl_entry.key.canonical()))?;

    // Collect surgical edits by byte offset from AST spans, applying from back to front.
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    if let Some(last_msg) = node.messages.last() {
        edits.push((
            last_msg.span.end,
            last_msg.span.end,
            format!(", {msg_variant}"),
        ));
    }
    if let Some(last_handler) = node.handlers.last() {
        edits.push((
            last_handler.span.end,
            last_handler.span.end,
            format!("\n        .{msg_variant} -> {{ {handler_body} }}"),
        ));
    }
    if let Some(snippet) = view_snippet {
        if let Some(last_item) = node.view.tree.last() {
            let end = match last_item {
                ComponentViewItem::Text(t) => t.span.end,
                ComponentViewItem::Element(e) => e.span.end,
                ComponentViewItem::Entry(e) => e.span.end,
                ComponentViewItem::Cond(c) => c.span.end,
                ComponentViewItem::For(f) => f.span.end,
            };
            edits.push((end, end, format!("\n                {snippet}")));
        }
    }

    if edits.is_empty() {
        return Err(ProjectError::UnsupportedEdit {
            key: decl_entry.key.canonical(),
            op: "InsertHandlerFragment".into(),
            reason: "node has no msg/on blocks to anchor fragment".into(),
        });
    }

    edits.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut current = src.to_string();
    for (s, e, text) in edits {
        current = replace_span(&current, s, e, &text)?;
    }
    Ok(current)
}
