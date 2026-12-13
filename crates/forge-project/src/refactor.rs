use crate::model::{Changeset, FileEdit, FileEditKind, ProjectError, SourceKey};
use crate::source_map::{module_name_from_rel_path, SourceIndex};
use crate::store::ForgeProject;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MultiFileReferenceKind {
    Declaration,
    UseImport,
    SceneInstanceType,
    QualifiedUsage,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultiFileReference {
    pub rel_path: String,
    pub module: String,
    pub kind: MultiFileReferenceKind,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub context: String,
}

#[derive(Clone, Debug)]
pub struct CrossFileRenamePreview {
    pub old_name: String,
    pub new_name: String,
    pub target_module: String,
    pub affected_files: Vec<String>,
    pub references: Vec<MultiFileReference>,
    pub changeset: Changeset,
}

fn is_valid_ident(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Mask string literals and `//` / `/* */` comments with spaces while keeping byte length identical.
fn mask_comments_and_strings(src: &str) -> Vec<u8> {
    let bytes = src.as_bytes();
    let mut out = bytes.to_vec();
    let n = bytes.len();
    let mut i = 0;
    let mut in_line_comment = false;
    let mut block_comment_depth = 0usize;
    let mut in_string = false;

    while i < n {
        let b = bytes[i];
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            } else {
                out[i] = b' ';
            }
            i += 1;
            continue;
        }
        if block_comment_depth > 0 {
            if b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
                out[i] = b' ';
                out[i + 1] = b' ';
                block_comment_depth += 1;
                i += 2;
                continue;
            }
            if b == b'*' && i + 1 < n && bytes[i + 1] == b'/' {
                out[i] = b' ';
                out[i + 1] = b' ';
                block_comment_depth -= 1;
                i += 2;
                continue;
            }
            if b != b'\n' {
                out[i] = b' ';
            }
            i += 1;
            continue;
        }
        if in_string {
            if b == b'\\' && i + 1 < n {
                out[i] = b' ';
                out[i + 1] = b' ';
                i += 2;
                continue;
            }
            out[i] = b' ';
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }

        if b == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
            out[i] = b' ';
            out[i + 1] = b' ';
            in_line_comment = true;
            i += 2;
            continue;
        }
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
            out[i] = b' ';
            out[i + 1] = b' ';
            block_comment_depth = 1;
            i += 2;
            continue;
        }
        if b == b'"' {
            out[i] = b' ';
            in_string = true;
            i += 1;
            continue;
        }
        i += 1;
    }

    out
}

fn line_number_at(src: &str, offset: usize) -> usize {
    src[..offset.min(src.len())]
        .bytes()
        .filter(|&b| b == b'\n')
        .count()
        + 1
}

fn line_text_at(src: &str, offset: usize) -> String {
    let clamped = offset.min(src.len());
    let start = src[..clamped].rfind('\n').map(|p| p + 1).unwrap_or(0);
    let end = src[clamped..]
        .find('\n')
        .map(|p| clamped + p)
        .unwrap_or(src.len());
    src[start..end].trim().to_string()
}

/// Find every identifier occurrence of `ident` inside `masked` (`src` length == `masked.len()`).
fn find_ident_spans(masked: &[u8], ident: &str) -> Vec<(usize, usize)> {
    let needle = ident.as_bytes();
    if needle.is_empty() || masked.len() < needle.len() {
        return Vec::new();
    }
    let mut spans = Vec::new();
    let mut i = 0;
    while i + needle.len() <= masked.len() {
        if &masked[i..i + needle.len()] == needle {
            let left_ok = i == 0 || !is_ident_byte(masked[i - 1]);
            let right_idx = i + needle.len();
            let right_ok = right_idx == masked.len() || !is_ident_byte(masked[right_idx]);
            if left_ok && right_ok {
                spans.push((i, right_idx));
                i = right_idx;
                continue;
            }
        }
        i += 1;
    }
    spans
}

fn find_symbol_declaration_in_module(
    src: &str,
    masked: &[u8],
    symbol: &str,
) -> Option<(usize, usize)> {
    let masked_str = std::str::from_utf8(masked).ok()?;
    let mut offset = 0usize;
    for raw_line in masked_str.split_inclusive('\n') {
        let trimmed = raw_line.trim_start();
        let leading_ws = raw_line.len() - trimmed.len();
        for kw in [
            "node ",
            "pub node ",
            "const ",
            "pub const ",
            "fn ",
            "pub fn ",
        ] {
            if let Some(rest) = trimmed.strip_prefix(kw) {
                let ident_offset = offset + leading_ws + kw.len();
                let ident_trimmed = rest.trim_start();
                let extra_ws = rest.len() - ident_trimmed.len();
                let start = ident_offset + extra_ws;
                let ident_len = ident_trimmed
                    .bytes()
                    .take_while(|b| is_ident_byte(*b))
                    .count();
                if ident_len == symbol.len() && &src[start..start + ident_len] == symbol {
                    return Some((start, start + ident_len));
                }
            }
        }
        offset += raw_line.len();
    }
    None
}

fn parse_use_line_imports(
    line_masked: &str,
    line_start: usize,
    target_module: &str,
) -> (bool, Vec<(String, usize, usize)>) {
    let trimmed = line_masked.trim_start();
    let leading = line_masked.len() - trimmed.len();
    let Some(after_use) = trimmed.strip_prefix("use ") else {
        return (false, Vec::new());
    };
    let after_use_trimmed = after_use.trim_start();
    let after_use_ws = after_use.len() - after_use_trimmed.len();
    let mod_start_in_line = leading + 4 + after_use_ws;

    if let Some(colon_pos) = after_use_trimmed.find(':') {
        let mod_name = after_use_trimmed[..colon_pos].trim();
        if mod_name != target_module {
            return (false, Vec::new());
        }
        let items_str = &after_use_trimmed[colon_pos + 1..];
        let items_base = mod_start_in_line + colon_pos + 1;
        let mut cursor = 0usize;
        let mut imports = Vec::new();
        for part in items_str.split(',') {
            let trimmed_part = part.trim();
            if !trimmed_part.is_empty() {
                let inner_lead = part.len() - part.trim_start().len();
                let ident_len = trimmed_part
                    .bytes()
                    .take_while(|b| is_ident_byte(*b))
                    .count();
                if ident_len > 0 {
                    let sym = &trimmed_part[..ident_len];
                    let start = line_start + items_base + cursor + inner_lead;
                    imports.push((sym.to_string(), start, start + ident_len));
                }
            }
            cursor += part.len() + 1;
        }
        return (true, imports);
    }

    let bare_mod = after_use_trimmed.trim();
    if bare_mod == target_module {
        return (true, Vec::new());
    }
    (false, Vec::new())
}

/// Inspect all `.at` files in `project` (backed by `SourceIndex` + `compile_age_package`)
/// and collect exact byte spans referencing `target_module::symbol_name`.
pub fn build_multifile_reference_graph(
    project: &ForgeProject,
    target_module: &str,
    symbol_name: &str,
) -> Result<Vec<MultiFileReference>, ProjectError> {
    if !is_valid_ident(symbol_name) {
        return Err(ProjectError::UnsupportedEdit {
            key: format!("{target_module}::{symbol_name}"),
            op: "build_multifile_reference_graph".into(),
            reason: "symbol_name must be a valid identifier".into(),
        });
    }

    let decl_rel = project
        .source_files
        .keys()
        .find(|rel| {
            rel.ends_with(".at")
                && *rel != "pac.at"
                && module_name_from_rel_path(rel) == target_module
        })
        .cloned()
        .ok_or_else(|| {
            ProjectError::TargetNotFound(
                SourceKey::new(
                    &project.revision.project_id,
                    target_module,
                    symbol_name,
                    vec![],
                    vec![],
                )
                .canonical(),
            )
        })?;

    let decl_src = project.source_files.get(&decl_rel).ok_or_else(|| {
        ProjectError::TargetNotFound(
            SourceKey::new(
                &project.revision.project_id,
                target_module,
                symbol_name,
                vec![],
                vec![],
            )
            .canonical(),
        )
    })?;
    let decl_masked = mask_comments_and_strings(decl_src);
    let has_indexed_decl = project
        .source_index
        .get(&SourceKey::new(
            &project.revision.project_id,
            target_module,
            symbol_name,
            vec![],
            vec![],
        ))
        .is_some();
    let decl_span = find_symbol_declaration_in_module(decl_src, &decl_masked, symbol_name);
    if !has_indexed_decl && decl_span.is_none() {
        return Err(ProjectError::TargetNotFound(
            SourceKey::new(
                &project.revision.project_id,
                target_module,
                symbol_name,
                vec![],
                vec![],
            )
            .canonical(),
        ));
    }

    let mut refs = Vec::new();
    let mut seen_spans: BTreeSet<(String, usize, usize)> = BTreeSet::new();

    for (rel_path, src) in &project.source_files {
        if !rel_path.ends_with(".at") || rel_path == "pac.at" {
            continue;
        }
        let module = module_name_from_rel_path(rel_path);
        let masked = mask_comments_and_strings(src);
        let masked_str =
            std::str::from_utf8(&masked).map_err(|e| ProjectError::UnsupportedEdit {
                key: rel_path.clone(),
                op: "build_multifile_reference_graph".into(),
                reason: e.to_string(),
            })?;

        let mut imports_target_module = false;
        let mut imports_symbol = false;
        let mut line_offset = 0usize;
        for line in masked_str.split_inclusive('\n') {
            let (mods_match, imported_syms) =
                parse_use_line_imports(line, line_offset, target_module);
            if mods_match {
                imports_target_module = true;
                for (sym, start, end) in imported_syms {
                    if sym == symbol_name && seen_spans.insert((rel_path.clone(), start, end)) {
                        imports_symbol = true;
                        refs.push(MultiFileReference {
                            rel_path: rel_path.clone(),
                            module: module.clone(),
                            kind: MultiFileReferenceKind::UseImport,
                            start,
                            end,
                            line: line_number_at(src, start),
                            context: line_text_at(src, start),
                        });
                    }
                }
            }
            line_offset += line.len();
        }

        if module == target_module {
            if let Some((d_start, d_end)) = decl_span {
                if seen_spans.insert((rel_path.clone(), d_start, d_end)) {
                    refs.push(MultiFileReference {
                        rel_path: rel_path.clone(),
                        module: module.clone(),
                        kind: MultiFileReferenceKind::Declaration,
                        start: d_start,
                        end: d_end,
                        line: line_number_at(src, d_start),
                        context: line_text_at(src, d_start),
                    });
                }
            }
        }

        // Check qualified `<target_module>.<symbol_name>` anywhere in this file, and unqualified
        // identifier usages in the declaring module or in modules that explicitly imported `symbol_name`.
        let qualified_prefix = format!("{target_module}.{symbol_name}");
        for (start, end) in find_ident_spans(&masked, symbol_name) {
            if !seen_spans.contains(&(rel_path.clone(), start, end)) {
                let is_qualified = start > target_module.len()
                    && &masked[start - target_module.len() - 1..end] == qualified_prefix.as_bytes()
                    && (start - target_module.len() - 1 == 0
                        || !is_ident_byte(masked[start - target_module.len() - 2]));

                let is_member_of_other = start > 0 && masked[start - 1] == b'.' && !is_qualified;
                if is_member_of_other {
                    continue;
                }

                // Skip `mod.decl` field/attr definition line like `foo: value` unless after `:` or `<inst> Type {`
                let line_ctx = line_text_at(src, start);
                if is_qualified {
                    seen_spans.insert((rel_path.clone(), start, end));
                    refs.push(MultiFileReference {
                        rel_path: rel_path.clone(),
                        module: module.clone(),
                        kind: MultiFileReferenceKind::QualifiedUsage,
                        start,
                        end,
                        line: line_number_at(src, start),
                        context: line_ctx,
                    });
                } else if module == target_module || imports_symbol {
                    // Check if used as a scene instance type (`<Type> <inst> {` or `<inst> <Type> {`)
                    let line_rest = masked_str[end..].split('\n').next().unwrap_or("").trim();
                    let is_scene_type = line_rest.starts_with('{')
                        || line_rest.strip_suffix('{').is_some_and(|inst| {
                            !inst.trim().is_empty() && inst.trim().bytes().all(is_ident_byte)
                        });
                    let kind = if is_scene_type {
                        MultiFileReferenceKind::SceneInstanceType
                    } else {
                        MultiFileReferenceKind::QualifiedUsage
                    };
                    seen_spans.insert((rel_path.clone(), start, end));
                    refs.push(MultiFileReference {
                        rel_path: rel_path.clone(),
                        module: module.clone(),
                        kind,
                        start,
                        end,
                        line: line_number_at(src, start),
                        context: line_ctx,
                    });
                }
            }
        }
        let _ = imports_target_module;
    }

    Ok(refs)
}

/// Plan an atomic cross-file rename of `target_module::old_name` -> `new_name`
/// and validate the resulting package with `SourceIndex::build` (`compile_age_package`).
pub fn plan_cross_file_rename(
    project: &ForgeProject,
    target_module: &str,
    old_name: &str,
    new_name: &str,
    commit_token: impl Into<String>,
) -> Result<CrossFileRenamePreview, ProjectError> {
    if !is_valid_ident(old_name) || !is_valid_ident(new_name) {
        return Err(ProjectError::UnsupportedEdit {
            key: format!("{target_module}::{old_name}"),
            op: "plan_cross_file_rename".into(),
            reason: "symbol names must be valid ASCII identifiers".into(),
        });
    }
    if old_name == new_name {
        return Err(ProjectError::UnsupportedEdit {
            key: format!("{target_module}::{old_name}"),
            op: "plan_cross_file_rename".into(),
            reason: "new_name must differ from old_name".into(),
        });
    }

    // Reject collision if `new_name` already exists in `target_module`.
    let decl_rel = project
        .source_files
        .keys()
        .find(|rel| {
            rel.ends_with(".at")
                && *rel != "pac.at"
                && module_name_from_rel_path(rel) == target_module
        })
        .cloned();
    if let Some(rel) = decl_rel {
        if let Some(src) = project.source_files.get(&rel) {
            let masked = mask_comments_and_strings(src);
            if find_symbol_declaration_in_module(src, &masked, new_name).is_some() {
                return Err(ProjectError::UnsupportedEdit {
                    key: format!("{target_module}::{new_name}"),
                    op: "plan_cross_file_rename".into(),
                    reason: format!(
                        "symbol `{new_name}` already declared in module `{target_module}`"
                    ),
                });
            }
        }
    }

    let references = build_multifile_reference_graph(project, target_module, old_name)?;
    if references.is_empty() {
        return Err(ProjectError::TargetNotFound(
            SourceKey::new(
                &project.revision.project_id,
                target_module,
                old_name,
                vec![],
                vec![],
            )
            .canonical(),
        ));
    }

    let mut per_file: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
    for r in &references {
        per_file
            .entry(r.rel_path.clone())
            .or_default()
            .push((r.start, r.end));
    }

    let mut next_sources = project.source_files.clone();
    let mut edits = Vec::new();
    let mut affected_files = Vec::new();

    for (rel_path, mut spans) in per_file {
        let orig = project.source_files.get(&rel_path).ok_or_else(|| {
            ProjectError::ExternalModification {
                rel_path: rel_path.clone(),
            }
        })?;
        spans.sort_by_key(|a| std::cmp::Reverse(a.0));
        spans.dedup();
        let mut updated = orig.clone();
        for (start, end) in spans {
            updated.replace_range(start..end, new_name);
        }

        let expected_base_sha = project.revision.files.get(&rel_path).cloned();
        edits.push(FileEdit {
            rel_path: rel_path.clone(),
            kind: FileEditKind::Modify,
            new_bytes: updated.as_bytes().to_vec(),
            expected_base_sha,
        });
        next_sources.insert(rel_path.clone(), updated);
        affected_files.push(rel_path);
    }

    // Recompile the full multi-file package via SourceIndex::build (`compile_age_package`)
    // before returning the rename preview.
    let _verified_index = SourceIndex::build(
        &project.revision.project_id,
        project.revision.seq + 1,
        &next_sources,
    )?;

    let changeset = Changeset {
        base_revision: project.revision.clone(),
        edits,
        assets: Vec::new(),
        description: format!(
            "Rename `{target_module}::{old_name}` -> `{new_name}` across {} file(s)",
            affected_files.len()
        ),
        commit_token: commit_token.into(),
    };

    Ok(CrossFileRenamePreview {
        old_name: old_name.to_string(),
        new_name: new_name.to_string(),
        target_module: target_module.to_string(),
        affected_files,
        references,
        changeset,
    })
}
