Objective: original top-down night-city crime game (genre of "Rainy Corner", not a copy) in Rust + Bevy 0.20 with sprite-stacked art.
Branch: feat/stacked-city-prototype · Delivery: ask-on-risk · Test runner: `cargo test`

## Specs

- S1 (L1): "I want to make a 2d game like this one: https://frostpunchgames.itch.io/rainy-corner using 2d stacked-sprites and in Rust with Bevy"
- S2 (L2): Slice art source: "Procedural (Recommended)" — voxel models generated in Rust at startup, sliced into sheets.
- S3 (assumption): Genre features taken from the reference page: walk, steal/drive cars with weight and handbrake, traffic, heat with police pursuit, jobs for cash, rainy neon night mood. Original names, characters and premise.
- S4 (assumption, from stacked-sprite skill): rotate→squash→lift per slice, nearest sampling, lift round(z*spacing), sort whole stacks by ground y, whole-pixel positions, outline once on the finished stack, static stacks baked once.

## Design

- World units = pixels, y-up. Screen mapping: `screen = (round(x), round(y * SQUASH))`, SQUASH = 0.75; z = -world y.
- Stacks rasterized on CPU into an `Image` (inverse mapping, no holes); cars re-rasterize when their turn changes; buildings/lamps baked once.
- Camera: integer zoom (default 3) with nearest filtering.

## Tasks

- [x] T1 S2,S4 inline: stacking core (voxel model → slice sheet → raster + outline) with tests. Commit 5f563da.
- [x] T2 S1,S3 inline: city layout, ground image, buildings, lamps. Layout in 5f563da, spawning in the game-layer commit.
- [x] T3 S3 inline: car physics + player on foot + enter/exit + camera. Physics in 5f563da, systems in the game-layer commit.
- [x] T4 S3 inline: traffic AI, heat, police, jobs, HUD. Routing in 5f563da, systems in the game-layer commit.
- [x] T5 S1 inline: rain, light pools, headlights, vignette. Game-layer commit.

## Log

- L1 (2026-12-04): "I want to make a 2d game like this one: https://frostpunchgames.itch.io/rainy-corner using 2d stacked-sprites and in Rust with Bevy"
- L2 (2026-12-04): art source answer: "Procedural (Recommended)".
- L3: Bevy 0.20.1 is current on crates.io; API read from registry source, not memory.
- L4: Window screenshots are black in this environment (even a bare red clear color), so `debug.rs` renders the main camera to an offscreen image for captures. Verified frames: walking, driving (front, headlights and beam aligned), and a police chase at 2 stars.
- L5: Bug found visually: squash 0.75 dropped the front slice row, so building facades lost their windows. Fixed by aligning the lowest slice edge to the pixel grid. RED test `squash_never_drops_the_front_wall` (depth 17: 0 px) → GREEN.
- L6: Next ideas (not requested): pedestrians on sidewalks, sound, more job types, on-foot shooting, tuning police difficulty.
