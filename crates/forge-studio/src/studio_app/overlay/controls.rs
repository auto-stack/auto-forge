//! On-demand command strip, inspector and AI composer.

use super::*;
use iced::widget::column;

impl StudioOverlayUi {
    pub(super) fn commands(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let mut top_row = row![
            self.command(
                tokens,
                Icon::Home,
                "Home",
                StudioOverlayMsg::ReturnHome,
                false,
                "return-home"
            ),
            self.command(
                tokens,
                Icon::Plus,
                "Create",
                StudioOverlayMsg::SetMode(InteractionMode::Create),
                self.mode == InteractionMode::Create,
                "mode-create"
            ),
            self.command(
                tokens,
                Icon::Pencil,
                "Edit",
                StudioOverlayMsg::SetMode(InteractionMode::Edit),
                self.mode == InteractionMode::Edit,
                "mode-edit"
            ),
            self.command(
                tokens,
                Icon::Play,
                "Play",
                StudioOverlayMsg::SetMode(InteractionMode::Play),
                self.mode == InteractionMode::Play,
                "mode-play"
            ),
            self.command(
                tokens,
                Icon::Undo,
                "Undo",
                StudioOverlayMsg::Undo,
                false,
                "action-undo"
            ),
            self.command(
                tokens,
                Icon::Redo,
                "Redo",
                StudioOverlayMsg::Redo,
                false,
                "action-redo"
            ),
        ]
        .spacing(4)
        .align_y(Alignment::Center);

        if self.has_pending_preview || self.authoring.pending_proposal.is_some() {
            top_row = top_row.push(self.command(
                tokens,
                Icon::Check,
                "Accept",
                StudioOverlayMsg::AcceptPreview,
                false,
                "accept-preview",
            ));
        }

        let wrap_commands = self.logical_size[0] < 440.;
        if !wrap_commands {
            top_row = top_row.push(Space::new().width(Length::Fill));
        }
        top_row = top_row
            .push(self.command(
                tokens,
                Icon::Tools,
                "Tools",
                StudioOverlayMsg::ToggleWorkbench,
                self.workbench.open,
                "workbench-toggle",
            ))
            .push(self.command(
                tokens,
                Icon::Spark,
                "Ask AI",
                StudioOverlayMsg::ToggleAiBar,
                self.ai_visible(),
                "command-ai",
            ))
            .push(self.command(
                tokens,
                Icon::Layers,
                "Studios",
                StudioOverlayMsg::ToggleStudiosMenu,
                self.studios_menu_open
                    || self.tilemap.tileset_modal_open
                    || self.anim_studio.modal_open
                    || self.char_studio.foundry_open
                    || self.char_studio.wardrobe_open
                    || self.rig_studio.modal_open
                    || self.fx_studio.fx_modal_open
                    || self.fx_studio.input_modal_open
                    || self.gameplay3d_studio.modal_open
                    || self.tilemap.active_paint,
                "studio-studios-toggle",
            ))
            .push(self.command(
                tokens,
                Icon::Export,
                "Export",
                StudioOverlayMsg::ToggleExportModal,
                self.export_modal.open,
                "export-bundle-toggle",
            ))
            .push(self.command(
                tokens,
                Icon::Settings,
                "Settings",
                StudioOverlayMsg::ToggleSettingsModal,
                self.settings_open,
                "studio-settings-toggle",
            ));

        let commands: SurfaceElement<'_, StudioOverlayMsg> = if wrap_commands {
            top_row.wrap().into()
        } else {
            top_row.into()
        };
        let top_bar = container(commands)
            .id(Id::from("studio-toolbar"))
            .padding([6, 10])
            .width(Length::Fill)
            .style({
                let t = tokens.clone();
                move |_| t.surface_toolbar()
            });

        container(top_bar)
            .padding([8, 12])
            .width(Length::Fill)
            .into()
    }

    pub(super) fn inspector(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let mut inspector_col = column![row![
            panel_heading(
                Icon::Pencil,
                if self.needs_reset_confirm {
                    "Review reset"
                } else if self.is_view3d && !self.read_only {
                    "Transform"
                } else {
                    "Properties"
                },
                tokens
            ),
            Space::new().width(Length::Fill),
            dismiss(
                tokens,
                "inspector-close",
                if self.needs_reset_confirm {
                    StudioOverlayMsg::CancelReset
                } else {
                    StudioOverlayMsg::ToggleInspector
                }
            ),
        ]
        .align_y(Alignment::Center),]
        .spacing(10);

        if self.has_selection {
            inspector_col = inspector_col.push(
                text(&self.selected_summary)
                    .size(14)
                    .color(tokens.muted_foreground),
            );
            if self.read_only {
                inspector_col =
                    inspector_col.push(text("Read-only · computed or unbound value").size(12));
            }
        }
        if self.authoring.fields.is_empty() {
            for (k, v) in self.inspector_properties.iter().take(4) {
                inspector_col = inspector_col.push(text(format!("{k} = {v}")).size(12));
            }
        } else {
            // Only sort display order. Apply and error messages must retain the
            // original field index even if a model declares its geometry first.
            let mut fields: Vec<_> = self.authoring.fields.iter().enumerate().collect();
            if self.is_view3d {
                fields.sort_by_key(|(_, field)| match field.label.as_str() {
                    "position" => 0,
                    "rotation" => 1,
                    "scale" => 2,
                    _ => 3,
                });
            }
            for (idx, field) in fields {
                if field.editable {
                    let ti = tokens.clone();
                    let tb = tokens.clone();
                    let label = match field.label.as_str() {
                        "label" => "Label",
                        "style" => "Style",
                        "position" if self.is_view3d => "Position (X, Y, Z)",
                        "position" => "Position",
                        "rotation" if self.is_view3d => "Rotation (radians)",
                        "kind" => "Kind",
                        "height" => "Height",
                        "width" => "Width",
                        "depth" => "Depth",
                        "radius_top" => "Top radius",
                        "radius_bottom" => "Bottom radius",
                        "color" => "Color",
                        "emissive" => "Emission",
                        "scale" => "Scale",
                        "size" => "Size",
                        other => other,
                    };
                    let input = container(
                        text_input(&field.value_text, &field.draft)
                            .on_input(move |v| StudioOverlayMsg::InspectorDraftChanged(idx, v))
                            .style(move |_, status| ti.text_input_style(status))
                            .padding([9, 10])
                            .size(14),
                    )
                    .id(Id::from(format!("inspector-input-{idx}")))
                    .width(Length::Fill);
                    let apply = container(
                        button(text("Apply").font(SEMIBOLD).size(14))
                            .padding([9, 12])
                            .on_press(StudioOverlayMsg::ApplyInspectorField(idx))
                            .style(move |_, status| tb.button_primary_style(status)),
                    )
                    .id(Id::from(format!("inspector-apply-{idx}")));
                    inspector_col = inspector_col.push(
                        column![
                            text(label).font(SEMIBOLD).size(15),
                            row![input, apply].spacing(8).align_y(Alignment::Center)
                        ]
                        .spacing(6),
                    );
                } else {
                    inspector_col = inspector_col
                        .push(text(format!("{} = {}", field.label, field.value_text)).size(12));
                }
                if let Some(error) = &field.error {
                    inspector_col = inspector_col.push(
                        container(text(error).size(12).color(tokens.error))
                            .id(Id::from(format!("inspector-error-{idx}"))),
                    );
                }
            }
        }

        if self.needs_reset_confirm {
            let t_yes = tokens.clone();
            let t_no = tokens.clone();
            inspector_col = inspector_col.push(
                row![
                    container(
                        button(text("Confirm Reset").size(12))
                            .on_press(StudioOverlayMsg::ConfirmReset)
                            .style(move |_, status| t_yes.button_destructive_style(status)),
                    )
                    .id(Id::from("confirm-reset")),
                    container(
                        button(text("Cancel").size(12))
                            .on_press(StudioOverlayMsg::CancelReset)
                            .style(move |_, status| t_no.button_secondary_style(status)),
                    )
                    .id(Id::from("cancel-reset")),
                ]
                .spacing(6),
            );
        }

        if !self.authoring.slots.is_empty() {
            inspector_col = inspector_col.push(text("Creation Slots").size(13));
            for (idx, slot) in self.authoring.slots.iter().take(3).enumerate() {
                let state_lbl = if slot.bound { "Bound" } else { "Unbound" };
                let mut slot_box = column![text(format!(
                    "{} ({state_lbl}) - {}",
                    slot.slot.action, slot.status
                ))
                .size(11)]
                .spacing(4);
                let ts1 = tokens.clone();
                let mut slot_btns = row![container(
                    button(text(if slot.bound { "Inspect" } else { "Trigger" }).size(11))
                        .on_press(StudioOverlayMsg::TriggerSlot(idx))
                        .style(move |_, status| ts1.button_secondary_style(status)),
                )
                .id(Id::from(format!("slot-trigger-{idx}")))]
                .spacing(4);
                if slot.question.is_some() {
                    let ts2 = tokens.clone();
                    let ts3 = tokens.clone();
                    slot_btns = slot_btns
                        .push(
                            container(
                                button(text("Recommend").size(11))
                                    .on_press(StudioOverlayMsg::UseSlotRecommendation(idx))
                                    .style(move |_, status| ts2.button_primary_style(status)),
                            )
                            .id(Id::from(format!("slot-recommend-{idx}"))),
                        )
                        .push(
                            container(
                                button(text("Defer").size(11))
                                    .on_press(StudioOverlayMsg::DeferSlot(idx))
                                    .style(move |_, status| ts3.button_secondary_style(status)),
                            )
                            .id(Id::from(format!("slot-defer-{idx}"))),
                        );
                }
                if slot.pending_job_id.is_some() {
                    let ts4 = tokens.clone();
                    slot_btns = slot_btns.push(
                        container(
                            button(text("Accept Slot").size(11))
                                .on_press(StudioOverlayMsg::AcceptSlotProposal(idx))
                                .style(move |_, status| ts4.button_primary_style(status)),
                        )
                        .id(Id::from(format!("slot-accept-{idx}"))),
                    );
                }
                slot_box = slot_box.push(slot_btns);
                inspector_col = inspector_col.push(slot_box);
            }
        }

        if !self.authoring.preferences.is_empty() {
            inspector_col = inspector_col.push(
                text(format!(
                    "Memory Prefs: {}",
                    self.authoring.preferences.len()
                ))
                .size(11)
                .color(tokens.muted_foreground),
            );
        }

        if !self.export_status.is_empty() {
            inspector_col =
                inspector_col.push(text(&self.export_status).size(12).color(tokens.info));
        }

        let t_insp = tokens.clone();
        container(scrollable(inspector_col).spacing(4))
            .id(Id::from("studio-inspector"))
            .padding(16)
            .width(Length::Fixed(INSPECTOR_WIDTH))
            .style(move |_| t_insp.surface_panel())
            .into()
    }

    pub(super) fn ai_bar(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let ta_in = tokens.clone();
        let ta_ask = tokens.clone();
        let mut header = row![
            panel_heading(Icon::Spark, "Ask AI", tokens),
            Space::new().width(Length::Fill)
        ];
        header = header.push(dismiss(tokens, "ai-close", StudioOverlayMsg::ToggleAiBar));
        let mut ai_col = column![header.align_y(Alignment::Center)].spacing(10);
        if self.mode == InteractionMode::Edit || self.has_selection {
            ai_col = ai_col.push(
                row![
                    self.scope_button(
                        tokens,
                        ScopeTier::SingleInstance,
                        "Selection",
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
                .spacing(8)
                .wrap(),
            );
        }
        let mut ai_row = row![
            container(
                text_input("Describe a change...", &self.authoring.ai_prompt)
                    .on_input(StudioOverlayMsg::AiPromptChanged)
                    .style(move |_, status| ta_in.text_input_style(status))
                    .padding([10, 12])
                    .size(15)
            )
            .id(Id::from("ai-prompt-input"))
            .width(Length::Fill),
            container(
                button(text("Ask AI").font(SEMIBOLD).size(15))
                    .padding([10, 16])
                    .on_press(StudioOverlayMsg::AskAi)
                    .style(move |_, status| ta_ask.button_primary_style(status))
            )
            .id(Id::from("ai-ask-btn")),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if self.authoring.ai_in_flight {
            let ta_can = tokens.clone();
            ai_row = ai_row.push(
                container(
                    button(text("Cancel").size(13))
                        .padding([9, 12])
                        .on_press(StudioOverlayMsg::CancelAi)
                        .style(move |_, status| ta_can.button_secondary_style(status)),
                )
                .id(Id::from("ai-cancel-btn")),
            );
        }
        ai_col = ai_col.push(ai_row);

        if let Some(prop) = &self.authoring.pending_proposal {
            ai_col = ai_col.push(
                text(format!(
                    "Proposal [{}]: {} (Files: {})",
                    prop.job_id,
                    prop.explanation,
                    prop.affected_files.join(", ")
                ))
                .size(12),
            );
            for diff in prop.diffs.iter().take(2) {
                for line in diff.lines.iter().take(4) {
                    ai_col = ai_col.push(
                        text(format!("  {} {} {}", diff.rel_path, line.prefix, line.text))
                            .size(11)
                            .color(tokens.muted_foreground),
                    );
                }
            }
            let ta_acc = tokens.clone();
            let ta_rej = tokens.clone();
            ai_col = ai_col.push(
                row![
                    container(
                        button(text("Accept AI").size(12))
                            .on_press(StudioOverlayMsg::AcceptAiProposal)
                            .style(move |_, status| ta_acc.button_primary_style(status)),
                    )
                    .id(Id::from("ai-accept-btn")),
                    container(
                        button(text("Reject AI").size(12))
                            .on_press(StudioOverlayMsg::RejectAiProposal)
                            .style(move |_, status| ta_rej.button_destructive_style(status)),
                    )
                    .id(Id::from("ai-reject-btn")),
                ]
                .spacing(8),
            );
        }

        if self.authoring.ai_in_flight {
            ai_col = ai_col.push(
                text(format!(
                    "AI [{} · {} chars] {}",
                    self.authoring.ai_stage,
                    self.authoring.ai_stream_chars,
                    self.authoring.ai_stream_preview
                ))
                .size(11)
                .color(tokens.info),
            );
        }

        if !self.authoring.ai_status.is_empty() {
            ai_col = ai_col.push(text(&self.authoring.ai_status).size(11).color(
                if self.authoring.ai_status.contains("failed") {
                    tokens.error
                } else {
                    tokens.muted_foreground
                },
            ));
        }

        let t_ai = tokens.clone();
        let ai_bar = container(scrollable(ai_col).spacing(4))
            .id(Id::from("studio-ai-bar"))
            .padding(16)
            .max_width(720.)
            .max_height((self.logical_size[1] * 0.58).max(170.))
            .width(Length::Fill)
            .style(move |_| t_ai.surface_popover());

        container(ai_bar)
            .padding([12, 16])
            .center_x(Length::Fill)
            .into()
    }
}
