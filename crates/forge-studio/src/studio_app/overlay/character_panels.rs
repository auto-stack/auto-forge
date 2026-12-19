//! Character and skeleton tools.

use super::*;
use iced::widget::column;

impl StudioOverlayUi {
    pub(super) fn foundry_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let cf_pop = tokens.clone();
        let cf_cls = tokens.clone();
        let cf_wd = tokens.clone();
        let cf_turn = tokens.clone();
        let cf_step = tokens.clone();
        let cf_rand = tokens.clone();
        let cf_sp = tokens.clone();
        let cf_sn = tokens.clone();
        let cf_sv = tokens.clone();
        let cf_fc = tokens.clone();
        let cf_hr = tokens.clone();
        let cf_hd = tokens.clone();
        let cf_hi = tokens.clone();
        let cf_npc = tokens.clone();

        let app = &self.char_studio.char_doc.appearance;
        let header_info = format!(
            "{} | Seed #{} | {:?}",
            app.name, app.seed, self.char_studio.preview_facing
        );

        let skin_btn = |idx: u8| {
            let act = app.skin_tone == idx;
            let tc = tokens.clone();
            container(
                button(text(format!("S{}", idx + 1)).size(10))
                    .padding([4, 7])
                    .on_press(StudioOverlayMsg::CharSetSkin(idx))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(format!("char-skin-{idx}")))
        };
        let hairc_btn = |idx: u8| {
            let act = app.hair_color == idx;
            let tc = tokens.clone();
            container(
                button(text(format!("H{}", idx + 1)).size(10))
                    .padding([4, 7])
                    .on_press(StudioOverlayMsg::CharSetHairColor(idx))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(format!("char-hair-color-{idx}")))
        };
        let eye_btn = |idx: u8| {
            let act = app.eye_color == idx;
            let tc = tokens.clone();
            container(
                button(text(format!("E{}", idx + 1)).size(10))
                    .padding([4, 7])
                    .on_press(StudioOverlayMsg::CharSetEyeColor(idx))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(format!("char-eye-{idx}")))
        };
        let build_btn = |idx: u8, label: &'static str| {
            let act = app.body_build == idx;
            let tc = tokens.clone();
            container(
                button(text(label).size(10))
                    .padding([4, 8])
                    .on_press(StudioOverlayMsg::CharSetBodyBuild(idx))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(format!("char-build-{idx}")))
        };

        let mut npc_row = row![
            container(
                button(text("Batch 4 NPCs").size(11))
                    .padding([4, 9])
                    .on_press(StudioOverlayMsg::CharBatchNpcs)
                    .style(move |_, status| cf_npc.button_primary_style(status)),
            )
            .id(Id::from("char-batch-npcs")),
            {
                let act = self.char_studio.active_char_id == "hero";
                let tc = tokens.clone();
                container(
                    button(text("Hero").size(10))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::CharSelectChar("hero".into()))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from("char-select-hero"))
            },
        ]
        .spacing(5)
        .align_y(Alignment::Center);

        for (idx, npc) in self.char_studio.npcs.iter().take(4).enumerate() {
            let act = self.char_studio.active_char_id == npc.id;
            let tc = tokens.clone();
            let nid = npc.id.clone();
            npc_row = npc_row.push(
                container(
                    button(text(nid.clone()).size(10))
                        .padding([4, 7])
                        .on_press(StudioOverlayMsg::CharSelectChar(nid))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(format!("char-select-npc-{idx}"))),
            );
        }

        let left_col = column![
            canvas::Canvas::new(PaperDollPreviewCanvas::from_state(&self.char_studio))
                .width(Length::Fixed(195.0))
                .height(Length::Fixed(195.0)),
            row![
                container(
                    button(text("Turn").size(11))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::CharCycleFacing)
                        .style(move |_, status| cf_turn.button_secondary_style(status)),
                )
                .id(Id::from("char-turn")),
                container(
                    button(text("Step").size(11))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::CharStepFrame)
                        .style(move |_, status| cf_step.button_secondary_style(status)),
                )
                .id(Id::from("char-step-frame")),
                container(
                    button(text("Randomize").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CharRandomize)
                        .style(move |_, status| cf_rand.button_primary_style(status)),
                )
                .id(Id::from("char-randomize")),
            ]
            .spacing(5),
        ]
        .spacing(8);

        let right_col = column![
            row![
                container(
                    button(text("Seed -").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CharStepSeed(-1))
                        .style(move |_, status| cf_sp.button_secondary_style(status)),
                )
                .id(Id::from("char-seed-prev")),
                container(
                    button(text("Seed +").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CharStepSeed(1))
                        .style(move |_, status| cf_sn.button_secondary_style(status)),
                )
                .id(Id::from("char-seed-next")),
                container(
                    button(text("Save & Apply").size(11))
                        .padding([4, 10])
                        .on_press(StudioOverlayMsg::SaveCharStudio)
                        .style(move |_, status| cf_sv.button_primary_style(status)),
                )
                .id(Id::from("char-save")),
            ]
            .spacing(6),
            row![
                container(
                    button(text(format!("Face: {}", app.face_label())).size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CharCycleFace)
                        .style(move |_, status| cf_fc.button_secondary_style(status)),
                )
                .id(Id::from("char-face-next")),
                container(
                    button(text(format!("Hair: {}", app.hair_label())).size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CharCycleHair)
                        .style(move |_, status| cf_hr.button_secondary_style(status)),
                )
                .id(Id::from("char-hair-next")),
                build_btn(0, "Slim"),
                build_btn(1, "Std"),
                build_btn(2, "Stout"),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
            row![
                text("Skin:").size(11).color(tokens.muted_foreground),
                skin_btn(0),
                skin_btn(1),
                skin_btn(2),
                skin_btn(3),
                skin_btn(4),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
            row![
                text("HairC:").size(11).color(tokens.muted_foreground),
                hairc_btn(0),
                hairc_btn(1),
                hairc_btn(2),
                hairc_btn(3),
                hairc_btn(4),
                hairc_btn(5),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
            row![
                text("Eyes:").size(11).color(tokens.muted_foreground),
                eye_btn(0),
                eye_btn(1),
                eye_btn(2),
                eye_btn(3),
                eye_btn(4),
                container(
                    button(text("H-").size(10))
                        .padding([4, 7])
                        .on_press(StudioOverlayMsg::CharAdjustHeight(-0.05))
                        .style(move |_, status| cf_hd.button_secondary_style(status)),
                )
                .id(Id::from("char-height-dec")),
                container(
                    button(text("H+").size(10))
                        .padding([4, 7])
                        .on_press(StudioOverlayMsg::CharAdjustHeight(0.05))
                        .style(move |_, status| cf_hi.button_secondary_style(status)),
                )
                .id(Id::from("char-height-inc")),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
            npc_row,
        ]
        .spacing(8)
        .width(Length::Fill);

        let modal_col = column![
            row![
                panel_heading(Icon::Pencil, "Character Foundry", tokens),
                container(text(header_info).size(11).color(tokens.muted_foreground))
                    .padding([0, 8]),
                container(text("")).width(Length::Fill),
                container(
                    button(text("Wardrobe").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::OpenWardrobeStudio)
                        .style(move |_, status| cf_wd.button_secondary_style(status)),
                )
                .id(Id::from("char-to-wardrobe")),
                container(
                    button(text("Close").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CloseCharFoundry)
                        .style(move |_, status| cf_cls.button_secondary_style(status)),
                )
                .id(Id::from("close-char-foundry")),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![left_col, right_col].spacing(14),
            text(&self.char_studio.status)
                .size(11)
                .color(tokens.muted_foreground),
        ]
        .spacing(10);

        container(
            container(modal_col)
                .padding(16)
                .width(Length::Fixed(650.0))
                .style(move |_| cf_pop.surface_popover()),
        )
        .id(Id::from("char-foundry-modal"))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .into()
    }

    pub(super) fn wardrobe_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let wd_pop = tokens.clone();
        let wd_cls = tokens.clone();
        let wd_fd = tokens.clone();
        let wd_un = tokens.clone();
        let wd_gen = tokens.clone();
        let wd_sv = tokens.clone();
        let wd_q = tokens.clone();
        let wd_ad = tokens.clone();
        let wd_ai = tokens.clone();
        let wd_dd = tokens.clone();
        let wd_di = tokens.clone();

        let totals = self.char_studio.total_stats();
        let stats_line = format!(
            "ATK {} | DEF {} | SPD {} | HP {} | CRIT {}%",
            totals.atk, totals.def, totals.spd, totals.hp, totals.crit_pct
        );

        let slot_btn = |slot: GearSlot, id_name: &'static str| {
            let act = self.char_studio.selected_slot == slot;
            let tc = tokens.clone();
            container(
                button(text(slot.label()).size(11))
                    .padding([4, 9])
                    .on_press(StudioOverlayMsg::GearSelectSlot(slot))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(id_name))
        };

        let equipped_id = self
            .char_studio
            .char_doc
            .equipped
            .get(&self.char_studio.selected_slot)
            .cloned();
        let slot_items = self
            .char_studio
            .registry
            .items_for_slot(self.char_studio.selected_slot);
        let mut items_col = column![].spacing(4);
        for (idx, item) in slot_items.iter().take(6).enumerate() {
            let is_eq = equipped_id.as_deref() == Some(item.item.id.as_str());
            let tc = tokens.clone();
            let label = format!(
                "{} (ATK+{} DEF+{} SPD+{})",
                item.item.name, item.stats.atk, item.stats.def, item.stats.spd
            );
            items_col = items_col.push(
                container(
                    button(text(label).size(11))
                        .width(Length::Fill)
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::GearEquipIndex(idx))
                        .style(move |_, status| tc.button_tab_style(is_eq, status)),
                )
                .id(Id::from(format!("gear-item-{idx}"))),
            );
        }

        let mut tint_row = row![text("Tint:").size(11).color(tokens.muted_foreground)]
            .spacing(5)
            .align_y(Alignment::Center);
        for (idx, (tname, _rgba)) in GEAR_TINT_PALETTE.iter().enumerate() {
            let tc = tokens.clone();
            tint_row = tint_row.push(
                container(
                    button(text(*tname).size(10))
                        .padding([4, 7])
                        .on_press(StudioOverlayMsg::GearSetTint(idx))
                        .style(move |_, status| tc.button_secondary_style(status)),
                )
                .id(Id::from(format!("gear-tint-{idx}"))),
            );
        }

        let eq_summary = self
            .char_studio
            .equipped_for_selected()
            .map(|it| format!("{} [{:?}]", it.item.name, it.quality))
            .unwrap_or_else(|| "Empty slot".to_string());

        let left_col = column![
            canvas::Canvas::new(PaperDollPreviewCanvas::from_state(&self.char_studio))
                .width(Length::Fixed(185.0))
                .height(Length::Fixed(185.0)),
            text(eq_summary).size(11).color(tokens.muted_foreground),
            row![
                container(
                    button(text("ATK-").size(10))
                        .padding([4, 6])
                        .on_press(StudioOverlayMsg::GearAdjustStat("atk", -2))
                        .style(move |_, status| wd_ad.button_secondary_style(status)),
                )
                .id(Id::from("gear-atk-dec")),
                container(
                    button(text("ATK+").size(10))
                        .padding([4, 6])
                        .on_press(StudioOverlayMsg::GearAdjustStat("atk", 2))
                        .style(move |_, status| wd_ai.button_secondary_style(status)),
                )
                .id(Id::from("gear-atk-inc")),
                container(
                    button(text("DEF-").size(10))
                        .padding([4, 6])
                        .on_press(StudioOverlayMsg::GearAdjustStat("def", -2))
                        .style(move |_, status| wd_dd.button_secondary_style(status)),
                )
                .id(Id::from("gear-def-dec")),
                container(
                    button(text("DEF+").size(10))
                        .padding([4, 6])
                        .on_press(StudioOverlayMsg::GearAdjustStat("def", 2))
                        .style(move |_, status| wd_di.button_secondary_style(status)),
                )
                .id(Id::from("gear-def-inc")),
                container(
                    button(text("Tier").size(10))
                        .padding([4, 6])
                        .on_press(StudioOverlayMsg::GearCycleQuality)
                        .style(move |_, status| wd_q.button_secondary_style(status)),
                )
                .id(Id::from("gear-quality-next")),
            ]
            .spacing(4),
        ]
        .spacing(6);

        let right_col = column![
            items_col,
            tint_row,
            row![
                container(
                    text_input(
                        "Gear prompt (e.g. Frost Knight Helm)",
                        &self.char_studio.gear_prompt,
                    )
                    .on_input(StudioOverlayMsg::GearPromptChanged)
                    .padding([5, 8])
                    .size(12)
                    .width(Length::Fill),
                )
                .width(Length::Fill)
                .id(Id::from("gear-gen-prompt")),
                container(
                    button(text("Generate").size(11))
                        .padding([5, 10])
                        .on_press(StudioOverlayMsg::GearGenerate)
                        .style(move |_, status| wd_gen.button_primary_style(status)),
                )
                .id(Id::from("gear-generate")),
                container(
                    button(text("Save & Apply").size(11))
                        .padding([5, 10])
                        .on_press(StudioOverlayMsg::SaveWardrobeStudio)
                        .style(move |_, status| wd_sv.button_secondary_style(status)),
                )
                .id(Id::from("gear-save")),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(8)
        .width(Length::Fill);

        let modal_col = column![
            row![
                panel_heading(Icon::Layers, "Wardrobe & Gear Studio", tokens),
                container(text(stats_line).size(11).color(tokens.muted_foreground)).padding([0, 8]),
                container(text("")).width(Length::Fill),
                container(
                    button(text("Foundry").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::OpenCharFoundry)
                        .style(move |_, status| wd_fd.button_secondary_style(status)),
                )
                .id(Id::from("wardrobe-to-foundry")),
                container(
                    button(text("Close").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CloseWardrobeStudio)
                        .style(move |_, status| wd_cls.button_secondary_style(status)),
                )
                .id(Id::from("close-wardrobe-studio")),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![
                slot_btn(GearSlot::Head, "gear-slot-head"),
                slot_btn(GearSlot::Armor, "gear-slot-armor"),
                slot_btn(GearSlot::Cape, "gear-slot-cape"),
                slot_btn(GearSlot::MainHand, "gear-slot-mainhand"),
                slot_btn(GearSlot::OffHand, "gear-slot-offhand"),
                container(text("")).width(Length::Fill),
                container(
                    button(text("Unequip").size(11))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::GearUnequipSlot)
                        .style(move |_, status| wd_un.button_secondary_style(status)),
                )
                .id(Id::from("gear-unequip-slot")),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
            row![left_col, right_col].spacing(14),
            text(&self.char_studio.status)
                .size(11)
                .color(tokens.muted_foreground),
        ]
        .spacing(8);

        container(
            container(modal_col)
                .padding(16)
                .width(Length::Fixed(700.0))
                .style(move |_| wd_pop.surface_popover()),
        )
        .id(Id::from("wardrobe-studio-modal"))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .into()
    }

    pub(super) fn rig_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let rg_pop = tokens.clone();
        let rg_cls = tokens.clone();
        let rg_sv = tokens.clone();
        let rg_rotd = tokens.clone();
        let rg_roti = tokens.clone();
        let rg_lend = tokens.clone();
        let rg_leni = tokens.clone();
        let rg_pw = tokens.clone();
        let rg_rst = tokens.clone();
        let rg_hm = tokens.clone();
        let rg_ik_l = tokens.clone();
        let rg_ik_r = tokens.clone();
        let rg_ik_u = tokens.clone();
        let rg_ik_d = tokens.clone();
        let rg_ik_s = tokens.clone();
        let rg_rk = tokens.clone();
        let rg_pl = tokens.clone();
        let rg_st = tokens.clone();
        let rg_bk = tokens.clone();

        let header_info = format!(
            "Bones: {} | {} | 2D err {:.2} | 3D err {:.3} | Keys {}",
            self.rig_studio.doc.skeleton.bones.len(),
            self.rig_studio.doc.ik_solver.label(),
            self.rig_studio.last_ik_err_2d,
            self.rig_studio.last_ik_err_3d,
            self.rig_studio.doc.keyframes.len()
        );

        let mut bone_list = column![text("Hierarchy").size(11).color(tokens.muted_foreground)]
            .spacing(3)
            .width(Length::Fixed(165.0));
        for (idx, bone) in self.rig_studio.doc.skeleton.bones.iter().enumerate() {
            let depth = self.rig_studio.doc.bone_depth(idx);
            let indent = "  ".repeat(depth);
            let act = self.rig_studio.selected_bone == idx;
            let tc = tokens.clone();
            bone_list = bone_list.push(
                container(
                    button(text(format!("{indent}{}", bone.name)).size(10))
                        .width(Length::Fill)
                        .padding([3, 6])
                        .on_press(StudioOverlayMsg::RigSelectBone(idx))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(format!("rig-bone-{idx}"))),
            );
        }

        let tool_btn = |tool: RigTool, label: &'static str, id_name: &'static str| {
            let act = self.rig_studio.tool == tool;
            let tc = tokens.clone();
            container(
                button(text(label).size(10))
                    .padding([4, 8])
                    .on_press(StudioOverlayMsg::RigSetTool(tool))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(id_name))
        };
        let solver_btn = |solver: RigIkSolver, label: &'static str, id_name: &'static str| {
            let act = self.rig_studio.doc.ik_solver == solver;
            let tc = tokens.clone();
            container(
                button(text(label).size(10))
                    .padding([4, 8])
                    .on_press(StudioOverlayMsg::RigSetSolver(solver))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(id_name))
        };
        let chain_btn = |key: &'static str, label: &'static str, id_name: &'static str| {
            let tc = tokens.clone();
            container(
                button(text(label).size(10))
                    .padding([4, 7])
                    .on_press(StudioOverlayMsg::RigSetChain(key))
                    .style(move |_, status| tc.button_secondary_style(status)),
            )
            .id(Id::from(id_name))
        };

        let center_col = column![
            row![
                tool_btn(RigTool::Pose, "Pose", "rig-tool-pose"),
                tool_btn(RigTool::WeightPaint, "Weights", "rig-tool-weight"),
                tool_btn(RigTool::IkTarget, "IK Drag", "rig-tool-ik"),
                container(
                    button(
                        text(if self.rig_studio.show_weights {
                            "Heatmap: ON"
                        } else {
                            "Heatmap"
                        })
                        .size(10)
                    )
                    .padding([4, 8])
                    .on_press(StudioOverlayMsg::RigToggleWeights)
                    .style(move |_, status| {
                        rg_hm.button_tab_style(self.rig_studio.show_weights, status)
                    }),
                )
                .id(Id::from("rig-toggle-weights")),
            ]
            .spacing(5),
            canvas::Canvas::new(RigEditorCanvas::from_state(&self.rig_studio))
                .width(Length::Fill)
                .height(Length::Fixed(230.0)),
            row![
                container(
                    button(text("Rot-").size(10))
                        .padding([4, 7])
                        .on_press(StudioOverlayMsg::RigRotateBone(-0.22))
                        .style(move |_, status| rg_rotd.button_secondary_style(status)),
                )
                .id(Id::from("rig-rot-dec")),
                container(
                    button(text("Rot+").size(10))
                        .padding([4, 7])
                        .on_press(StudioOverlayMsg::RigRotateBone(0.22))
                        .style(move |_, status| rg_roti.button_secondary_style(status)),
                )
                .id(Id::from("rig-rot-inc")),
                container(
                    button(text("Len-").size(10))
                        .padding([4, 7])
                        .on_press(StudioOverlayMsg::RigResizeBone(-1.5))
                        .style(move |_, status| rg_lend.button_secondary_style(status)),
                )
                .id(Id::from("rig-len-dec")),
                container(
                    button(text("Len+").size(10))
                        .padding([4, 7])
                        .on_press(StudioOverlayMsg::RigResizeBone(1.5))
                        .style(move |_, status| rg_leni.button_secondary_style(status)),
                )
                .id(Id::from("rig-len-inc")),
                container(
                    button(text("Paint Wt").size(10))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::RigPaintWeightCenter)
                        .style(move |_, status| rg_pw.button_secondary_style(status)),
                )
                .id(Id::from("rig-paint-weight")),
                container(
                    button(text("Reset").size(10))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::RigResetPose)
                        .style(move |_, status| rg_rst.button_secondary_style(status)),
                )
                .id(Id::from("rig-reset-pose")),
            ]
            .spacing(4),
            row![
                text("IK:").size(11).color(tokens.muted_foreground),
                solver_btn(RigIkSolver::TwoBone, "TwoBone", "rig-ik-twobone"),
                solver_btn(RigIkSolver::Fabrik, "FABRIK", "rig-ik-fabrik"),
                solver_btn(RigIkSolver::Ccd, "CCD", "rig-ik-ccd"),
                chain_btn("arm_r", "Arm R", "rig-chain-arm-r"),
                chain_btn("arm_l", "Arm L", "rig-chain-arm-l"),
                chain_btn("spine_arm", "Spine+Arm", "rig-chain-spine-arm"),
                chain_btn("leg_r", "Leg R", "rig-chain-leg-r"),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
            row![
                container(
                    button(text("IK L").size(10))
                        .padding([4, 6])
                        .on_press(StudioOverlayMsg::RigNudgeIk(-3.0, 0.0))
                        .style(move |_, status| rg_ik_l.button_secondary_style(status)),
                )
                .id(Id::from("rig-ik-left")),
                container(
                    button(text("IK R").size(10))
                        .padding([4, 6])
                        .on_press(StudioOverlayMsg::RigNudgeIk(3.0, 0.0))
                        .style(move |_, status| rg_ik_r.button_secondary_style(status)),
                )
                .id(Id::from("rig-ik-right")),
                container(
                    button(text("IK Up").size(10))
                        .padding([4, 6])
                        .on_press(StudioOverlayMsg::RigNudgeIk(0.0, 3.0))
                        .style(move |_, status| rg_ik_u.button_secondary_style(status)),
                )
                .id(Id::from("rig-ik-up")),
                container(
                    button(text("IK Dn").size(10))
                        .padding([4, 6])
                        .on_press(StudioOverlayMsg::RigNudgeIk(0.0, -3.0))
                        .style(move |_, status| rg_ik_d.button_secondary_style(status)),
                )
                .id(Id::from("rig-ik-down")),
                container(
                    button(text("Solve IK").size(10))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::RigSolveIk)
                        .style(move |_, status| rg_ik_s.button_primary_style(status)),
                )
                .id(Id::from("rig-solve-ik")),
                container(
                    button(text("Record Key").size(10))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::RigRecordKeyframe)
                        .style(move |_, status| rg_rk.button_secondary_style(status)),
                )
                .id(Id::from("rig-record-key")),
                container(
                    button(
                        text(if self.rig_studio.playing_clip {
                            "Pause"
                        } else {
                            "Play"
                        })
                        .size(10)
                    )
                    .padding([4, 8])
                    .on_press(StudioOverlayMsg::RigTogglePlay)
                    .style(move |_, status| {
                        rg_pl.button_tab_style(self.rig_studio.playing_clip, status)
                    }),
                )
                .id(Id::from("rig-play-toggle")),
                container(
                    button(text("Step").size(10))
                        .padding([4, 6])
                        .on_press(StudioOverlayMsg::RigStepClip)
                        .style(move |_, status| rg_st.button_secondary_style(status)),
                )
                .id(Id::from("rig-step-clip")),
                container(
                    button(text("Bake Anim").size(10))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::RigBakeToAnim)
                        .style(move |_, status| rg_bk.button_primary_style(status)),
                )
                .id(Id::from("rig-bake-anim")),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        ]
        .spacing(6)
        .width(Length::Fill);

        let modal_col = column![
            row![
                panel_heading(Icon::Move, "Rig & Skinning Studio", tokens),
                container(text(header_info).size(11).color(tokens.muted_foreground))
                    .padding([0, 8]),
                container(text("")).width(Length::Fill),
                container(
                    button(text("Save & Apply").size(11))
                        .padding([4, 10])
                        .on_press(StudioOverlayMsg::SaveRigStudio)
                        .style(move |_, status| rg_sv.button_primary_style(status)),
                )
                .id(Id::from("rig-save")),
                container(
                    button(text("Close").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CloseRigStudio)
                        .style(move |_, status| rg_cls.button_secondary_style(status)),
                )
                .id(Id::from("close-rig-studio")),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![bone_list, center_col].spacing(12),
            text(&self.rig_studio.status)
                .size(11)
                .color(tokens.muted_foreground),
        ]
        .spacing(8);

        container(
            container(modal_col)
                .padding(16)
                .width(Length::Fixed(760.0))
                .style(move |_| rg_pop.surface_popover()),
        )
        .id(Id::from("rig-studio-modal"))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .into()
    }
}
