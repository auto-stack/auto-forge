use forge_runtime::selection::pick_hit_element;
use forge_runtime::{CreationSlotRef, HitElement, Selection, ViewportTransform};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InteractionMode {
    Create,
    Edit,
    Play,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointerReceiver {
    Modal,
    TextInput,
    PickTool,
    EditSelect,
    ProductAction,
    CreationSlot,
    Blank,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreationSlotEvent {
    pub slot: CreationSlotRef,
    pub revision_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DispatchAction {
    None,
    ModalConsumed,
    TextInputFocused {
        target_label: Option<String>,
    },
    Selected {
        selection: Selection,
        open_inspector: bool,
    },
    ClearedSelection,
    ProductAction {
        msg: String,
    },
    CreationSlotTriggered(CreationSlotEvent),
}

#[derive(Clone, Debug)]
pub struct AppDispatcher {
    pub mode: InteractionMode,
    pub pick_tool_active: bool,
    pub modal_open: bool,
    pub focused_input_id: Option<String>,
    pub active_pointer_capture: Option<PointerReceiver>,
    pub inspector_open: bool,
    pub editor_chrome_visible: bool,
    pending_hit: Option<HitElement>,
}

impl Default for AppDispatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl AppDispatcher {
    pub fn new() -> Self {
        Self {
            mode: InteractionMode::Create,
            pick_tool_active: false,
            modal_open: false,
            focused_input_id: None,
            active_pointer_capture: None,
            inspector_open: false,
            editor_chrome_visible: true,
            pending_hit: None,
        }
    }

    pub fn set_mode(&mut self, mode: InteractionMode) {
        self.mode = mode;
        self.active_pointer_capture = None;
        self.pending_hit = None;
        self.pick_tool_active = false;
        self.editor_chrome_visible = mode != InteractionMode::Play;
        if mode == InteractionMode::Play {
            self.inspector_open = false;
        }
    }

    pub fn set_pick_tool(&mut self, active: bool) {
        if self.mode == InteractionMode::Play {
            self.pick_tool_active = false;
            return;
        }
        self.pick_tool_active = active;
    }

    pub fn on_focus_lost(&mut self) {
        self.active_pointer_capture = None;
        self.pending_hit = None;
        self.pick_tool_active = false;
    }

    /// Press phase: decides the SINGLE receiver for this click/drag gesture and
    /// locks `active_pointer_capture` so press-to-release never splits or penetrates.
    pub fn pointer_down(
        &mut self,
        viewport: &ViewportTransform,
        pointer_logical: [f32; 2],
        alt_key: bool,
        elements: &[HitElement],
    ) -> PointerReceiver {
        if self.modal_open {
            self.active_pointer_capture = Some(PointerReceiver::Modal);
            self.pending_hit = None;
            return PointerReceiver::Modal;
        }

        let hit = pick_hit_element(viewport, pointer_logical, elements).cloned();

        if let Some(ref h) = hit {
            if h.is_text_input {
                self.focused_input_id = Some(
                    h.source_key
                        .as_ref()
                        .map(|k| k.canonical())
                        .unwrap_or_else(|| "input".into()),
                );
                self.active_pointer_capture = Some(PointerReceiver::TextInput);
                self.pending_hit = Some(h.clone());
                return PointerReceiver::TextInput;
            }
        }

        let receiver = match self.mode {
            InteractionMode::Play => {
                if hit.as_ref().and_then(|h| h.action_msg.as_ref()).is_some() {
                    PointerReceiver::ProductAction
                } else {
                    PointerReceiver::Blank
                }
            }
            InteractionMode::Edit => {
                if hit.is_some() {
                    PointerReceiver::EditSelect
                } else {
                    PointerReceiver::Blank
                }
            }
            InteractionMode::Create => {
                if alt_key || self.pick_tool_active {
                    if hit.is_some() {
                        PointerReceiver::PickTool
                    } else {
                        PointerReceiver::Blank
                    }
                } else if let Some(ref h) = hit {
                    if h.creation_slot.is_some() {
                        PointerReceiver::CreationSlot
                    } else if h.action_msg.is_some() {
                        PointerReceiver::ProductAction
                    } else {
                        PointerReceiver::Blank
                    }
                } else {
                    PointerReceiver::Blank
                }
            }
        };

        self.active_pointer_capture = Some(receiver);
        self.pending_hit = hit;
        receiver
    }

    /// Release phase: delivers strictly to the locked `active_pointer_capture`
    /// receiver and clears capture. A single click NEVER both selects and executes.
    pub fn pointer_up(
        &mut self,
        project_id: &str,
        revision_seq: u64,
        session_id: u64,
        frame_seq: u64,
    ) -> DispatchAction {
        let Some(receiver) = self.active_pointer_capture.take() else {
            self.pending_hit = None;
            return DispatchAction::None;
        };
        let hit = self.pending_hit.take();

        match receiver {
            PointerReceiver::Modal => DispatchAction::ModalConsumed,
            PointerReceiver::TextInput => DispatchAction::TextInputFocused {
                target_label: hit.and_then(|h| h.instance_path.first().cloned()),
            },
            PointerReceiver::PickTool | PointerReceiver::EditSelect => {
                if receiver == PointerReceiver::PickTool {
                    self.pick_tool_active = false;
                }
                if let Some(h) = hit {
                    self.inspector_open = true;
                    let (is_readonly, readonly_reason) = match (&h.source_key, &h.readonly_reason) {
                        (None, Some(r)) => (true, Some(r.clone())),
                        (None, None) => (
                            true,
                            Some("synthetic/unmapped element has no backing .at source".into()),
                        ),
                        (Some(_), r) => (r.is_some(), r.clone()),
                    };
                    DispatchAction::Selected {
                        selection: Selection {
                            project_id: project_id.to_string(),
                            revision_seq,
                            session_id,
                            frame_seq,
                            source_key: h.source_key,
                            instance_path: h.instance_path,
                            is_readonly,
                            readonly_reason,
                        },
                        open_inspector: true,
                    }
                } else {
                    DispatchAction::ClearedSelection
                }
            }
            PointerReceiver::ProductAction => {
                if let Some(msg) = hit.and_then(|h| h.action_msg) {
                    DispatchAction::ProductAction { msg }
                } else {
                    DispatchAction::None
                }
            }
            PointerReceiver::CreationSlot => {
                if let Some(slot) = hit.and_then(|h| h.creation_slot) {
                    DispatchAction::CreationSlotTriggered(CreationSlotEvent { slot, revision_seq })
                } else {
                    DispatchAction::None
                }
            }
            PointerReceiver::Blank => {
                if self.mode == InteractionMode::Edit {
                    self.inspector_open = false;
                }
                DispatchAction::ClearedSelection
            }
        }
    }
}
