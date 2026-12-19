//! Project settings, export and the editor chooser.

use super::*;
use iced::widget::column;

impl StudioOverlayUi {
    pub(super) fn export_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let te_in1 = tokens.clone();
        let te_in2 = tokens.clone();
        let te_ac = tokens.clone();
        let te_a2r = tokens.clone();
        let te_br = tokens.clone();
        let te_pop = tokens.clone();
        let ac_act = self.export_modal.backend == OutputBackend::Ac;
        let a2r_act = self.export_modal.backend == OutputBackend::A2r;
        let te_qac = tokens.clone();
        let te_qa2r = tokens.clone();
        let mut modal_col = column![
            text("Export & Standalone Bundle").size(15),
            row![
                text("Quick Target:")
                    .size(11)
                    .color(tokens.muted_foreground),
                container(
                    button(text("Export AC").size(11))
                        .padding([4, 10])
                        .on_press(StudioOverlayMsg::ExportAc)
                        .style(move |_, status| te_qac.button_tab_style(ac_act, status)),
                )
                .id(Id::from("export-ac")),
                container(
                    button(text("Export A2R").size(11))
                        .padding([4, 10])
                        .on_press(StudioOverlayMsg::ExportA2r)
                        .style(move |_, status| te_qa2r.button_tab_style(a2r_act, status)),
                )
                .id(Id::from("export-a2r")),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            text("Product Name").size(11).color(tokens.muted_foreground),
            container(
                text_input("Product Name", &self.export_modal.product_name)
                    .on_input(StudioOverlayMsg::ExportNameChanged)
                    .style(move |_, status| te_in1.text_input_style(status))
                    .size(12),
            )
            .id(Id::from("export-name-input")),
            row![
                container(
                    button(text(if ac_act { "AC Native *" } else { "AC Native" }).size(12))
                        .on_press(StudioOverlayMsg::ExportBackendSelected(OutputBackend::Ac))
                        .style(move |_, status| te_ac.button_tab_style(ac_act, status)),
                )
                .id(Id::from("export-backend-ac")),
                container(
                    button(
                        text(if a2r_act {
                            "A2R Native *"
                        } else {
                            "A2R Native"
                        })
                        .size(12)
                    )
                    .on_press(StudioOverlayMsg::ExportBackendSelected(OutputBackend::A2r))
                    .style(move |_, status| te_a2r.button_tab_style(a2r_act, status)),
                )
                .id(Id::from("export-backend-a2r")),
            ]
            .spacing(6),
            text("Output Directory")
                .size(11)
                .color(tokens.muted_foreground),
            row![
                container(
                    text_input("Output Directory", &self.export_modal.output_dir)
                        .on_input(StudioOverlayMsg::ExportDirChanged)
                        .style(move |_, status| te_in2.text_input_style(status))
                        .size(12),
                )
                .id(Id::from("export-dir-input"))
                .width(Length::Fill),
                container(
                    button(text("Browse...").size(11))
                        .on_press(StudioOverlayMsg::BrowseExportDir)
                        .style(move |_, status| te_br.button_secondary_style(status)),
                )
                .id(Id::from("export-browse-btn")),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(6);

        if self.export_modal.gate_diagnostics.is_empty() {
            modal_col =
                modal_col.push(text("Pre-export gate: PASS").size(11).color(tokens.success));
        } else {
            for diag in &self.export_modal.gate_diagnostics {
                modal_col = modal_col.push(
                    text(format!("Gate Blocked: {diag}"))
                        .size(11)
                        .color(tokens.error),
                );
            }
        }
        if self.export_modal.in_flight && !self.export_modal.job_stage.is_empty() {
            modal_col = modal_col.push(
                text(format!("Stage: {}", self.export_modal.job_stage))
                    .size(11)
                    .color(tokens.info),
            );
        }
        if !self.export_modal.status.is_empty() {
            modal_col = modal_col.push(text(&self.export_modal.status).size(11));
        }
        if let Some(err) = &self.export_modal.last_error {
            modal_col = modal_col.push(text(format!("Error: {err}")).size(11).color(tokens.error));
        }
        if let Some(verify_line) = &self.export_modal.last_verify_status {
            modal_col = modal_col.push(text(verify_line).size(11).color(tokens.success));
        }
        if let Some(exe) = &self.export_modal.last_built_exe {
            modal_col = modal_col.push(
                text(format!("Output Exe: {}", exe.display()))
                    .size(11)
                    .color(tokens.success),
            );
        }

        let te_bld = tokens.clone();
        let te_cls = tokens.clone();
        let mut modal_btns = row![container(
            button(text("Build Bundle").size(12))
                .on_press(StudioOverlayMsg::BuildExportBundle)
                .style(move |_, status| te_bld.button_primary_style(status)),
        )
        .id(Id::from("export-build-btn"))]
        .spacing(8);
        if self.export_modal.last_built_exe.is_some() {
            let te_open = tokens.clone();
            modal_btns = modal_btns.push(
                container(
                    button(text("Open Output Folder").size(12))
                        .on_press(StudioOverlayMsg::OpenExportDir)
                        .style(move |_, status| te_open.button_secondary_style(status)),
                )
                .id(Id::from("export-open-dir-btn")),
            );
        }
        if self.export_modal.in_flight {
            let te_can = tokens.clone();
            modal_btns = modal_btns.push(
                container(
                    button(text("Cancel Export").size(12))
                        .on_press(StudioOverlayMsg::CancelExport)
                        .style(move |_, status| te_can.button_destructive_style(status)),
                )
                .id(Id::from("export-cancel-btn")),
            );
        }
        modal_btns = modal_btns.push(
            container(
                button(text("Close").size(12))
                    .on_press(StudioOverlayMsg::CloseExportModal)
                    .style(move |_, status| te_cls.button_secondary_style(status)),
            )
            .id(Id::from("export-close-btn")),
        );
        modal_col = modal_col.push(modal_btns);

        container(
            container(modal_col)
                .padding(14)
                .width(Length::Fixed(460.0))
                .style(move |_| te_pop.surface_popover()),
        )
        .id(Id::from("studio-export-modal"))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .into()
    }

    pub(super) fn settings_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let active_family = ThemeFamily::from_name(&self.theme_family);
        let active_mode = ThemeMode::from_name(&self.theme_mode);
        let fam_btn = |fam_id: &'static str, label: &'static str| {
            let is_act = active_family == ThemeFamily::from_name(fam_id);
            let tf = tokens.clone();
            container(
                button(text(label).size(12))
                    .padding([5, 10])
                    .on_press(StudioOverlayMsg::SelectThemeFamily(fam_id.to_string()))
                    .style(move |_, status| tf.button_tab_style(is_act, status)),
            )
            .id(Id::from(format!(
                "studio-theme-family-{}",
                fam_id.to_ascii_lowercase()
            )))
        };
        let mode_btn = |m_id: &'static str, label: &'static str| {
            let is_act = active_mode == ThemeMode::from_name(m_id);
            let tm = tokens.clone();
            container(
                button(text(label).size(12))
                    .padding([5, 10])
                    .on_press(StudioOverlayMsg::SelectThemeMode(m_id.to_string()))
                    .style(move |_, status| tm.button_tab_style(is_act, status)),
            )
            .id(Id::from(format!("studio-theme-mode-{m_id}")))
        };
        let ts_close = tokens.clone();
        let ts_pop = tokens.clone();
        let modal_col = column![
            row![
                text("Studio Settings").size(16),
                container(text("")).width(Length::Fill),
                container(
                    button(text("Close").size(12))
                        .padding([5, 10])
                        .on_press(StudioOverlayMsg::CloseSettingsModal)
                        .style(move |_, status| ts_close.button_secondary_style(status)),
                )
                .id(Id::from("studio-settings-close")),
            ]
            .align_y(Alignment::Center),
            text("Appearance").size(12).color(tokens.muted_foreground),
            row![
                text("Theme")
                    .size(12)
                    .color(tokens.muted_foreground)
                    .width(70),
                fam_btn("stella", "Stella"),
                fam_btn("Auto", "Auto"),
                fam_btn("Solarized", "Solarized"),
                fam_btn("scaffold", "Scaffold"),
                fam_btn("zinc", "Zinc"),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![
                text("Mode")
                    .size(12)
                    .color(tokens.muted_foreground)
                    .width(70),
                mode_btn("dark", "Dark"),
                mode_btn("light", "Light"),
                mode_btn("system", "System"),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            text("AI Edit Scope")
                .size(12)
                .color(tokens.muted_foreground),
            row![
                self.scope_button(
                    tokens,
                    ScopeTier::SingleInstance,
                    "Single",
                    "ai-scope-single"
                ),
                self.scope_button(
                    tokens,
                    ScopeTier::Collection,
                    "Collection",
                    "ai-scope-collection"
                ),
                self.scope_button(tokens, ScopeTier::GeneratorRule, "Rule", "ai-scope-rule"),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            text(
                "Shortcuts: F5 Play/Stop · Ctrl+S Save · Ctrl+Z/Y Undo/Redo · F3 Debug · Esc Close"
            )
            .size(11)
            .color(tokens.muted_foreground),
        ]
        .spacing(10);

        container(
            container(modal_col)
                .padding(18)
                .width(Length::Fixed(480.0))
                .style(move |_| ts_pop.surface_popover()),
        )
        .id(Id::from("studio-settings-modal"))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .into()
    }

    pub(super) fn studios_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let tm_ts = tokens.clone();
        let tm_pt = tokens.clone();
        let tm_an = tokens.clone();
        let tm_cf = tokens.clone();
        let tm_wd = tokens.clone();
        let tm_rg = tokens.clone();
        let tm_fx = tokens.clone();
        let tm_in = tokens.clone();
        let tm_cl = tokens.clone();
        let tm_pop = tokens.clone();
        let menu_col = column![
            row![
                text("Studios").size(15),
                container(text("")).width(Length::Fill),
                container(
                    button(text("Close").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CloseStudiosMenu)
                        .style(move |_, status| tm_cl.button_secondary_style(status)),
                )
                .id(Id::from("studios-menu-close")),
            ]
            .align_y(Alignment::Center),
            row![
                container(
                    button(text("TileSet Studio").size(12))
                        .padding([7, 12])
                        .on_press(StudioOverlayMsg::OpenTileSetStudio)
                        .style(move |_, status| tm_ts.button_primary_style(status)),
                )
                .id(Id::from("open-tileset-studio")),
                container(
                    button(
                        text(if self.tilemap.active_paint {
                            "Exit TileMap Paint"
                        } else {
                            "TileMap Paint"
                        })
                        .size(12)
                    )
                    .padding([7, 12])
                    .on_press(StudioOverlayMsg::ToggleTileMapPaint)
                    .style(
                        move |_, status| tm_pt.button_tab_style(self.tilemap.active_paint, status)
                    ),
                )
                .id(Id::from("toggle-tilemap-paint")),
                container(
                    button(text("Sprite Anim").size(12))
                        .padding([7, 12])
                        .on_press(StudioOverlayMsg::OpenAnimStudio)
                        .style(move |_, status| tm_an.button_secondary_style(status)),
                )
                .id(Id::from("open-anim-studio")),
            ]
            .spacing(8),
            row![
                container(
                    button(text("Character Foundry").size(12))
                        .padding([7, 12])
                        .on_press(StudioOverlayMsg::OpenCharFoundry)
                        .style(move |_, status| tm_cf.button_secondary_style(status)),
                )
                .id(Id::from("open-char-foundry")),
                container(
                    button(text("Wardrobe & Gear").size(12))
                        .padding([7, 12])
                        .on_press(StudioOverlayMsg::OpenWardrobeStudio)
                        .style(move |_, status| tm_wd.button_secondary_style(status)),
                )
                .id(Id::from("open-wardrobe-studio")),
                container(
                    button(text("Rig & IK Studio").size(12))
                        .padding([7, 12])
                        .on_press(StudioOverlayMsg::OpenRigStudio)
                        .style(move |_, status| tm_rg.button_secondary_style(status)),
                )
                .id(Id::from("open-rig-studio")),
            ]
            .spacing(8),
            row![
                container(
                    button(text("FX & Lighting").size(12))
                        .padding([7, 12])
                        .on_press(StudioOverlayMsg::OpenFxStudio)
                        .style(move |_, status| tm_fx.button_secondary_style(status)),
                )
                .id(Id::from("open-fx-studio")),
                container(
                    button(text("InputMap & Audio").size(12))
                        .padding([7, 12])
                        .on_press(StudioOverlayMsg::OpenInputMapStudio)
                        .style(move |_, status| tm_in.button_secondary_style(status)),
                )
                .id(Id::from("open-input-studio")),
            ]
            .spacing(8),
            row![container(
                button(text("3D Gameplay & Sky").size(12))
                    .padding([7, 12])
                    .on_press(StudioOverlayMsg::OpenGameplay3dStudio)
                    .style({
                        let tm_g3 = tokens.clone();
                        move |_, status| tm_g3.button_secondary_style(status)
                    }),
            )
            .id(Id::from("open-gameplay3d-studio")),]
            .spacing(8),
        ]
        .spacing(10);

        container(
            container(menu_col)
                .padding(16)
                .width(Length::Fixed(520.0))
                .style(move |_| tm_pop.surface_popover()),
        )
        .id(Id::from("studio-studios-menu"))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .into()
    }
}
