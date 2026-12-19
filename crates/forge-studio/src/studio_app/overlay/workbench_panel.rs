//! Workbench drawer. Only construct the active tab when the drawer is visible.

use super::*;
use iced::widget::column;

impl StudioOverlayUi {
    pub(super) fn workbench_width(&self) -> f32 {
        (self.logical_size[0] * 0.40).clamp(328., 480.)
    }

    pub(super) fn workbench_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let tab_btn = |tab: WorkbenchTab, label: &str, id_str: &'static str| {
            let active = self.workbench.tab == tab;
            let title = label.to_string();
            let tw = tokens.clone();
            container(
                button(text(title).size(12))
                    .padding([5, 7])
                    .on_press(StudioOverlayMsg::SelectWorkbenchTab(tab))
                    .style(move |_, status| {
                        if active {
                            tw.button_primary_style(status)
                        } else {
                            tw.quiet_button(status)
                        }
                    }),
            )
            .id(Id::from(id_str))
        };
        let diag_title = if self.workbench.diagnostics.is_empty() {
            "Diag".to_string()
        } else {
            format!("Diag({})", self.workbench.diagnostics.len())
        };
        let mut wb_col = column![
            row![
                panel_heading(Icon::Code, "Workbench", tokens),
                Space::new().width(Length::Fill),
                dismiss(tokens, "workbench-close", StudioOverlayMsg::ToggleWorkbench)
            ]
            .align_y(Alignment::Center),
            row![
                tab_btn(WorkbenchTab::Files, "Files", "workbench-tab-files"),
                tab_btn(WorkbenchTab::Hierarchy, "Tree", "workbench-tab-hierarchy"),
                tab_btn(
                    WorkbenchTab::Diagnostics,
                    &diag_title,
                    "workbench-tab-diagnostics"
                ),
                tab_btn(WorkbenchTab::Assets, "Assets", "workbench-tab-assets"),
                tab_btn(WorkbenchTab::Memory, "Mem", "workbench-tab-memory"),
            ]
            .spacing(4),
        ]
        .spacing(6);

        match self.workbench.tab {
            WorkbenchTab::Files => {
                wb_col = wb_col.push(text("Project sources").size(13).font(SEMIBOLD));
                for (idx, file) in self.workbench.files.iter().take(8).enumerate() {
                    let is_sel = idx == self.workbench.selected_file_idx;

                    let tf = tokens.clone();
                    wb_col = wb_col.push(
                        container(
                            button(text(&file.rel_path).size(12))
                                .on_press(StudioOverlayMsg::SelectWorkbenchFile(idx))
                                .style(move |_, status| tf.button_tab_style(is_sel, status)),
                        )
                        .id(Id::from(format!("workbench-file-{idx}"))),
                    );
                }
                if let Some(sel) = self.workbench.files.get(self.workbench.selected_file_idx) {
                    wb_col = wb_col.push(
                        text(format!(
                            "Symbols: {}",
                            if sel.symbols.is_empty() {
                                "(none)".to_string()
                            } else {
                                sel.symbols.join(", ")
                            }
                        ))
                        .size(11)
                        .color(tokens.muted_foreground),
                    );
                }
                let editing_label = self
                    .workbench
                    .editor_rel_path
                    .as_deref()
                    .unwrap_or("(no file)");
                let dirty_mark = if self.workbench.editor_dirty {
                    " *"
                } else {
                    ""
                };
                let focus_note = self
                    .workbench
                    .editor_focus_line
                    .map(|ln| format!(" @line {ln}"))
                    .unwrap_or_default();
                let line_count = self.workbench.editor_buffer.lines().count().max(1);
                let mut gutter_col = column![].spacing(0).width(Length::Fixed(34.0));
                for ln in 1..=line_count.min(400) {
                    let is_diag = self.workbench.diagnostics.iter().any(|d| {
                        Some(d.rel_path.as_str()) == self.workbench.editor_rel_path.as_deref()
                            && d.line == ln
                    });
                    let is_focus = self.workbench.editor_focus_line == Some(ln);
                    let marker = if is_diag {
                        "!"
                    } else if is_focus {
                        ">"
                    } else {
                        " "
                    };
                    let col_rgb = if is_diag {
                        tokens.error
                    } else if is_focus {
                        tokens.warning
                    } else {
                        tokens.muted_foreground
                    };
                    gutter_col =
                        gutter_col.push(text(format!("{marker}{ln:>3}")).size(11).color(col_rgb));
                }
                let t_ed = tokens.clone();
                let t_cf = tokens.clone();
                let t_sv = tokens.clone();
                let t_rv = tokens.clone();
                let t_rm = tokens.clone();
                let t_ro = tokens.clone();
                let t_rn = tokens.clone();
                let t_rp = tokens.clone();
                let t_ra = tokens.clone();
                wb_col = wb_col
                    .push(
                        text(format!(
                            "Source Editor: {editing_label}{dirty_mark}{focus_note}"
                        ))
                        .size(12),
                    )
                    .push(
                        container(
                            row![
                                container(scrollable(gutter_col).height(Length::Fixed(180.0)))
                                    .id(Id::from("source-line-gutter"))
                                    .padding([4, 2]),
                                container(
                                    text_editor(&self.source_editor.0)
                                        .id(Id::from("source-editor-focus"))
                                        .highlight_with::<AtSyntaxHighlighter>(
                                            (),
                                            at_highlight_format
                                        )
                                        .on_action(StudioOverlayMsg::SourceEditorAction)
                                        .style(move |_, status| t_ed.text_editor_style(status))
                                        .height(Length::Fixed(180.0)),
                                )
                                .id(Id::from("source-editor-input"))
                                .width(Length::Fill),
                            ]
                            .spacing(4),
                        )
                        .padding(2)
                        .style(move |_| t_cf.surface_code_frame()),
                    )
                    .push(
                        row![
                            container(
                                button(text("Save source").size(13).font(SEMIBOLD))
                                    .on_press(StudioOverlayMsg::SourceEditorSave)
                                    .style(move |_, status| t_sv.button_primary_style(status)),
                            )
                            .id(Id::from("source-save-btn")),
                            container(
                                button(text("Revert").size(13))
                                    .on_press(StudioOverlayMsg::SourceEditorRevert)
                                    .style(move |_, status| t_rv.button_secondary_style(status)),
                            )
                            .id(Id::from("source-revert-btn")),
                        ]
                        .spacing(6),
                    );
                if !self.workbench.editor_status.is_empty() {
                    wb_col = wb_col.push(
                        text(&self.workbench.editor_status)
                            .size(11)
                            .color(tokens.success),
                    );
                }
                if let Some(err) = &self.workbench.editor_error {
                    wb_col = wb_col.push(
                        text(format!("Editor Error: {err}"))
                            .size(11)
                            .color(tokens.error),
                    );
                    if !self.workbench.diagnostics.is_empty() {
                        let t_fix = tokens.clone();
                        wb_col = wb_col.push(
                            container(
                                button(text("Ask AI to Fix").size(11))
                                    .on_press(StudioOverlayMsg::AskAiFixDiagnostics)
                                    .style(move |_, status| t_fix.button_primary_style(status)),
                            )
                            .id(Id::from("diag-ai-fix-files-btn")),
                        );
                    }
                }
                wb_col = wb_col
                    .push(text("Cross-file rename").size(13).font(SEMIBOLD))
                    .push(
                        container(
                            text_input("Module (e.g. target)", &self.workbench.rename_module)
                                .on_input(StudioOverlayMsg::RenameModuleChanged)
                                .style(move |_, status| t_rm.text_input_style(status))
                                .size(11),
                        )
                        .id(Id::from("rename-module-input")),
                    )
                    .push(
                        container(
                            text_input("Old symbol", &self.workbench.rename_old)
                                .on_input(StudioOverlayMsg::RenameOldChanged)
                                .style(move |_, status| t_ro.text_input_style(status))
                                .size(11),
                        )
                        .id(Id::from("rename-old-input")),
                    )
                    .push(
                        container(
                            text_input("New symbol", &self.workbench.rename_new)
                                .on_input(StudioOverlayMsg::RenameNewChanged)
                                .style(move |_, status| t_rn.text_input_style(status))
                                .size(11),
                        )
                        .id(Id::from("rename-new-input")),
                    )
                    .push(
                        row![
                            container(
                                button(text("Preview").size(11))
                                    .on_press(StudioOverlayMsg::PreviewCrossFileRename)
                                    .style(move |_, status| t_rp.button_secondary_style(status)),
                            )
                            .id(Id::from("rename-preview-btn")),
                            container(
                                button(text("Apply").size(11))
                                    .on_press(StudioOverlayMsg::ApplyCrossFileRename)
                                    .style(move |_, status| t_ra.button_primary_style(status)),
                            )
                            .id(Id::from("rename-apply-btn")),
                        ]
                        .spacing(6),
                    );
                if let Some(prev) = &self.workbench.rename_preview {
                    wb_col = wb_col.push(
                        text(format!(
                            "Affected ({} refs): {}",
                            prev.reference_count,
                            prev.affected_files.join(", ")
                        ))
                        .size(11)
                        .color(tokens.info),
                    );
                }
                if !self.workbench.refactor_status.is_empty() {
                    wb_col = wb_col.push(
                        text(&self.workbench.refactor_status)
                            .size(11)
                            .color(tokens.success),
                    );
                }
                if let Some(err) = &self.workbench.refactor_error {
                    wb_col =
                        wb_col.push(text(format!("Error: {err}")).size(11).color(tokens.error));
                }
            }
            WorkbenchTab::Hierarchy => {
                wb_col = wb_col.push(text("Scene Hierarchy").size(12));
                if self.workbench.hierarchy_nodes.is_empty() {
                    wb_col = wb_col.push(
                        text("(no scene nodes discovered)")
                            .size(11)
                            .color(tokens.muted_foreground),
                    );
                } else {
                    for (idx, node) in self.workbench.hierarchy_nodes.iter().enumerate() {
                        let is_sel = self.workbench.selected_hierarchy_idx == Some(idx);
                        let prefix = if is_sel { "* " } else { "  " };
                        let th = tokens.clone();
                        wb_col = wb_col.push(
                            container(
                                button(text(format!("{prefix}{}", node.label)).size(11))
                                    .on_press(StudioOverlayMsg::SelectHierarchyNode(idx))
                                    .style(move |_, status| th.button_tab_style(is_sel, status)),
                            )
                            .id(Id::from(format!("hierarchy-node-{idx}"))),
                        );
                    }
                }
            }
            WorkbenchTab::Diagnostics => {
                wb_col = wb_col.push(text("Diagnostics & Compiler Output").size(12));
                if self.workbench.diagnostics.is_empty() {
                    wb_col = wb_col.push(
                        text("No diagnostics. Build clean.")
                            .size(11)
                            .color(tokens.success),
                    );
                } else {
                    let t_fix2 = tokens.clone();
                    wb_col = wb_col.push(
                        container(
                            button(text("Ask AI to Fix Diagnostics").size(11))
                                .on_press(StudioOverlayMsg::AskAiFixDiagnostics)
                                .style(move |_, status| t_fix2.button_primary_style(status)),
                        )
                        .id(Id::from("diag-ai-fix-btn")),
                    );
                    for (idx, d) in self.workbench.diagnostics.iter().enumerate() {
                        let td = tokens.clone();
                        wb_col = wb_col.push(
                            container(
                                button(
                                    text(format!(
                                        "{}:{}:{} [{}] {}",
                                        d.rel_path, d.line, d.col, d.code, d.message
                                    ))
                                    .size(11),
                                )
                                .on_press(StudioOverlayMsg::JumpToDiagnostic(idx))
                                .style(move |_, status| td.button_secondary_style(status)),
                            )
                            .id(Id::from(format!("diag-item-{idx}"))),
                        );
                    }
                }
            }
            WorkbenchTab::Assets => {
                wb_col = wb_col.push(text("Managed Assets").size(12));
                for (idx, asset) in self.workbench.assets.iter().take(6).enumerate() {
                    let gen_txt = asset
                        .live_generation
                        .map(|g| format!(" gen={g}"))
                        .unwrap_or_default();
                    let label_row = row![text(format!(
                        "{} ({}B, {}){}",
                        asset.rel_path, asset.byte_len, asset.sha256_prefix, gen_txt
                    ))
                    .size(11)]
                    .spacing(4)
                    .align_y(Alignment::Center);
                    let lower = asset.rel_path.to_ascii_lowercase();
                    let row_with_play = if lower.ends_with(".wav") || lower.ends_with(".ogg") {
                        let tp = tokens.clone();
                        label_row.push(
                            container(
                                button(text("Play Sound").size(10))
                                    .on_press(StudioOverlayMsg::AuditionAsset(idx))
                                    .style(move |_, status| tp.button_secondary_style(status)),
                            )
                            .id(Id::from(format!("asset-play-{idx}"))),
                        )
                    } else if self.is_view3d
                        && (lower.ends_with(".glb") || lower.ends_with(".gltf"))
                    {
                        let t3 = tokens.clone();
                        label_row.push(
                            container(
                                button(text("Insert 3D").size(10))
                                    .on_press(StudioOverlayMsg::InsertGlbAsset(idx))
                                    .style(move |_, status| t3.button_primary_style(status)),
                            )
                            .id(Id::from(format!("asset-insert-3d-{idx}"))),
                        )
                    } else {
                        label_row
                    };
                    wb_col = wb_col.push(row_with_play);
                }
                let kind_pill = |kind: AssetKind, label: &'static str, id_name: &'static str| {
                    let act = self.workbench.asset_kind == kind;
                    let tk = tokens.clone();
                    container(
                        button(text(label).size(11))
                            .on_press(StudioOverlayMsg::AssetKindChanged(kind))
                            .style(move |_, status| tk.button_tab_style(act, status)),
                    )
                    .id(Id::from(id_name))
                };
                let t_as = tokens.clone();
                let t_ab = tokens.clone();
                let t_ar = tokens.clone();
                let t_al = tokens.clone();
                let t_ai = tokens.clone();
                let t_au = tokens.clone();
                wb_col = wb_col
                    .push(text("Import Asset").size(12))
                    .push(
                        row![
                            container(
                                text_input("Source path", &self.workbench.asset_source_path)
                                    .on_input(StudioOverlayMsg::AssetSourceChanged)
                                    .style(move |_, status| t_as.text_input_style(status))
                                    .size(11),
                            )
                            .id(Id::from("asset-source-input"))
                            .width(Length::Fill),
                            container(
                                button(text("Browse...").size(10))
                                    .on_press(StudioOverlayMsg::BrowseAssetFile)
                                    .style(move |_, status| t_ab.button_secondary_style(status)),
                            )
                            .id(Id::from("asset-browse-btn")),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                    .push(
                        row![
                            kind_pill(AssetKind::Png, "PNG", "asset-kind-png"),
                            kind_pill(AssetKind::MeshJson, "Mesh", "asset-kind-mesh"),
                            kind_pill(AssetKind::Glb, "GLB", "asset-kind-glb"),
                            kind_pill(AssetKind::Ogg, "OGG", "asset-kind-ogg"),
                            kind_pill(AssetKind::Wav, "WAV", "asset-kind-wav"),
                        ]
                        .spacing(4),
                    )
                    .push(
                        container(
                            text_input("assets/...", &self.workbench.asset_rel_path)
                                .on_input(StudioOverlayMsg::AssetRelPathChanged)
                                .style(move |_, status| t_ar.text_input_style(status))
                                .size(11),
                        )
                        .id(Id::from("asset-relpath-input")),
                    )
                    .push(
                        container(
                            text_input("License", &self.workbench.asset_license)
                                .on_input(StudioOverlayMsg::AssetLicenseChanged)
                                .style(move |_, status| t_al.text_input_style(status))
                                .size(11),
                        )
                        .id(Id::from("asset-license-input")),
                    )
                    .push(
                        row![
                            container(
                                button(text("Import").size(11))
                                    .on_press(StudioOverlayMsg::ImportAsset)
                                    .style(move |_, status| t_ai.button_primary_style(status)),
                            )
                            .id(Id::from("asset-import-btn")),
                            container(
                                button(text("Undo Asset").size(11))
                                    .on_press(StudioOverlayMsg::UndoLastAsset)
                                    .style(move |_, status| t_au.button_secondary_style(status)),
                            )
                            .id(Id::from("asset-undo-btn")),
                        ]
                        .spacing(6),
                    );
                if !self.workbench.asset_status.is_empty() {
                    wb_col = wb_col.push(
                        text(&self.workbench.asset_status)
                            .size(11)
                            .color(tokens.success),
                    );
                }
                if let Some(err) = &self.workbench.asset_error {
                    wb_col =
                        wb_col.push(text(format!("Error: {err}")).size(11).color(tokens.error));
                }
            }
            WorkbenchTab::Memory => {
                let t_mn = tokens.clone();
                let t_ma = tokens.clone();
                wb_col = wb_col
                    .push(text("Project Memory (.forge/memory.json)").size(12))
                    .push(
                        row![
                            container(
                                text_input(
                                    "Add confirmed preference...",
                                    &self.workbench.memory_new_draft
                                )
                                .on_input(StudioOverlayMsg::MemoryNewDraftChanged)
                                .style(move |_, status| t_mn.text_input_style(status))
                                .size(11),
                            )
                            .id(Id::from("memory-new-input"))
                            .width(Length::Fill),
                            container(
                                button(text("Add").size(11))
                                    .on_press(StudioOverlayMsg::AddMemoryEntry)
                                    .style(move |_, status| t_ma.button_primary_style(status)),
                            )
                            .id(Id::from("memory-add-btn")),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    );
                if self.workbench.memory_entries.is_empty() {
                    wb_col = wb_col.push(
                        text("(no confirmed preferences yet)")
                            .size(11)
                            .color(tokens.muted_foreground),
                    );
                } else {
                    for (idx, item) in self.workbench.memory_entries.iter().enumerate() {
                        let t_mi = tokens.clone();
                        let t_ms = tokens.clone();
                        let t_md = tokens.clone();
                        wb_col = wb_col
                            .push(
                                text(format!("{} (r{})", item.id, item.confirmed_at_seq))
                                    .size(10)
                                    .color(tokens.muted_foreground),
                            )
                            .push(
                                container(
                                    text_input("Preference", &item.draft)
                                        .on_input(move |v| {
                                            StudioOverlayMsg::MemoryEntryDraftChanged(idx, v)
                                        })
                                        .style(move |_, status| t_mi.text_input_style(status))
                                        .size(11),
                                )
                                .id(Id::from(format!("memory-edit-input-{idx}"))),
                            )
                            .push(
                                row![
                                    container(
                                        button(text("Save").size(10))
                                            .on_press(StudioOverlayMsg::SaveMemoryEntry(idx))
                                            .style(
                                                move |_, status| t_ms.button_primary_style(status)
                                            ),
                                    )
                                    .id(Id::from(format!("memory-save-{idx}"))),
                                    container(
                                        button(text("Delete").size(10))
                                            .on_press(StudioOverlayMsg::DeleteMemoryEntry(idx))
                                            .style(move |_, status| t_md
                                                .button_destructive_style(status)),
                                    )
                                    .id(Id::from(format!("memory-delete-{idx}"))),
                                ]
                                .spacing(4),
                            );
                    }
                }
                if !self.workbench.memory_status.is_empty() {
                    wb_col = wb_col.push(
                        text(&self.workbench.memory_status)
                            .size(11)
                            .color(tokens.success),
                    );
                }
                if let Some(err) = &self.workbench.memory_error {
                    wb_col =
                        wb_col.push(text(format!("Error: {err}")).size(11).color(tokens.error));
                }
            }
        }

        let t_wb = tokens.clone();
        container(scrollable(wb_col).spacing(5))
            .id(Id::from("studio-workbench"))
            .padding(14)
            .width(Length::Fixed(self.workbench_width()))
            .style(move |_| t_wb.surface_panel())
            .into()
    }
}
