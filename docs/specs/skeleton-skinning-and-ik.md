# Skeleton, Skinning & IK Editor

> Spec ID: `SD-RIG-01` (established by `PLAN-032`)

## 1. Unified 2D/3D Skeletal & Skinning Asset Pipeline (`forge-runtime::rig_skinning`)
- `ForgeRigDoc` (`schema: "autoforge.rig2d.v1"`, saved at `assets/rigs/default.rig.json`) wraps `agp::render2d::skeleton2d::{Skeleton2d, Bone2d}`, `ForgeSkinMesh2d` (linear-blend 2-bone skinned triangle mesh evaluated via `SkeletonMeshDeformer2d`), active IK solver & target (`TwoBoneIk2d`, `FabrikIk2d`, `CcdIk2d`, plus 3D `solve_two_bone_3d` / `solve_ccd_3d` validation), and `RigKeyframe` tracks.
- `ForgeRigDoc::default_humanoid()` constructs an 11-bone topological hierarchy (`Pelvis -> Spine -> Head / UpperArmL/R -> ForearmL/R / ThighL/R -> ShinL/R`) with subdivided limb/torso quads bound smoothly (`0.70/0.30` at parent joints) and pre-seeded walk keyframes.
- `bake_to_sprite_anim` samples poses across the keyframe clip, rasterizes deformed 64×64 RGBA frames via `rasterize_skinned_rig_rgba`, writes `assets/sprites/rig_baked_action.png`, and emits an `autoforge.anim2d.v1` `ForgeSpriteAnimDoc` at `assets/anims/default.anim.json`.

## 2. Minimalist Rig & Skinning Studio (`forge-studio::rig_studio`)
- Accessible from top bar `Studios` -> `Rig & IK Studio` (`open-rig-studio`), opening centered modal `rig-studio-modal` (preserving `SD-MINUI-01` minimalist defaults and dismissing on `Escape`).
- **Bone Hierarchy & Gizmo Pose**: indented bone tree (`rig-bone-0..10`), interactive `RigEditorCanvas` displaying deformed skinned triangles, joint diamonds, active IK chains, and rotation/length steppers (`Rot-`/`Rot+`, `Len-`/`Len+`, `Reset`) keeping tip-attached child offsets synchronized.
- **Skin Weight Painting & Heat-map**: toggleable `Heatmap` visualization (`WeightPaint`) rendering red/amber/blue vertex weight falloff for the selected bone and normalized weight brush (`Paint Wt` / `PaintRigWeight`).
- **2D/3D IK Solving & Animation**: switcher across `TwoBone`, `FABRIK`, and `CCD` solvers, preset chains (`Arm R`, `Arm L`, `Spine+Arm`, `Leg R`), IK target controls (`IK L/R/Up/Dn`, `SetRigIkTarget`), keyframe recording (`Record Key`), clip stepping (`Play`/`Step`), and `Bake Anim`.
- When persisted, Studio Edit/Create viewports and 60Hz `Play` (`StepPlay` / `WindowedStudioApp`) evaluate keyframe poses + `SkeletonMeshDeformer2d` dynamically onto `scout`/`player` and report `Rig <id> Keys:<n> IK:<solver>` in the Play HUD.

## 3. Standalone Cold Bundle & `forge-player.exe` Parity (`forge-outputs` / `forge-player`)
- `StandaloneBundleManifest` includes `rig_2d: Option<BundleRig2d>` (`rig_path`), staging `assets/rigs/*.json` into standalone cold bundles.
- `forge-player` (`ColdRig2d`) binds `agp::render2d::skeleton2d::{Skeleton2d, SkeletonMeshDeformer2d, SkinVertex2d}` directly with zero `forge-*`, `ureq`, or `auto-lang-cli` dependencies, rendering identical deformed skinned rigs and displaying `Rig <id> | Bones <n> | Keys <k>` in the AutoUI HUD bar.
