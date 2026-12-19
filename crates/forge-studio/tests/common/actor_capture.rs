use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced_wgpu::core::mouse;

fn actor_pixels(comp: &mut StudioCompositor, rt: &mut StudioRuntime) -> image::RgbaImage {
    comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
    let (png, _, _) = comp.capture_png_and_stats().unwrap();
    let actor = rt
        .product_ui
        .scene_shapes
        .iter()
        .find(|s| s.instance_name == "scout" && s.visible)
        .unwrap();
    let viewport = &rt.product_ui.viewport;
    let center = forge_studio::canvas2d::world_to_canvas(
        actor.x,
        actor.y,
        viewport,
        comp.product_surface.logical_size(),
    );
    // These fixtures render at scale factor 1. Keep the comparison inside the sprite.
    let w = (actor.width * viewport.zoom).floor() as u32;
    let h = (actor.height * viewport.zoom).floor() as u32;
    image::load_from_memory(&png)
        .unwrap()
        .crop_imm(center.x as u32 - w / 2, center.y as u32 - h / 2, w, h)
        .to_rgba8()
}

/// Verify the product-only frame before capturing the opt-in animation telemetry.
pub fn show_play_telemetry(comp: &mut StudioCompositor, rt: &mut StudioRuntime, tag: &str) {
    assert!(rt.play_actor_frame.is_some());
    assert!(!rt.play_debug.enabled);
    assert!(rt.product_ui.play_hud_line.is_none());
    let actual = actor_pixels(comp, rt);
    let frame = rt.product_ui.actor_sprite_override.take().unwrap();
    let fallback = actor_pixels(comp, rt);
    rt.product_ui.actor_sprite_override = Some(frame);
    let changed = actual
        .pixels()
        .zip(fallback.pixels())
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        changed >= 8,
        "{tag} did not visibly replace the fallback actor ({changed} pixels)"
    );
    super::run_step(
        comp,
        rt,
        StudioScriptAction::SendKey {
            key: "F3".into(),
            ctrl: false,
        },
    );
    assert!(rt.play_debug.enabled);
    assert!(rt
        .product_ui
        .play_hud_line
        .as_deref()
        .unwrap()
        .contains(tag));
}
