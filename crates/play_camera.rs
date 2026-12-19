//! Follow-camera inputs and framing used by Studio Play and the exported player.
//! The authored scene camera is independent and is restored after play.

pub const FOV_Y_DEG: f32 = 54.0;

pub fn orbit_delta(dx: f32, dy: f32, scale: f32) -> [f32; 2] {
    let radians = 0.008 / scale.max(f32::EPSILON);
    [dx * radians, dy * radians]
}

pub fn zoom_distance(distance: f32, lines: f32) -> f32 {
    (distance - lines * 0.65).clamp(3.2, 22.0)
}

#[cfg(test)]
#[test]
fn play_orbit_and_zoom_use_logical_motion_and_bounded_distance() {
    let logical = orbit_delta(28., -12., 1.);
    assert!(logical[0] > 0. && logical[1] < 0.);
    assert_eq!(orbit_delta(56., -24., 2.), logical);
    assert!(zoom_distance(8.5, 1.) < 8.5);
    assert_eq!(zoom_distance(4., 50.), 3.2);
    assert_eq!(zoom_distance(20., -50.), 22.);
}
