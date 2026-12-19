//! 2D tiles and animations.

use super::*;
use iced::widget::column;

impl StudioOverlayUi {
    pub(super) fn tileset_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let tt_cls = tokens.clone();
        let tt_sv = tokens.clone();
        let tt_sol = tokens.clone();
        let tt_pop = tokens.clone();
        let size_btn = |px: u32, label: &'static str, id_name: &'static str| {
            let act = self.tilemap.tile_px == px;
            let tc = tokens.clone();
            container(
                button(text(label).size(11))
                    .padding([4, 9])
                    .on_press(StudioOverlayMsg::SetTileGridSize(px))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(id_name))
        };
        let mode_btn = |mode: AutoTileMode, label: &'static str, id_name: &'static str| {
            let act = self.tilemap.autotile_mode == mode;
            let tc = tokens.clone();
            container(
                button(text(label).size(11))
                    .padding([4, 9])
                    .on_press(StudioOverlayMsg::SetAutoTileMode(mode))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(id_name))
        };
        let phys_btn = |pm: MotionMode2d, label: &'static str, id_name: &'static str| {
            let act = self.tilemap.motion_mode == pm;
            let tc = tokens.clone();
            container(
                button(text(label).size(11))
                    .padding([4, 9])
                    .on_press(StudioOverlayMsg::SetMotionMode2d(pm))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(id_name))
        };
        let tile_btn = |tid: u32, label: &'static str, id_name: &'static str| {
            let act = self.tilemap.selected_tile_id == tid;
            let tc = tokens.clone();
            container(
                button(text(label).size(11))
                    .padding([4, 8])
                    .on_press(StudioOverlayMsg::SelectTileId(tid))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(id_name))
        };
        let is_solid = self.tilemap.selected_tile_solid();
        let modal_col = column![
            row![
                panel_heading(Icon::Layers, "TileSet Studio", tokens),
                container(text("")).width(Length::Fill),
                container(
                    button(text("Close").size(12))
                        .padding([5, 10])
                        .on_press(StudioOverlayMsg::CloseTileSetStudio)
                        .style(move |_, status| tt_cls.button_secondary_style(status)),
                )
                .id(Id::from("tileset-close-btn")),
            ]
            .align_y(Alignment::Center),
            row![
                text("Grid px:")
                    .size(12)
                    .color(tokens.muted_foreground)
                    .width(86),
                size_btn(16, "16px", "tileset-size-16"),
                size_btn(32, "32px", "tileset-size-32"),
                size_btn(64, "64px", "tileset-size-64"),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![
                text("AutoTile:")
                    .size(12)
                    .color(tokens.muted_foreground)
                    .width(86),
                mode_btn(
                    AutoTileMode::Cardinal4,
                    "Cardinal4",
                    "tileset-mode-cardinal4"
                ),
                mode_btn(AutoTileMode::Blob47, "Blob47", "tileset-mode-blob47"),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![
                text("Physics:")
                    .size(12)
                    .color(tokens.muted_foreground)
                    .width(86),
                phys_btn(
                    MotionMode2d::Floating,
                    "TopDown",
                    "tileset-physics-floating"
                ),
                phys_btn(
                    MotionMode2d::Grounded,
                    "Platformer",
                    "tileset-physics-grounded"
                ),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![
                text("Tile:")
                    .size(12)
                    .color(tokens.muted_foreground)
                    .width(86),
                tile_btn(1, "#1 Grass", "tileset-tile-1"),
                tile_btn(2, "#2 Floor", "tileset-tile-2"),
                tile_btn(3, "#3 Water", "tileset-tile-3"),
                tile_btn(4, "#4 Wall", "tileset-tile-4"),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![
                container(
                    button(text(if is_solid { "Solid: ON" } else { "Solid: OFF" }).size(12))
                        .padding([6, 12])
                        .on_press(StudioOverlayMsg::ToggleSelectedTileSolid)
                        .style(move |_, status| tt_sol.button_tab_style(is_solid, status)),
                )
                .id(Id::from("tileset-toggle-solid")),
                container(
                    button(text("Save TileSet").size(12))
                        .padding([6, 14])
                        .on_press(StudioOverlayMsg::SaveTileSet)
                        .style(move |_, status| tt_sv.button_primary_style(status)),
                )
                .id(Id::from("tileset-save-btn")),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(if self.tilemap.status.is_empty() {
                "Configure grid size, AutoTile mode, and solid tile colliders."
            } else {
                self.tilemap.status.as_str()
            })
            .size(11)
            .color(tokens.muted_foreground),
        ]
        .spacing(10);

        container(
            container(modal_col)
                .padding(18)
                .width(Length::Fixed(500.0))
                .style(move |_| tt_pop.surface_popover()),
        )
        .id(Id::from("tileset-studio-modal"))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .into()
    }

    pub(super) fn animation_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let am_input = tokens.clone();
        let am_play = tokens.clone();
        let am_prev = tokens.clone();
        let am_next = tokens.clone();
        let am_on = tokens.clone();
        let am_gen = tokens.clone();
        let am_sv = tokens.clone();
        let am_pop = tokens.clone();

        let spd_btn = |spd: f32, label: &'static str, id_name: &'static str| {
            let act = (self.anim_studio.speed - spd).abs() < 0.05;
            let tc = tokens.clone();
            container(
                button(text(label).size(13))
                    .padding([6, 10])
                    .on_press(StudioOverlayMsg::AnimSetSpeed(spd))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(id_name))
        };
        let grid_btn = |cols: u32, rows: u32, label: &'static str, id_name: &'static str| {
            let act = self.anim_studio.grid_cols == cols && self.anim_studio.grid_rows == rows;
            let tc = tokens.clone();
            container(
                button(text(label).size(13))
                    .padding([6, 10])
                    .on_press(StudioOverlayMsg::AnimSetSliceGrid(cols, rows))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(id_name))
        };
        let fc_btn = |n: usize, label: &'static str, id_name: &'static str| {
            let act = self.anim_studio.ai_frame_count == n;
            let tc = tokens.clone();
            container(
                button(text(label).size(13))
                    .padding([6, 10])
                    .on_press(StudioOverlayMsg::AnimSetAiFrames(n))
                    .style(move |_, status| tc.button_tab_style(act, status)),
            )
            .id(Id::from(id_name))
        };

        let clip_keys = self.anim_studio.doc.clip_keys();
        let mut clip_row = row![text("Clips").size(13).color(tokens.muted_foreground)]
            .spacing(6)
            .align_y(Alignment::Center);
        for (idx, k) in clip_keys.iter().enumerate() {
            let act = *k == self.anim_studio.selected_clip;
            let tc = tokens.clone();
            let id_str = format!("anim-clip-{idx}");
            clip_row = clip_row.push(
                container(
                    button(text(k.clone()).size(13))
                        .padding([6, 10])
                        .on_press(StudioOverlayMsg::AnimSelectClip(idx))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(id_str)),
            );
        }

        let cur_sample = self.anim_studio.current_sample();
        let frame_info = match cur_sample {
            Some(s) => format!(
                "{} · Frame {}{}",
                self.anim_studio.selected_clip,
                s.frame_index + 1,
                if s.flip_x { " (MirrorX)" } else { "" }
            ),
            None => self.anim_studio.selected_clip.clone(),
        };

        let control = |label: &'static str| text(label).size(13).font(SEMIBOLD);
        let stage = container(
            canvas::Canvas::new(AnimPreviewCanvas::from_state(&self.anim_studio))
                .width(Length::Fill)
                .height(272),
        )
        .width(Length::Fill)
        .padding(4)
        .style({
            let t = tokens.clone();
            move |_| t.surface_code_frame()
        });
        let narrow = self.logical_size[0] < 724.;
        let settings = column![
            row![
                control("Slice"),
                Space::new().width(Length::Fill),
                grid_btn(4, 2, "4 × 2", "anim-slice-4x2"),
                grid_btn(6, 1, "6 × 1", "anim-slice-6x1")
            ]
            .spacing(7)
            .align_y(Alignment::Center),
            row![
                control("Speed"),
                Space::new().width(Length::Fill),
                spd_btn(0.5, "0.5×", "anim-speed-05"),
                spd_btn(1.0, "1×", "anim-speed-10"),
                spd_btn(2.0, "2×", "anim-speed-20")
            ]
            .spacing(7)
            .align_y(Alignment::Center),
            row![
                control("Onion skin"),
                Space::new().width(Length::Fill),
                container(
                    button(
                        text(if self.anim_studio.onion_skin {
                            "On"
                        } else {
                            "Off"
                        })
                        .size(13)
                    )
                    .padding([6, 14])
                    .on_press(StudioOverlayMsg::AnimToggleOnion)
                    .style(move |_, s| am_on.button_tab_style(self.anim_studio.onion_skin, s))
                )
                .id(Id::from("anim-onion-toggle"))
            ]
            .align_y(Alignment::Center),
            row![
                container(
                    button(
                        text(if self.anim_studio.playing {
                            "Pause"
                        } else {
                            "Play"
                        })
                        .size(13)
                    )
                    .padding([7, 16])
                    .on_press(StudioOverlayMsg::AnimTogglePlay)
                    .style(move |_, s| am_play.button_primary_style(s))
                )
                .id(Id::from("anim-play-toggle")),
                container(
                    button(text("Previous").size(13))
                        .padding([7, 12])
                        .on_press(StudioOverlayMsg::AnimPrevFrame)
                        .style(move |_, s| am_prev.button_secondary_style(s))
                )
                .id(Id::from("anim-prev-frame")),
                container(
                    button(text("Next").size(13))
                        .padding([7, 12])
                        .on_press(StudioOverlayMsg::AnimNextFrame)
                        .style(move |_, s| am_next.button_secondary_style(s))
                )
                .id(Id::from("anim-next-frame"))
            ]
            .spacing(8),
            row![
                control("Frames"),
                Space::new().width(Length::Fill),
                fc_btn(4, "4", "anim-frames-4"),
                fc_btn(6, "6", "anim-frames-6"),
                fc_btn(8, "8", "anim-frames-8")
            ]
            .spacing(7)
            .align_y(Alignment::Center),
            row![
                container(
                    text_input("Describe a motion...", &self.anim_studio.ai_prompt)
                        .on_input(StudioOverlayMsg::AnimAiPromptChanged)
                        .padding([8, 10])
                        .size(13)
                        .style(move |_, s| am_input.text_input_style(s))
                )
                .width(Length::Fill)
                .id(Id::from("anim-ai-prompt")),
                container(
                    button(text("Generate").size(13))
                        .padding([8, 12])
                        .on_press(StudioOverlayMsg::AnimGenerateAiKeyframes)
                        .style(move |_, s| am_gen.button_primary_style(s))
                )
                .id(Id::from("anim-ai-generate")),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ]
        .spacing(15)
        .width(if narrow {
            Length::Fill
        } else {
            Length::Fixed(310.)
        });
        let body: SurfaceElement<'_, StudioOverlayMsg> = if narrow {
            column![stage, settings].spacing(14).into()
        } else {
            row![stage, settings]
                .spacing(22)
                .align_y(Alignment::Center)
                .into()
        };
        let mut modal_col = column![
            row![
                panel_heading(Icon::Play, "Sprite Animation", tokens),
                Space::new().width(Length::Fill),
                text(frame_info).size(12).color(tokens.muted_foreground),
                dismiss(tokens, "anim-close-btn", StudioOverlayMsg::CloseAnimStudio)
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            body,
            clip_row.wrap(),
            container(
                button(
                    text("Save")
                        .size(14)
                        .font(SEMIBOLD)
                        .center()
                        .width(Length::Fill)
                )
                .width(Length::Fill)
                .padding(10)
                .on_press(StudioOverlayMsg::SaveAnimDoc)
                .style(move |_, s| am_sv.button_primary_style(s))
            )
            .width(Length::Fill)
            .id(Id::from("anim-save-btn")),
        ]
        .spacing(16);
        if !self.anim_studio.status.is_empty() {
            modal_col = modal_col.push(
                text(&self.anim_studio.status)
                    .size(13)
                    .color(tokens.muted_foreground),
            );
        }

        container(
            container(scrollable(modal_col))
                .padding(20)
                .width(Length::Fixed(824.0))
                .style(move |_| am_pop.surface_popover()),
        )
        .id(Id::from("anim-studio-modal"))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .into()
    }

    pub(super) fn paint_panel(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let tool_btn = |t: TileTool, label: &'static str, id_name: &'static str| {
            let act = self.tilemap.tool == t;
            let tb = tokens.clone();
            container(
                button(text(label).size(11))
                    .padding([4, 8])
                    .on_press(StudioOverlayMsg::SetTileTool(t))
                    .style(move |_, status| tb.button_tab_style(act, status)),
            )
            .id(Id::from(id_name))
        };
        let terr_btn = |tid: u8, layer: usize, label: &'static str, id_name: &'static str| {
            let act = self.tilemap.selected_terrain == tid && self.tilemap.selected_layer == layer;
            let tb = tokens.clone();
            container(
                button(text(label).size(11))
                    .padding([4, 8])
                    .on_press(StudioOverlayMsg::SelectTileTerrain(tid))
                    .style(move |_, status| tb.button_tab_style(act, status)),
            )
            .id(Id::from(id_name))
        };
        let tu = tokens.clone();
        let ts = tokens.clone();
        let td = tokens.clone();
        let tbar = tokens.clone();
        let bar = container(
            row![
                tool_btn(TileTool::Brush, "Brush", "tilemap-tool-brush"),
                tool_btn(TileTool::AutoTile, "AutoTile", "tilemap-tool-autotile"),
                tool_btn(TileTool::Erase, "Erase", "tilemap-tool-erase"),
                tool_btn(TileTool::Eyedrop, "Pick", "tilemap-tool-eyedrop"),
                terr_btn(1, 0, "Ground", "tilemap-terrain-ground"),
                terr_btn(2, 1, "Wall", "tilemap-terrain-wall"),
                container(
                    button(text("Undo").size(11))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::TileMapUndo)
                        .style(move |_, status| tu.button_secondary_style(status)),
                )
                .id(Id::from("tilemap-undo-btn")),
                container(
                    button(text("Save").size(11))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::SaveTileMap)
                        .style(move |_, status| ts.button_primary_style(status)),
                )
                .id(Id::from("tilemap-save-btn")),
                container(
                    button(text("Done").size(11))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::CloseTileMapPaint)
                        .style(move |_, status| td.button_secondary_style(status)),
                )
                .id(Id::from("tilemap-paint-close")),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .id(Id::from("tilemap-brush-bar"))
        .padding([6, 10])
        .style(move |_| tbar.surface_toolbar());

        container(bar)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Top)
            .into()
    }
}
