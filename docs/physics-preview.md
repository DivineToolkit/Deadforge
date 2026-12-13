# Physics preview checks

Deadforge plays one selected clip. To compare it with a captured game sequence, use the same model and clip, turn Wind off, and use 1× speed. Compare corresponding footfalls after a full animation loop. The points and colliders overlays are diagnostic and do not change simulation.

## Evidence and scope

- The Blender add-on's source2_tools/core/cloth_sim.py and cloth_model.py are the numerical reference for chain integration, goal attraction, capped stray distances, tapered contacts and ordered twist constraints. The 64 Hz timestep comes from that reference. The movement rate of the renderer is independent.
- In the inspected client.dll, the cloth path at module offset 0x18b9070 is separate from the bone constraint pass. In vphysics2.dll, offset 0x42c70 dispatches to two pose paths that both reach the bone reconstruction code at 0x11fd70. These offsets are build-specific. They support the order of operations and do not establish numerical equivalence to every engine solver.
- The model supplies the rod weights and node bases. Detached $cloth bones take their goals from the physics skeleton. The renderer applies the solved positions and orientations to the skinned rig after sampling the animation and constraints.
- In-place playback removes the movement transform at render time. With it off, the camera frames the movement path. Embedded movement interpolates planar endpoints. Loose clips use sampled translations and yaw. An additive clip plays on the bind pose.
- Wind is a preview force. Runtime animation graph layers, IK, world interactions, flexible jiggle arms and the engine's full contact and friction behavior are outside this comparison. The preview cannot guarantee a clip will be selected by the game. Check warnings on save for model values the editor could not patch.

## Repeatable checks

Run the following from the repository root with Node 22.23 or newer and the Rust toolchain.

```powershell
node --experimental-strip-types --test tests-js/cloth.test.mjs tests-js/jiggle-limits.test.mjs
cargo test -p dl-preview
cargo test --manifest-path src-tauri/Cargo.toml
pnpm build
```

The dl-preview fixture list is in crates/dl-preview/tests/fixtures/README.md. With Deadlock installed in the Steam location used by the Rust tests, set DF_GAME=1 for the chain_collision_mask and jiggle_options tests. The blender_jiggle_limits test uses DF_BLENDER_JIGGLE pointing at a Hornet model compiled with the add-on's paired 20° limits.

For a visual check, try Hornet's primary_run_n with In place on and off, then Geist's primary_crouch_walk_n with the Cloth group selected. Switch between bind pose and playback, pause, edit an added chain, and verify that the camera and clip time are preserved. Check both sides of the skirt during fast strides for residual intersections.
