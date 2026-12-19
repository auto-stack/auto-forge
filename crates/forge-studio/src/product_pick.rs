//! Resolve a visible product component with the same Iced tree and scroll state as the frame.
use crate::studio_app::StudioRuntime;
use agp::host::iced_surface::{IcedSurface, SurfaceUi};
use forge_runtime::{Selection, VerifiedWidgetElement};
use iced_wgpu::core::{
    widget::{operation::Scrollable, Id, Operation},
    Point, Rectangle, Vector,
};
use std::collections::HashMap;

pub fn component_id(node: &VerifiedWidgetElement) -> Id {
    // A path segment can itself contain slashes, brackets or a label separator.
    Id::from(format!(
        "component:{}",
        serde_json::to_string(&node.member_path).unwrap()
    ))
}

#[derive(Default)]
struct Layout {
    bounds: HashMap<Id, Rectangle>,
    shift: Vector,
    clip: Option<Rectangle>,
    pending_scroll: Option<(Rectangle, Vector)>,
}

impl Layout {
    fn visible(&self, rect: Rectangle) -> Option<Rectangle> {
        let rect = rect - self.shift;
        match self.clip {
            Some(clip) => rect.intersection(&clip),
            None => Some(rect),
        }
    }
}

impl Operation for Layout {
    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if let (Some(id), Some(rect)) = (id, self.visible(bounds)) {
            if rect.width > 0.0 && rect.height > 0.0 {
                self.bounds.insert(id.clone(), rect);
            }
        }
    }
    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn Scrollable,
    ) {
        self.pending_scroll = Some((bounds, translation));
    }
    fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn Operation)) {
        let Some((bounds, delta)) = self.pending_scroll.take() else {
            children(self);
            return;
        };
        let Some(clip) = self.visible(bounds) else {
            return;
        };
        let saved = (self.clip, self.shift);
        self.clip = Some(clip);
        self.shift = self.shift + delta;
        children(self);
        (self.clip, self.shift) = saved;
    }
}

pub(crate) fn visible_bounds<M: Clone>(
    surface: &mut IcedSurface,
    ui: &dyn SurfaceUi<Message = M>,
) -> HashMap<Id, Rectangle> {
    let mut layout = Layout::default();
    surface.operate(ui, &mut layout);
    layout.bounds
}

#[derive(Clone, Debug)]
pub struct ComponentHit {
    pub member: Vec<String>,
    pub tag: String,
    pub label: String,
    pub bounds: Rectangle,
}
impl ComponentHit {
    pub(crate) fn passive(&self) -> bool {
        matches!(
            self.tag.as_str(),
            "text" | "image" | "progress" | "progress_bar"
        )
    }
}

pub fn components(surface: &mut IcedSurface, rt: &StudioRuntime) -> Vec<ComponentHit> {
    let rects = visible_bounds(surface, &rt.product_ui);
    fn collect(
        nodes: &[VerifiedWidgetElement],
        rects: &HashMap<Id, Rectangle>,
        hits: &mut Vec<ComponentHit>,
    ) {
        for node in nodes {
            if let Some(bounds) = rects.get(&component_id(node)) {
                hits.push(ComponentHit {
                    member: node.member_path.clone(),
                    tag: node.tag.clone(),
                    label: node.label.clone().unwrap_or_else(|| node.tag.clone()),
                    bounds: *bounds,
                });
            }
            collect(&node.children, rects, hits);
            collect(&node.else_children, rects, hits);
        }
    }
    let mut hits = vec![];
    collect(&rt.product_ui.view_tree, &rects, &mut hits);
    hits
}

pub(crate) fn at(
    surface: &mut IcedSurface,
    rt: &StudioRuntime,
    point: [f32; 2],
) -> Option<ComponentHit> {
    components(surface, rt)
        .into_iter()
        .rev()
        .find(|hit| hit.bounds.contains(Point::new(point[0], point[1])))
}

impl StudioRuntime {
    pub(crate) fn clear_selection(&mut self) {
        self.session.selection = None;
        self.session.inspector = None;
        self.last_selected_key = None;
        self.overlay_ui.inspector_open = false;
        self.overlay_ui.anchor = None;
        self.overlay_ui.ai_open = false;
        self.overlay_ui.command_open = false;
        self.authoring.ai_scope_tier = forge_app::ScopeTier::SingleInstance;
        self.component_hit = None;
    }
    pub(crate) fn pick_component(&mut self, hit: Option<ComponentHit>) -> Option<String> {
        self.clear_selection();
        if let Some(hit) = hit {
            let s = &mut self.session;
            let key = s.live.ui_source_key(&hit.member);
            let entry = key.as_ref().and_then(|k| s.project.source_index.get(k));
            let reason = match entry {
                None => Some("No stable source binding for this instance".to_owned()),
                Some(e) => e.readonly_reason.clone(),
            };
            let sel = Selection {
                project_id: s.project.revision.project_id.clone(),
                revision_seq: s.project.revision.seq,
                session_id: s.live.session_id,
                frame_seq: s.live.frame_seq,
                instance_path: vec![hit.label.clone()],
                source_key: key.clone(),
                is_readonly: reason.is_some(),
                readonly_reason: reason,
            };
            s.inspector = Some(s.build_inspector(&sel));
            s.selection = Some(sel);
            self.last_selected_key = key;
            self.component_hit = Some(hit);
        }
        self.sync_surfaces();
        self.selected_instance_name().map(str::to_owned)
    }
}

#[test]
fn plan044_nested_scroll_clips_and_restores_siblings() {
    let mut op = Layout::default();
    let id = Id::from("child");
    let other = Id::from("other");
    let hidden = Id::from("hidden");
    let rect = |y| Rectangle {
        x: 10.,
        y,
        width: 100.,
        height: 40.,
    };
    op.pending_scroll = Some((rect(100.), Vector::new(0., 50.)));
    op.traverse(&mut |operation| {
        operation.container(Some(&id), rect(165.));
        operation.container(Some(&hidden), rect(250.));
    });
    op.container(Some(&other), rect(165.));
    assert_eq!(op.bounds[&id].y, 115.);
    assert_eq!(op.bounds[&id].height, 25.);
    assert!(!op.bounds.contains_key(&hidden));
    assert_eq!(op.bounds[&other], rect(165.));
}
