# Sindicate

A rainy, neon-lit night city seen from above, drawn entirely with **sprite stacking**, in Rust with [Bevy](https://bevy.org) 0.20.
Steal cars, outrun the police, and sell the cars to the chop shop until you have $5,000 for a seat at the syndicate's table.

## Run

```sh
cargo run
```

| Key | Action |
| --- | --- |
| WASD | Walk / drive |
| Shift | Jog |
| E | Enter or leave a car (taking an occupied one is a carjacking) |
| Space | Handbrake (drift) |
| Mouse wheel | Zoom (integer steps, 2x to 5x) |

Heat rises when you steal cars or crash into them. Police are dispatched per star. Stay out of their sight to cool down, and stay fast or they will box you in and bust you. The chop shop only buys when you have no heat.

## How the sprite stacking works

All art is procedural: voxel models (`src/art/models.rs`) are cut into **slice sheets**, one top-down layer per pixel of height (`src/stacking/sheet.rs`).
`src/stacking/raster.rs` draws a stack on the CPU. Each slice is turned by the same angle, squashed by the camera tilt (`SQUASH = 0.75`), and lifted 1 px above the one below. Sampling is nearest neighbor and maps backwards, so turned slices have no holes. The outline is drawn once on the finished stack.
The result is an ordinary Bevy `Image` on an ordinary `Sprite`, sorted by the point where the object touches the ground:

- Things that never turn (buildings, lamps) are baked once at startup.
- Cars and people are redrawn into a fixed-size buffer whenever their heading changes by 2 degrees, or when a siren frame flips.

World units are pixels. The screen position is `(round(x), round(y * SQUASH))`. The camera uses integer zoom and nearest filtering, so everything stays pixel-crisp.

## Layout

| Path | What |
| --- | --- |
| `src/stacking/` | Slice sheets, rasterizer, Bevy glue (`WorldPos`, `Heading`, `DynamicStack`) |
| `src/art/` | Procedural voxel models and textures (ground, light pools, beams) |
| `src/city/` | Seeded road grid, blocks, lamps, parking (`layout.rs` is pure data) |
| `src/vehicle/` | Arcade physics (`physics.rs`), traffic and police driving (`ai.rs`), car systems |
| `src/player.rs`, `src/crime.rs`, `src/jobs.rs` | On foot, heat and police, chop-shop payouts |
| `src/weather.rs`, `src/camera.rs`, `src/hud.rs` | Rain, follow camera, text HUD |
| `src/debug.rs` | Scripted checks (below) |

## Checks

```sh
cargo test       # stacking, physics, AI routing, layout, projection
cargo clippy --all-targets
SINDICATE_SCREENSHOT=shot.png cargo run                         # renders offscreen, saves, quits
SINDICATE_DEMO=drive SINDICATE_SHOT_AT=6 SINDICATE_SCREENSHOT=shot.png cargo run
```
