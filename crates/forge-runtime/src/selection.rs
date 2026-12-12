use crate::preview::{CreationSlotRef, PreviewSession, RuntimeError};
use forge_project::{SourceIndex, SourceKey};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewportTransform {
    pub width: f32,
    pub height: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
    pub scale_factor: f32,
}

impl Default for ViewportTransform {
    fn default() -> Self {
        Self {
            width: 800.0,
            height: 600.0,
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
            scale_factor: 1.0,
        }
    }
}

impl ViewportTransform {
    pub fn screen_to_world_2d(&self, pointer_logical: [f32; 2]) -> [f32; 2] {
        let zoom = if self.zoom.abs() < 1e-6 {
            1.0
        } else {
            self.zoom
        };
        let wx = (pointer_logical[0] - self.width * 0.5) / zoom + self.pan_x;
        let wy = -(pointer_logical[1] - self.height * 0.5) / zoom + self.pan_y;
        [wx, wy]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HitLayer {
    Scene2D,
    SyntheticReadOnly,
    Ui,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HitElement {
    pub kind: HitLayer,
    /// For Ui/SyntheticReadOnly: logical UI rect [x, y, w, h].
    /// For Scene2D: world-space rect [x, y, w, h].
    pub bounds: [f32; 4],
    pub z_order: i32,
    pub visible: bool,
    pub source_key: Option<SourceKey>,
    pub instance_path: Vec<String>,
    pub readonly_reason: Option<String>,
    pub action_msg: Option<String>,
    pub is_text_input: bool,
    pub creation_slot: Option<CreationSlotRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub project_id: String,
    pub revision_seq: u64,
    pub session_id: u64,
    pub frame_seq: u64,
    pub source_key: Option<SourceKey>,
    pub instance_path: Vec<String>,
    pub is_readonly: bool,
    pub readonly_reason: Option<String>,
}

pub fn pick_hit_element<'a>(
    viewport: &ViewportTransform,
    pointer_logical: [f32; 2],
    elements: &'a [HitElement],
) -> Option<&'a HitElement> {
    let world_pt = viewport.screen_to_world_2d(pointer_logical);

    elements
        .iter()
        .filter(|el| el.visible)
        .filter(|el| {
            let pt = match el.kind {
                HitLayer::Ui | HitLayer::SyntheticReadOnly => pointer_logical,
                HitLayer::Scene2D => world_pt,
            };
            let [x, y, w, h] = el.bounds;
            pt[0] >= x && pt[0] <= x + w && pt[1] >= y && pt[1] <= y + h
        })
        .max_by_key(|el| (layer_priority(el.kind), el.z_order))
}

fn layer_priority(layer: HitLayer) -> u8 {
    match layer {
        HitLayer::Ui => 3,
        HitLayer::SyntheticReadOnly => 2,
        HitLayer::Scene2D => 1,
    }
}

pub fn pick_at(
    project_id: &str,
    revision_seq: u64,
    session_id: u64,
    frame_seq: u64,
    viewport: &ViewportTransform,
    pointer_logical: [f32; 2],
    elements: &[HitElement],
) -> Option<Selection> {
    let hit = pick_hit_element(viewport, pointer_logical, elements)?;
    let (is_readonly, readonly_reason) = match (&hit.source_key, &hit.readonly_reason) {
        (None, Some(reason)) => (true, Some(reason.clone())),
        (None, None) => (
            true,
            Some("synthetic/unmapped element has no backing .at source".into()),
        ),
        (Some(_), reason) => (reason.is_some(), reason.clone()),
    };

    Some(Selection {
        project_id: project_id.to_string(),
        revision_seq,
        session_id,
        frame_seq,
        source_key: hit.source_key.clone(),
        instance_path: hit.instance_path.clone(),
        is_readonly,
        readonly_reason,
    })
}

pub fn validate_selection(
    selection: &Selection,
    session: &PreviewSession,
    source_index: &SourceIndex,
) -> Result<SourceKey, RuntimeError> {
    if session.closed {
        return Err(RuntimeError::SessionClosed(session.session_id));
    }
    if selection.project_id != session.project_id {
        return Err(RuntimeError::InvalidSelection(format!(
            "project mismatch: expected `{}`, got `{}`",
            session.project_id, selection.project_id
        )));
    }
    if selection.session_id != session.session_id {
        return Err(RuntimeError::InvalidSelection(format!(
            "stale session selection: expected {}, got {}",
            session.session_id, selection.session_id
        )));
    }
    if selection.revision_seq != session.revision_seq {
        return Err(RuntimeError::InvalidSelection(format!(
            "stale revision selection: expected {}, got {}",
            session.revision_seq, selection.revision_seq
        )));
    }
    if selection.frame_seq != session.frame_seq {
        return Err(RuntimeError::InvalidSelection(format!(
            "stale frame selection: expected {}, got {}",
            session.frame_seq, selection.frame_seq
        )));
    }
    if selection.is_readonly {
        return Err(RuntimeError::ReadOnlySelection(
            selection.instance_path.join("."),
            selection
                .readonly_reason
                .clone()
                .unwrap_or_else(|| "element is read-only".into()),
        ));
    }
    let key = selection.source_key.as_ref().ok_or_else(|| {
        RuntimeError::ReadOnlySelection(
            selection.instance_path.join("."),
            "unmapped element cannot be edited".into(),
        )
    })?;
    if source_index.get(key).is_none() {
        return Err(RuntimeError::InvalidSelection(format!(
            "target `{}` no longer exists in current source",
            key.canonical()
        )));
    }
    Ok(key.clone())
}
