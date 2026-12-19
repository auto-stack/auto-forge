// The same scenario runs against both the standalone Player and the Studio runtime.
fn replay_world() -> (World, Game) {
    let doc: Doc = serde_json::from_str(
        r#"{
            "schema":"forge.gameplay3d.v1","title":"Replay","objective":"Move",
            "spawn_pos":[0,0,0],
            "checkpoints":[{"id":"bridge","pos":[0,0,-1.15],"radius":0.02}],
            "collectibles":[{"id":"gem","kind":"crystal","pos":[0,0.65,-1.15],"radius":0.02}],
            "hazards":[{"id":"patrol","name":"Patrol","start_pos":[5,1,5],"end_pos":[8,1,5]}]
        }"#,
    )
    .unwrap();
    let config = Config {
        spawn_pos: doc.spawn_pos,
        ..Config::default()
    };
    let floor = Collider {
        name: "floor".into(),
        min: [-20.0, -1.0, -20.0],
        max: [20.0, 0.0, 20.0],
        is_solid: true,
    };
    (World::new(config, vec![floor]), Game::from_doc(doc))
}

#[test]
fn plan046_same_replay_at_different_refresh_rates() {
    let replay = |hz: u32| {
        let (mut w, mut gp) = replay_world();
        let dt = 1.0 / hz as f32;
        for _ in 0..hz {
            advance(&mut w, &mut gp, dt, [0.0, 1.0], false);
        }
        for frame in 0..hz / 2 {
            advance(&mut w, &mut gp, dt, [1.0, 0.0], frame == 0);
        }
        assert_eq!(w.steps_total, 90);
        assert!((w.pos[2] + 6.0).abs() < 0.001 && (w.pos[0] - 3.0).abs() < 0.001);
        assert!(w.pos[1] > 1.0, "the one-frame jump was lost at {hz} Hz");
        assert_eq!(gp.score, 250);
        assert_eq!(gp.active_checkpoint, [0.0, 0.04, -1.15]);
        assert!((gp.elapsed_secs - 1.5).abs() < 0.0001);
        (
            w.pos,
            w.velocity,
            w.camera_eye,
            w.camera_target,
            gp.hazard_positions,
        )
    };
    let baseline = replay(60);
    for hz in [10, 30, 90, 120, 144] {
        assert_eq!(replay(hz), baseline, "at {hz} Hz");
    }
}

#[test]
fn plan046_held_jump_stays_grounded_after_landing_until_a_new_press() {
    let (mut world, mut game) = replay_world();
    let dt = 1.0 / 60.0;
    advance(&mut world, &mut game, dt, [0.0; 2], true);
    assert!(world.velocity[1] > 0.0);
    let mut landed = false;
    for _ in 1..120 {
        advance(&mut world, &mut game, dt, [0.0; 2], true);
        if landed {
            assert!(world.grounded, "holding jump caused a second takeoff");
        }
        landed |= world.grounded;
    }
    assert!(landed);

    // Release, then tap across a render frame with no physics tick.
    advance(&mut world, &mut game, dt, [0.0; 2], false);
    advance(&mut world, &mut game, dt / 2.0, [0.0; 2], true);
    assert!(world.grounded);
    advance(&mut world, &mut game, dt / 2.0, [0.0; 2], false);
    assert!(world.velocity[1] > 0.0);
}

#[test]
fn plan046_fall_uses_checkpoint_and_restart_uses_original_spawn() {
    let (mut w, mut gp) = replay_world();
    advance(&mut w, &mut gp, 0.1, [0.0, 1.0], false);
    let events = advance(&mut w, &mut gp, 0.1, [0.0, 1.0], false);
    assert_eq!(events.checkpoint_activated.as_deref(), Some("bridge"));
    assert_eq!(events.picked_up, ["gem"]);
    let checkpoint = gp.active_checkpoint;
    assert!(
        (w.pos[2] + 1.2).abs() < 0.001,
        "activation must not teleport"
    );

    // A fall must never be evaluated as a visit to the original spawn.
    let mut extra = gp.doc.collectibles[0].clone();
    extra.id = "spawn".into();
    extra.pos = [0.0, 0.65, 0.0];
    gp.doc.collectibles.push(extra);
    gp.hp = 1;
    w.pos[1] = -20.0;
    advance(&mut w, &mut gp, 1.0 / 60.0, [0.0; 2], false);
    assert_eq!(w.pos, checkpoint);
    assert_eq!(gp.score, 250);
    assert_eq!(gp.hp, 1);
    assert!(!gp.collected_ids.contains("spawn"));
    w.pos[1] = -20.0;
    advance(&mut w, &mut gp, 1.0 / 30.0, [1.0, 0.0], false);
    assert_eq!(w.steps_total, 15);
    assert!((w.pos[0] - checkpoint[0] - 0.1).abs() < 0.001);

    w.reset();
    gp.reset();
    assert_eq!(w.pos, gp.doc.spawn_pos);
    assert_eq!(gp.active_checkpoint, gp.doc.spawn_pos);
    assert_eq!(gp.score, 0);
    assert_eq!(gp.hp, gp.doc.max_hp);
    assert!(gp.activated_checkpoints.is_empty());
    assert_eq!(w.steps_total, 0);
}
