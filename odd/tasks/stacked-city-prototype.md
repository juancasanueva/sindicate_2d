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

- T1 S2,S4 inline: stacking core (voxel model → slice sheet → raster + outline) with tests.
- T2 S1,S3 inline: city layout, ground image, buildings, lamps.
- T3 S3 inline: car physics + player on foot + enter/exit + camera.
- T4 S3 inline: traffic AI, heat, police, jobs, HUD.
- T5 S1 inline: rain, light pools, headlights, vignette.

## Log

- L1 (2026-12-04): "I want to make a 2d game like this one: https://frostpunchgames.itch.io/rainy-corner using 2d stacked-sprites and in Rust with Bevy"
- L2 (2026-12-04): art source answer: "Procedural (Recommended)".
- L3: Bevy 0.20.1 is current on crates.io; API read from registry source, not memory.
