//! Gameplay, effects and input settings.

use super::*;
use iced::widget::column;

impl StudioOverlayUi {
    pub(super) fn effects_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let fx_pop = tokens.clone();
        let fx_sv = tokens.clone();
        let fx_cls = tokens.clone();
        let fx_amb = tokens.clone();
        let fx_auto = tokens.clone();
        let fx_add = tokens.clone();
        let fx_clr = tokens.clone();
        let fx_step = tokens.clone();

        let mut preset_row_1 = row![].spacing(6);
        let mut preset_row_2 = row![].spacing(6);
        for (i, preset) in Fx2dPresetKind::all().iter().copied().enumerate() {
            let act = self.fx_studio.fx_doc.preset == preset;
            let tb = tokens.clone();
            let id_str = match preset {
                Fx2dPresetKind::Fireflies => "fx-preset-fireflies",
                Fx2dPresetKind::Rain => "fx-preset-rain",
                Fx2dPresetKind::Snow => "fx-preset-snow",
                Fx2dPresetKind::Petals => "fx-preset-petals",
                Fx2dPresetKind::SoilBurst => "fx-preset-soil",
                Fx2dPresetKind::WaterSplash => "fx-preset-water",
                Fx2dPresetKind::None => "fx-preset-none",
            };
            let btn = container(
                button(text(preset.label()).size(11))
                    .padding([5, 8])
                    .on_press(StudioOverlayMsg::FxSetPreset(preset))
                    .style(move |_, status| tb.button_tab_style(act, status)),
            )
            .id(Id::from(id_str));
            if i < 4 {
                preset_row_1 = preset_row_1.push(btn);
            } else {
                preset_row_2 = preset_row_2.push(btn);
            }
        }

        let mut tod_row = row![].spacing(6);
        for (lbl, tod, id_str) in [
            ("Midnight", 0.0f32, "fx-tod-midnight"),
            ("Dawn", 0.25, "fx-tod-dawn"),
            ("Noon", 0.50, "fx-tod-noon"),
            ("Dusk", 0.78, "fx-tod-dusk"),
        ] {
            let act = (self.fx_studio.fx_doc.time_of_day - tod).abs() < 0.08;
            let tb = tokens.clone();
            tod_row = tod_row.push(
                container(
                    button(text(lbl).size(11))
                        .padding([5, 8])
                        .on_press(StudioOverlayMsg::FxSetTimeOfDay(tod))
                        .style(move |_, status| tb.button_tab_style(act, status)),
                )
                .id(Id::from(id_str)),
            );
        }

        let amb_on = self.fx_studio.fx_doc.ambient_enabled;
        let auto_on = self.fx_studio.fx_doc.day_night_auto;
        let left_col = column![
            text("Particles Preset").size(12),
            preset_row_1,
            preset_row_2,
            text("Time of Day Lighting").size(12),
            tod_row,
            row![
                container(
                    button(
                        text(if amb_on {
                            "Ambient: ON"
                        } else {
                            "Ambient: OFF"
                        })
                        .size(11)
                    )
                    .padding([5, 9])
                    .on_press(StudioOverlayMsg::FxToggleAmbient)
                    .style(move |_, status| fx_amb.button_tab_style(amb_on, status)),
                )
                .id(Id::from("fx-toggle-ambient")),
                container(
                    button(
                        text(if auto_on {
                            "Cycle: AUTO"
                        } else {
                            "Cycle: MANUAL"
                        })
                        .size(11)
                    )
                    .padding([5, 9])
                    .on_press(StudioOverlayMsg::FxToggleDayNightAuto)
                    .style(move |_, status| fx_auto.button_tab_style(auto_on, status)),
                )
                .id(Id::from("fx-toggle-auto")),
            ]
            .spacing(6),
            text(format!(
                "Point Lights ({})",
                self.fx_studio.fx_doc.lights.len()
            ))
            .size(12),
            row![
                container(
                    button(text("+ Add Torch").size(11))
                        .padding([5, 9])
                        .on_press(StudioOverlayMsg::FxAddTorch)
                        .style(move |_, status| fx_add.button_secondary_style(status)),
                )
                .id(Id::from("fx-add-light")),
                container(
                    button(text("Reset Lights").size(11))
                        .padding([5, 9])
                        .on_press(StudioOverlayMsg::FxClearExtraLights)
                        .style(move |_, status| fx_clr.button_secondary_style(status)),
                )
                .id(Id::from("fx-clear-lights")),
                container(
                    button(text("Step FX").size(11))
                        .padding([5, 9])
                        .on_press(StudioOverlayMsg::FxStepPreview)
                        .style(move |_, status| fx_step.button_secondary_style(status)),
                )
                .id(Id::from("fx-step-preview")),
            ]
            .spacing(6),
        ]
        .spacing(8)
        .width(Length::Fixed(310.0));

        let preview_canvas = canvas::Canvas::new(FxPreviewCanvas {
            doc: self.fx_studio.fx_doc.clone(),
            emitter: self.fx_studio.emitter.clone(),
        })
        .width(Length::Fixed(370.0))
        .height(Length::Fixed(250.0));

        let modal_col = column![
            row![
                panel_heading(Icon::Spark, "FX & Lighting Studio", tokens),
                container(text("")).width(Length::Fill),
                container(
                    button(text("Save & Apply").size(11))
                        .padding([4, 10])
                        .on_press(StudioOverlayMsg::SaveFxStudio)
                        .style(move |_, status| fx_sv.button_primary_style(status)),
                )
                .id(Id::from("fx-save")),
                container(
                    button(text("Close").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CloseFxStudio)
                        .style(move |_, status| fx_cls.button_secondary_style(status)),
                )
                .id(Id::from("close-fx-studio")),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![left_col, preview_canvas].spacing(12),
            text(&self.fx_studio.status)
                .size(11)
                .color(tokens.muted_foreground),
        ]
        .spacing(8);

        container(
            container(modal_col)
                .padding(16)
                .width(Length::Fixed(730.0))
                .style(move |_| fx_pop.surface_popover()),
        )
        .id(Id::from("fx-studio-modal"))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .into()
    }

    pub(super) fn gameplay_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let gp_pop = tokens.clone();
        let gp_sv = tokens.clone();
        let gp_cls = tokens.clone();
        let atmo_btn = |preset: Atmosphere3dPreset, label: &'static str, id_name: &'static str| {
            let active = self.gameplay3d_studio.doc.atmosphere == preset;
            let tc = tokens.clone();
            container(
                button(text(label).size(11))
                    .padding([4, 10])
                    .on_press(StudioOverlayMsg::Gameplay3dSetAtmosphere(preset))
                    .style(move |_, status| tc.button_tab_style(active, status)),
            )
            .id(Id::from(id_name))
        };
        let t_add = tokens.clone();
        let t_rem = tokens.clone();
        let t_hp = tokens.clone();
        let t_spd = tokens.clone();
        let spd = self
            .gameplay3d_studio
            .doc
            .hazards
            .first()
            .map(|h| h.speed)
            .unwrap_or(0.0);
        let gp_col = column![
            row![
                panel_heading(Icon::Layers, "3D Gameplay & Atmosphere Studio", tokens),
                container(text("")).width(Length::Fill),
                container(
                    button(text("Save & Apply").size(11))
                        .padding([4, 10])
                        .on_press(StudioOverlayMsg::SaveGameplay3dStudio)
                        .style(move |_, status| gp_sv.button_primary_style(status)),
                )
                .id(Id::from("gp3d-save")),
                container(
                    button(text("Close").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CloseGameplay3dStudio)
                        .style(move |_, status| gp_cls.button_secondary_style(status)),
                )
                .id(Id::from("close-gameplay3d-studio")),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![
                text("Atmosphere:").size(12).color(tokens.muted_foreground),
                atmo_btn(Atmosphere3dPreset::Day, "Day", "gp3d-atmo-day"),
                atmo_btn(Atmosphere3dPreset::Dusk, "Dusk", "gp3d-atmo-dusk"),
                atmo_btn(Atmosphere3dPreset::Night, "Night", "gp3d-atmo-night"),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![text(format!(
                "Crystals: {}  |  Hazards: {} ({:.1} m/s)  |  Max HP: {}",
                self.gameplay3d_studio.doc.collectibles.len(),
                self.gameplay3d_studio.doc.hazards.len(),
                spd,
                self.gameplay3d_studio.doc.max_hp
            ))
            .size(12),],
            row![
                container(
                    button(text("+ Crystal").size(11))
                        .padding([4, 10])
                        .on_press(StudioOverlayMsg::Gameplay3dAddCrystal)
                        .style(move |_, status| t_add.button_secondary_style(status)),
                )
                .id(Id::from("gp3d-add-crystal")),
                container(
                    button(text("- Crystal").size(11))
                        .padding([4, 10])
                        .on_press(StudioOverlayMsg::Gameplay3dRemoveCrystal)
                        .style(move |_, status| t_rem.button_secondary_style(status)),
                )
                .id(Id::from("gp3d-remove-crystal")),
                container(
                    button(text("Cycle Max HP").size(11))
                        .padding([4, 10])
                        .on_press(StudioOverlayMsg::Gameplay3dCycleMaxHp)
                        .style(move |_, status| t_hp.button_secondary_style(status)),
                )
                .id(Id::from("gp3d-cycle-hp")),
                container(
                    button(text("Hazard +Speed").size(11))
                        .padding([4, 10])
                        .on_press(StudioOverlayMsg::Gameplay3dAdjustHazardSpeed(0.6))
                        .style(move |_, status| t_spd.button_secondary_style(status)),
                )
                .id(Id::from("gp3d-hazard-faster")),
            ]
            .spacing(6),
            text(&self.gameplay3d_studio.status)
                .size(11)
                .color(tokens.muted_foreground),
        ]
        .spacing(10);

        container(
            container(gp_col)
                .padding(16)
                .width(Length::Fixed(520.0))
                .style(move |_| gp_pop.surface_popover()),
        )
        .id(Id::from("gameplay3d-studio-modal"))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .into()
    }

    pub(super) fn input_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let in_pop = tokens.clone();
        let in_sv = tokens.clone();
        let in_cls = tokens.clone();
        let in_apply = tokens.clone();
        let in_mute = tokens.clone();
        let in_tj = tokens.clone();
        let in_ti = tokens.clone();
        let in_th = tokens.clone();
        let in_ti_box = tokens.clone();

        let mut action_list = column![].spacing(4);
        for (action, bind_str) in binding_summary_list(&self.fx_studio.input_doc)
            .into_iter()
            .take(8)
        {
            let is_sel = self.fx_studio.selected_action == action;
            let tb = tokens.clone();
            let id_str = format!("input-action-{action}");
            action_list = action_list.push(
                container(
                    button(
                        row![
                            text(action.clone()).size(11).width(Length::Fixed(120.0)),
                            text(bind_str).size(11),
                        ]
                        .spacing(8),
                    )
                    .padding([4, 8])
                    .width(Length::Fill)
                    .on_press(StudioOverlayMsg::InputSelectAction(action))
                    .style(move |_, status| tb.button_tab_style(is_sel, status)),
                )
                .id(Id::from(id_str)),
            );
        }

        let muted = self.fx_studio.audio_doc.master_muted;
        let right_col = column![
            text(format!(
                "Selected Action: {}",
                self.fx_studio.selected_action
            ))
            .size(12),
            row![
                container(
                    text_input("e.g. Space, KeyJ, KeyF", &self.fx_studio.rebind_key_input)
                        .id(Id::from("input-rebind-text"))
                        .on_input(StudioOverlayMsg::InputRebindTextChanged)
                        .padding([5, 8])
                        .size(12)
                        .style(move |_, status| in_ti_box.text_input_style(status)),
                )
                .width(Length::Fixed(170.0)),
                container(
                    button(text("Bind Key").size(11))
                        .padding([5, 10])
                        .on_press(StudioOverlayMsg::InputApplyRebind)
                        .style(move |_, status| in_apply.button_primary_style(status)),
                )
                .id(Id::from("input-apply-rebind")),
            ]
            .spacing(6),
            text("Audio Events & SFX").size(12),
            row![
                container(
                    button(
                        text(if muted {
                            "Audio: MUTED"
                        } else {
                            "Audio: ACTIVE"
                        })
                        .size(11)
                    )
                    .padding([5, 9])
                    .on_press(StudioOverlayMsg::AudioToggleMute)
                    .style(move |_, status| in_mute.button_tab_style(!muted, status)),
                )
                .id(Id::from("audio-toggle-mute")),
                container(
                    button(text("Test Jump").size(11))
                        .padding([5, 9])
                        .on_press(StudioOverlayMsg::AudioTestEvent("jump".to_string()))
                        .style(move |_, status| in_tj.button_secondary_style(status)),
                )
                .id(Id::from("audio-test-jump")),
                container(
                    button(text("Test Interact").size(11))
                        .padding([5, 9])
                        .on_press(StudioOverlayMsg::AudioTestEvent("interact".to_string()))
                        .style(move |_, status| in_ti.button_secondary_style(status)),
                )
                .id(Id::from("audio-test-interact")),
                container(
                    button(text("Test Hit").size(11))
                        .padding([5, 9])
                        .on_press(StudioOverlayMsg::AudioTestEvent("hit".to_string()))
                        .style(move |_, status| in_th.button_secondary_style(status)),
                )
                .id(Id::from("audio-test-hit")),
            ]
            .spacing(6),
        ]
        .spacing(8);

        let modal_col = column![
            row![
                panel_heading(Icon::Settings, "InputMap & Audio Studio", tokens),
                container(text("")).width(Length::Fill),
                container(
                    button(text("Save & Apply").size(11))
                        .padding([4, 10])
                        .on_press(StudioOverlayMsg::SaveInputAudioStudio)
                        .style(move |_, status| in_sv.button_primary_style(status)),
                )
                .id(Id::from("input-save")),
                container(
                    button(text("Close").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CloseInputMapStudio)
                        .style(move |_, status| in_cls.button_secondary_style(status)),
                )
                .id(Id::from("close-input-studio")),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![
                container(action_list).width(Length::Fixed(310.0)),
                right_col,
            ]
            .spacing(12),
            text(&self.fx_studio.status)
                .size(11)
                .color(tokens.muted_foreground),
        ]
        .spacing(8);

        container(
            container(modal_col)
                .padding(16)
                .width(Length::Fixed(700.0))
                .style(move |_| in_pop.surface_popover()),
        )
        .id(Id::from("inputmap-modal"))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .into()
    }
}
