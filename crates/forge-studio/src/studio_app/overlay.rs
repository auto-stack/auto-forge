//! Editor surface state, visible panel dispatch and input drafts.

use super::*;
use crate::icons::{icon, Icon};
use iced::widget::column;

const SEMIBOLD: iced::Font = iced::Font {
    weight: iced::font::Weight::Semibold,
    ..iced::Font::DEFAULT
};

const INSPECTOR_WIDTH: f32 = 330.0;

// Only the painted dialog is an interactive target. The surrounding scrim
// blocks the product, but should never be reported as part of a form.
fn dialog<'a>(
    tokens: &ResolvedThemeTokens,
    id: &'static str,
    width: f32,
    padding: u16,
    content: impl Into<SurfaceElement<'a, StudioOverlayMsg>>,
) -> SurfaceElement<'a, StudioOverlayMsg> {
    let theme = tokens.clone();
    container(scrollable(content).spacing(5))
        .id(Id::from(id))
        .padding(padding)
        .width(Length::Fixed(width))
        .style(move |_| theme.surface_popover())
        .into()
}

fn panel_heading(
    glyph: Icon,
    label: &'static str,
    tokens: &ResolvedThemeTokens,
) -> SurfaceElement<'static, StudioOverlayMsg> {
    row![
        icon(glyph, 19., tokens.primary),
        text(label).font(SEMIBOLD).size(17).color(tokens.foreground)
    ]
    .align_y(Alignment::Center)
    .spacing(9)
    .into()
}

fn dismiss(
    tokens: &ResolvedThemeTokens,
    id: &'static str,
    msg: StudioOverlayMsg,
) -> SurfaceElement<'static, StudioOverlayMsg> {
    let t = tokens.clone();
    container(
        button(icon(Icon::Close, 17., t.muted_foreground))
            .padding(6)
            .on_press(msg)
            .style(move |_, s| t.quiet_button(s)),
    )
    .id(Id::from(id))
    .into()
}

/// Commands emitted by clicking interactive Studio overlay controls.
#[derive(Clone, Debug)]
pub enum StudioOverlayMsg {
    ToggleCommands,
    ToggleAiBar,
    DismissToolkit,
    SetMode(InteractionMode),
    CycleThemeFamily,
    ToggleThemeMode,
    SelectThemeFamily(String),
    SelectThemeMode(String),
    SetTheme { family: String, mode: String },
    ToggleInspector,
    ToggleSettingsModal,
    CloseSettingsModal,
    AcceptPreview,
    ExportAc,
    ExportA2r,
    ConfirmReset,
    CancelReset,
    ReturnHome,
    Undo,
    Redo,
    InspectorDraftChanged(usize, String),
    ApplyInspectorField(usize),
    AiPromptChanged(String),
    SetAiScopeTier(ScopeTier),
    AskAi,
    CancelAi,
    AcceptAiProposal,
    RejectAiProposal,
    ConfirmScope,
    FallbackSingleScope,
    CancelScope,
    TriggerSlot(usize),
    UseSlotRecommendation(usize),
    DeferSlot(usize),
    AcceptSlotProposal(usize),
    ToggleWorkbench,
    SelectWorkbenchTab(WorkbenchTab),
    SelectWorkbenchFile(usize),
    SourceEditorChanged(String),
    SourceEditorAction(text_editor::Action),
    SourceEditorSave,
    SourceEditorRevert,
    JumpToDiagnostic(usize),
    AskAiFixDiagnostics,
    SelectHierarchyNode(usize),
    MemoryNewDraftChanged(String),
    AddMemoryEntry,
    MemoryEntryDraftChanged(usize, String),
    SaveMemoryEntry(usize),
    DeleteMemoryEntry(usize),
    RenameModuleChanged(String),
    RenameOldChanged(String),
    RenameNewChanged(String),
    PreviewCrossFileRename,
    ApplyCrossFileRename,
    AssetSourceChanged(String),
    BrowseAssetFile,
    AssetKindChanged(AssetKind),
    AssetRelPathChanged(String),
    AssetLicenseChanged(String),
    ImportAsset,
    UndoLastAsset,
    AuditionAsset(usize),
    InsertGlbAsset(usize),
    ToggleExportModal,
    CloseExportModal,
    ExportNameChanged(String),
    ExportDirChanged(String),
    BrowseExportDir,
    ExportBackendSelected(OutputBackend),
    BuildExportBundle,
    CancelExport,
    OpenExportDir,
    ToggleStudiosMenu,
    CloseStudiosMenu,
    OpenTileSetStudio,
    CloseTileSetStudio,
    ToggleTileMapPaint,
    CloseTileMapPaint,
    SetTileTool(TileTool),
    SelectTileId(u32),
    SelectTileTerrain(u8),
    SelectTileLayer(usize),
    SetTileGridSize(u32),
    SetAutoTileMode(AutoTileMode),
    SetMotionMode2d(MotionMode2d),
    ToggleSelectedTileSolid,
    TileMapUndo,
    TileMapRedo,
    SaveTileSet,
    SaveTileMap,
    OpenAnimStudio,
    CloseAnimStudio,
    AnimTogglePlay,
    AnimPrevFrame,
    AnimNextFrame,
    AnimToggleOnion,
    AnimSetSpeed(f32),
    AnimSetSliceGrid(u32, u32),
    AnimSelectClip(usize),
    AnimSetAiFrames(usize),
    AnimAiPromptChanged(String),
    AnimGenerateAiKeyframes,
    SaveAnimDoc,
    OpenCharFoundry,
    CloseCharFoundry,
    OpenWardrobeStudio,
    CloseWardrobeStudio,
    CharRandomize,
    CharStepSeed(i64),
    CharCycleFace,
    CharCycleHair,
    CharSetSkin(u8),
    CharSetHairColor(u8),
    CharSetEyeColor(u8),
    CharSetBodyBuild(u8),
    CharAdjustHeight(f32),
    CharCycleFacing,
    CharStepFrame,
    CharBatchNpcs,
    CharSelectChar(String),
    SaveCharStudio,
    GearSelectSlot(GearSlot),
    GearEquipIndex(usize),
    GearUnequipSlot,
    GearPromptChanged(String),
    GearGenerate,
    GearSetTint(usize),
    GearAdjustStat(&'static str, i32),
    GearCycleQuality,
    SaveWardrobeStudio,
    OpenRigStudio,
    CloseRigStudio,
    RigSelectBone(usize),
    RigSetTool(RigTool),
    RigToggleWeights,
    RigRotateBone(f32),
    RigResizeBone(f32),
    RigPaintWeightCenter,
    RigResetPose,
    RigSetSolver(RigIkSolver),
    RigSetChain(&'static str),
    RigNudgeIk(f32, f32),
    RigSolveIk,
    RigRecordKeyframe,
    RigTogglePlay,
    RigStepClip,
    RigBakeToAnim,
    SaveRigStudio,
    OpenFxStudio,
    CloseFxStudio,
    FxSetPreset(Fx2dPresetKind),
    FxSetTimeOfDay(f32),
    FxToggleAmbient,
    FxToggleDayNightAuto,
    FxAddTorch,
    FxClearExtraLights,
    FxStepPreview,
    SaveFxStudio,
    OpenInputMapStudio,
    CloseInputMapStudio,
    InputSelectAction(String),
    InputRebindTextChanged(String),
    InputApplyRebind,
    AudioToggleMute,
    AudioTestEvent(String),
    SaveInputAudioStudio,
    OpenGameplay3dStudio,
    CloseGameplay3dStudio,
    Gameplay3dAddCrystal,
    Gameplay3dRemoveCrystal,
    Gameplay3dSetAtmosphere(Atmosphere3dPreset),
    Gameplay3dCycleMaxHp,
    Gameplay3dAdjustHazardSpeed(f32),
    SaveGameplay3dStudio,
    TogglePlayDebug,
}

/// Cloneable wrapper holding Iced `text_editor::Content` synchronized with `workbench.editor_buffer`.
pub struct SourceEditorContent(pub text_editor::Content<iced_wgpu::Renderer>);

impl Default for SourceEditorContent {
    fn default() -> Self {
        Self(text_editor::Content::new())
    }
}

impl Clone for SourceEditorContent {
    fn clone(&self) -> Self {
        Self(text_editor::Content::with_text(&self.0.text()))
    }
}

impl std::fmt::Debug for SourceEditorContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SourceEditorContent")
            .field(&self.0.text().len())
            .finish()
    }
}

/// Transparent Studio creation HUD composited above the product surface in Create/Edit modes.
#[derive(Clone, Debug)]
pub struct StudioOverlayUi {
    pub command_open: bool,
    pub ai_open: bool,
    pub anchor: Option<[f32; 4]>,
    pub logical_size: [f32; 2],
    pub tool_kind: crate::toolkit::ToolKind,
    pub read_only: bool,
    pub mode: InteractionMode,
    pub theme_family: String,
    pub theme_mode: String,
    pub selected_summary: String,
    pub inspector_properties: Vec<(String, String)>,
    pub authoring: AuthoringUiState,
    pub workbench: WorkbenchUiState,
    pub source_editor: SourceEditorContent,
    pub export_modal: ExportModalState,
    pub export_status: String,
    pub surface_error: Option<String>,
    pub inspector_open: bool,
    pub settings_open: bool,
    pub studios_menu_open: bool,
    pub tilemap: TileMapEditorState,
    pub anim_studio: SpriteAnimStudioState,
    pub char_studio: CharacterStudioState,
    pub rig_studio: RigStudioState,
    pub fx_studio: FxInputStudioState,
    pub gameplay3d_studio: Gameplay3dStudioState,
    pub has_selection: bool,
    pub has_pending_preview: bool,
    pub is_view3d: bool,
    pub needs_reset_confirm: bool,
    pub return_home_requested: bool,
    pub(super) drafts_changed: bool,
    pub pending_msg: Option<StudioOverlayMsg>,
    pub pending_msgs: Vec<StudioOverlayMsg>,
}

impl Default for StudioOverlayUi {
    fn default() -> Self {
        Self {
            command_open: false,
            ai_open: false,
            anchor: None,
            logical_size: [1280., 720.],
            tool_kind: Default::default(),
            read_only: false,
            mode: InteractionMode::Create,
            theme_family: "stella".to_string(),
            theme_mode: "dark".to_string(),
            selected_summary: "No selection".to_string(),
            inspector_properties: Vec::new(),
            authoring: AuthoringUiState::default(),
            workbench: WorkbenchUiState::default(),
            source_editor: SourceEditorContent::default(),
            export_modal: ExportModalState::default(),
            export_status: String::new(),
            surface_error: None,
            inspector_open: false,
            settings_open: false,
            studios_menu_open: false,
            tilemap: TileMapEditorState::default(),
            anim_studio: SpriteAnimStudioState::default(),
            char_studio: CharacterStudioState::default(),
            rig_studio: RigStudioState::default(),
            fx_studio: FxInputStudioState::default(),
            gameplay3d_studio: Gameplay3dStudioState::default(),
            has_selection: false,
            has_pending_preview: false,
            is_view3d: false,
            needs_reset_confirm: false,
            return_home_requested: false,
            drafts_changed: false,
            pending_msg: None,
            pending_msgs: Vec::new(),
        }
    }
}

impl StudioOverlayUi {
    pub fn overlay_widget_ids() -> [&'static str; 8] {
        [
            "return-home",
            "mode-create",
            "mode-edit",
            "mode-play",
            "mode-pick",
            "accept-preview",
            "export-ac",
            "export-a2r",
        ]
    }

    pub fn sync_from_session(&mut self, session: &ForgeAppSession) {
        self.mode = session.dispatcher.mode;
        self.is_view3d = session.live.profile == ProjectProfileKind::View3d;
        self.selected_summary = session
            .selection
            .as_ref()
            .and_then(|s| s.instance_path.last().cloned())
            .unwrap_or_else(|| "No selection".to_string());
        self.inspector_properties = session
            .inspector
            .as_ref()
            .map(|ins| {
                ins.properties
                    .iter()
                    .map(|p| (p.label.clone(), p.value_text.clone()))
                    .collect()
            })
            .unwrap_or_default();
        self.needs_reset_confirm = session.pending_reset.is_some();
        self.has_selection = session.selection.is_some();
        self.has_pending_preview = session.candidate.is_some();
    }

    pub fn inspector_visible(&self) -> bool {
        self.mode != InteractionMode::Play
            && ((self.inspector_open && self.has_selection) || self.needs_reset_confirm)
    }
}

mod character_panels;
mod controls;
mod game_panels;
mod project_panels;
mod scene_panels;
mod workbench_panel;

impl StudioOverlayUi {
    fn command(
        &self,
        tokens: &ResolvedThemeTokens,
        glyph: Icon,
        label: &'static str,
        msg: StudioOverlayMsg,
        active: bool,
        id_name: &'static str,
    ) -> SurfaceElement<'static, StudioOverlayMsg> {
        let t = tokens.clone();
        let ink = if active {
            t.primary_foreground
        } else {
            t.foreground
        };
        let wide = self.logical_size[0] >= 1080.;
        let mut content = row![].align_y(Alignment::Center).spacing(6);
        if wide || self.logical_size[0] < 780. {
            content = content.push(icon(glyph, 16., ink));
        }
        if self.logical_size[0] >= 780. {
            content = content.push(text(label).size(13));
        }
        let control = container(
            button(content)
                .padding([7, if wide { 9 } else { 6 }])
                .on_press(msg)
                .style(move |_, status| {
                    if active {
                        t.button_primary_style(status)
                    } else {
                        t.quiet_button(status)
                    }
                }),
        )
        .id(Id::from(id_name));
        if self.logical_size[0] < 780. {
            iced::widget::tooltip(
                control,
                text(label).size(13),
                iced::widget::tooltip::Position::Bottom,
            )
            .into()
        } else {
            control.into()
        }
    }

    fn scope_button(
        &self,
        tokens: &ResolvedThemeTokens,
        tier: ScopeTier,
        label: &str,
        id_name: &'static str,
    ) -> SurfaceElement<'static, StudioOverlayMsg> {
        let active = self.authoring.ai_scope_tier == tier;
        let title = label.to_string();
        let t = tokens.clone();
        container(
            button(text(title).size(13))
                .padding([6, 12])
                .on_press(StudioOverlayMsg::SetAiScopeTier(tier))
                .style(move |_, status| t.button_tab_style(active, status)),
        )
        .id(Id::from(id_name))
        .into()
    }
}

impl StudioOverlayUi {
    fn panel_pair<'a>(
        &self,
        min_width: f32,
        left: impl Into<SurfaceElement<'a, StudioOverlayMsg>>,
        right: impl Into<SurfaceElement<'a, StudioOverlayMsg>>,
    ) -> SurfaceElement<'a, StudioOverlayMsg> {
        let (left, right) = (left.into(), right.into());
        if self.logical_size[0] < min_width {
            column![left, right].spacing(12).into()
        } else {
            row![left, right].spacing(12).into()
        }
    }

    // Match StudioRuntime::active_modal_id's priority. Keep underlying editor
    // state and drafts intact, but don't lay them out beside a modal.
    fn active_dialog(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> Option<SurfaceElement<'_, StudioOverlayMsg>> {
        Some(if let Some(modal) = &self.authoring.scope_modal {
            let tm1 = tokens.clone();
            let tm2 = tokens.clone();
            let tm3 = tokens.clone();
            let mut details = modal
                .preview
                .affected_keys
                .iter()
                .map(SourceKey::canonical)
                .collect::<Vec<_>>();
            details.extend(modal.preview.affected_files.iter().cloned());
            dialog(
                tokens,
                "studio-scope-modal",
                420.,
                14,
                column![
                    text("Scope Confirmation Required").size(15),
                    text(&modal.preview.description).size(12),
                    scrollable(
                        text(details.join("\n"))
                            .size(11)
                            .color(tokens.muted_foreground)
                    )
                    .height(Length::Fixed(88.0)),
                    text(
                        modal
                            .preview
                            .rule_summary
                            .as_deref()
                            .unwrap_or("Review impacted targets before running AI."),
                    )
                    .size(11),
                    row![
                        container(
                            button(text("Confirm Scope").size(12))
                                .on_press(StudioOverlayMsg::ConfirmScope)
                                .style(move |_, status| tm1.button_primary_style(status)),
                        )
                        .id(Id::from("scope-confirm-btn")),
                        container(
                            button(text("Fallback Single").size(12))
                                .on_press_maybe(
                                    modal
                                        .single_fallback_key
                                        .as_ref()
                                        .map(|_| StudioOverlayMsg::FallbackSingleScope)
                                )
                                .style(move |_, status| tm2.button_secondary_style(status)),
                        )
                        .id(Id::from("scope-fallback-single-btn")),
                        container(
                            button(text("Cancel").size(12))
                                .on_press(StudioOverlayMsg::CancelScope)
                                .style(move |_, status| tm3.button_secondary_style(status)),
                        )
                        .id(Id::from("scope-cancel-btn")),
                    ]
                    .spacing(6)
                    .wrap(),
                ]
                .spacing(8),
            )
        } else if self.needs_reset_confirm {
            self.inspector(tokens)
        } else if self.export_modal.open {
            self.export_panel(tokens)
        } else if self.settings_open {
            self.settings_panel(tokens)
        } else if self.tilemap.tileset_modal_open {
            self.tileset_panel(tokens)
        } else if self.anim_studio.modal_open {
            self.animation_panel(tokens)
        } else if self.char_studio.foundry_open {
            self.foundry_panel(tokens)
        } else if self.char_studio.wardrobe_open {
            self.wardrobe_panel(tokens)
        } else if self.rig_studio.modal_open {
            self.rig_panel(tokens)
        } else if self.fx_studio.fx_modal_open {
            self.effects_panel(tokens)
        } else if self.gameplay3d_studio.modal_open {
            self.gameplay_panel(tokens)
        } else if self.fx_studio.input_modal_open {
            self.input_panel(tokens)
        } else if self.studios_menu_open {
            self.studios_panel(tokens)
        } else {
            return None;
        })
    }
}

impl SurfaceUi for StudioOverlayUi {
    type Message = StudioOverlayMsg;

    fn view(&self) -> SurfaceElement<'_, Self::Message> {
        let tokens = ResolvedThemeTokens::studio(&self.theme_family, &self.theme_mode);
        if !self.visible() {
            return Space::new().width(Length::Fill).height(Length::Fill).into();
        }
        if self.compact_tools() {
            let strip =
                iced::widget::stack![self.selection_outline(&tokens), self.toolkit(&tokens)];
            return themer(Some(tokens.iced_theme()), strip).into();
        }
        let mut root = column![].width(Length::Fill).height(Length::Fill);
        if let Some(error) = self.surface_error.as_deref() {
            let t = tokens.clone();
            root = root.push(
                container(text(error).size(14).color(tokens.error))
                    .padding(10)
                    .width(Length::Fill)
                    .id(Id::from("studio-error"))
                    .style(move |_| t.surface_panel()),
            );
        }
        let dialog = self.active_dialog(&tokens);
        let dim = dialog.is_some();
        if let Some(panel) = dialog {
            root = root.push(container(panel).padding(10).center(Length::Fill));
        } else {
            if self.command_open || self.has_pending_preview {
                root = root.push(self.commands(&tokens));
            }
            let mut middle = row![]
                .spacing(10)
                .padding(10)
                .width(Length::Fill)
                .height(Length::Fill);
            if self.workbench.open {
                middle = middle.push(self.workbench_panel(&tokens));
            }
            let workspace: SurfaceElement<'_, Self::Message> = if self.tilemap.active_paint {
                self.paint_panel(&tokens)
            } else {
                Space::new().width(Length::Fill).into()
            };
            middle = middle.push(workspace);
            // At narrow widths the Files drawer temporarily takes the space
            // of Properties. Closing it or widening the window restores the draft.
            let room_for_both =
                self.logical_size[0] >= self.workbench_width() + INSPECTOR_WIDTH + 40.;
            if self.inspector_visible() && (!self.workbench.open || room_for_both) {
                middle = middle.push(self.inspector(&tokens));
            }
            root = root.push(middle);
            if self.ai_visible() {
                root = root.push(self.ai_bar(&tokens));
            }
        }
        let content: SurfaceElement<'_, Self::Message> = if self.has_selection && !self.panel_open()
        {
            iced::widget::stack![self.selection_outline(&tokens), root].into()
        } else {
            root.into()
        };
        let overlay = container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: dim
                    .then_some(Background::Color(Color::from_rgba(0.01, 0.01, 0.025, 0.43))),
                ..Default::default()
            });
        themer(Some(tokens.iced_theme()), overlay).into()
    }

    fn update(&mut self, message: Self::Message) {
        match message {
            StudioOverlayMsg::InspectorDraftChanged(idx, val) => {
                if let Some(f) = self.authoring.fields.get_mut(idx) {
                    f.draft = val;
                }
            }
            StudioOverlayMsg::AiPromptChanged(val) => {
                self.authoring.ai_prompt = val;
            }
            StudioOverlayMsg::SourceEditorChanged(val) => {
                self.workbench.set_editor_buffer(val.clone());
                self.source_editor.0 = text_editor::Content::with_text(&val);
            }
            StudioOverlayMsg::SourceEditorAction(action) => {
                let is_edit = action.is_edit();
                self.source_editor.0.perform(action);
                if is_edit {
                    self.workbench
                        .set_editor_buffer(self.source_editor.0.text());
                }
            }
            StudioOverlayMsg::MemoryNewDraftChanged(val) => {
                self.workbench.memory_new_draft = val;
            }
            StudioOverlayMsg::MemoryEntryDraftChanged(idx, val) => {
                if let Some(m) = self.workbench.memory_entries.get_mut(idx) {
                    m.draft = val;
                }
            }
            StudioOverlayMsg::RenameModuleChanged(val) => {
                self.workbench.rename_module = val;
            }
            StudioOverlayMsg::RenameOldChanged(val) => {
                self.workbench.rename_old = val;
            }
            StudioOverlayMsg::RenameNewChanged(val) => {
                self.workbench.rename_new = val;
            }
            StudioOverlayMsg::AssetSourceChanged(val) => {
                self.workbench.asset_source_path = val;
            }
            StudioOverlayMsg::AssetRelPathChanged(val) => {
                self.workbench.asset_rel_path = val;
            }
            StudioOverlayMsg::AssetLicenseChanged(val) => {
                self.workbench.asset_license = val;
            }
            StudioOverlayMsg::ExportNameChanged(val) => {
                self.export_modal.product_name = val;
            }
            StudioOverlayMsg::ExportDirChanged(val) => {
                self.export_modal.output_dir = val;
            }
            StudioOverlayMsg::AnimAiPromptChanged(val) => {
                self.anim_studio.ai_prompt = val;
            }
            StudioOverlayMsg::GearPromptChanged(val) => {
                self.char_studio.gear_prompt = val;
            }
            other => {
                self.pending_msg = Some(other.clone());
                self.pending_msgs.push(other);
                return;
            }
        }
        self.drafts_changed = true;
    }

    fn background(&self) -> Color {
        Color::TRANSPARENT
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
