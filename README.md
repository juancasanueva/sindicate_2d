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
| Left mouse | Shoot, fire a rocket or throw a grenade at the cursor (on foot, hold to keep firing) |
| Q | Switch to the next weapon carried |
| Space | Handbrake (drift) |
| Mouse wheel | Zoom (integer steps, 1x to 3x) |

Heat rises when you steal cars, crash into them, shoot, or knock people down. Police are dispatched per star. Stay out of their sight to cool down, and stay fast or they will box you in and bust you. From two stars up, officers get out of their cruisers and shoot back. At four stars they park two cruisers across the road ahead of you (ram through or turn off), and at five a helicopter arrives: its searchlight chases you, slower than a fast car but faster than you can run, and while you are in the light the heat can't cool. Both are called off when the heat drops below three stars. If your health runs out you wake up at the clinic, minus part of your cash. The chop shop only buys when you have no heat.

You start with a pistol. Downed officers drop an SMG or a shotgun, sometimes a vest. Glowing crates on the sidewalks around the city (orange: rockets, green: grenades) restock a minute after you empty one. A rocket flies straight at the cursor and blows up on the first wall, car or person it meets, or at the cursor; a direct hit sets a car off. A grenade is lobbed in an arc to the cursor (up to 140 away), bounces off walls and goes off after 1.6 seconds. Explosions throw people into the air: they fly spinning with their limbs out, land, and slide. Cars running people down throw them too, the faster the higher; a bullet just knocks them over. A rocket fired at the ground under the helicopter brings it down in flames; the heat stays, and another one comes after a while.

The streets are alive: traffic stops at signals, queues, and honks when you block it; pedestrians walk the sidewalks and run from carjackings, crashes and gunfire. The HUD shows cash, health and heat (top left), the current job (bottom left), and a minimap turned like the camera with a GPS route and distance (bottom right). All sounds (horn, siren, helicopter rotor, rain, gunshots, crashes, explosions, rocket launches) are synthesized at startup.

## How the sprite stacking works

All art is procedural: voxel models (`src/art/models.rs`) are cut into **slice sheets**, one top-down layer per pixel of height (`src/stacking/sheet.rs`).
`src/stacking/raster.rs` draws a stack on the CPU. Each slice is turned by the same angle, squashed by the camera tilt (`SQUASH = 0.6`), and lifted 1 px above the one below. Sampling is nearest neighbor and maps backwards, so turned slices have no holes. The outline is drawn once on the finished stack.
The result is an ordinary Bevy `Image` on an ordinary `Sprite`, sorted by the point where the object touches the ground:

- Things that never turn (buildings, lamps, palms, street furniture) are baked once at startup, on all cores.
- Cars, people and traffic signals are redrawn into a fixed-size buffer whenever their heading changes by 2 degrees or their frame changes (walk cycle, lying down, siren, signal light).
- A single depth per sprite can't order things beside a big building. Every sprite whose screen box overlaps a building is drawn over it only if it stands past the building's south or east wall, and under it otherwise, side corners included. Alleys inside a block are walled off, so nobody stands between buildings.

The camera is turned 45 degrees, so streets run diagonally. A world point is rotated by the camera yaw, scaled by `PPU = 2` (art has two voxels per world unit), and its vertical axis squashed: `screen = round(c.x, c.y * SQUASH)`. Physics, AI and collisions stay in world units. The camera uses integer zoom and nearest filtering, so everything stays pixel-crisp. Bloom picks up lamps, neon, headlights and muzzle flashes, and a light color grade lifts saturation.

## Layout

| Path | What |
| --- | --- |
| `src/stacking/` | Slice sheets, rasterizer, Bevy glue (`WorldPos`, `Heading`, `DynamicStack`) |
| `src/art/` | Procedural voxel models and textures (ground, light pools, beams) |
| `src/city/` | Seeded road grid, blocks, lamps, props, signals and their cycle, parking (`layout.rs` is pure data) |
| `src/vehicle/` | Arcade physics (`physics.rs`), traffic, stop lines and police driving (`ai.rs`), car systems |
| `src/street.rs` | Pedestrians on sidewalk loops, panic |
| `src/combat/` | Hitscan (`ray.rs`), shooting, knockdowns and thrown bodies, health, officers on foot (`police.rs`), weapons, pickups and caches (`weapons.rs`), rockets and grenades (`explosives.rs`) |
| `src/audio/` | Sound synthesis to WAV (`synth.rs`) and playback |
| `src/player.rs`, `src/crime.rs`, `src/jobs.rs` | On foot, heat, police and roadblocks, chop-shop payouts and the GPS waypoint |
| `src/heli.rs` | The five-star helicopter, its shadow and its searchlight |
| `src/weather.rs`, `src/camera.rs`, `src/hud/` | Rain, follow camera with bloom and grading, HUD and minimap |
| `src/debug.rs` | Scripted checks (below) |

## Checks

```sh
cargo test       # stacking, physics, AI routing and stop lines, layout, projection, hitscan, sound, GPS, roadblocks, searchlight, rockets, grenades, caches, thrown bodies
cargo clippy --all-targets
SINDICATE_SCREENSHOT=shot.png cargo run                         # renders offscreen, saves, quits
SINDICATE_DEMO=drive SINDICATE_SHOT_AT=6 SINDICATE_SCREENSHOT=shot.png cargo run   # steal a car, drive in circles
SINDICATE_DEMO=shoot SINDICATE_SHOT_AT=14 SINDICATE_SCREENSHOT=shot.png cargo run  # gunfight with the police
SINDICATE_DEMO=sort SINDICATE_SHOT_AT=2 SINDICATE_SCREENSHOT=shot.png cargo run    # people around one building, to check occlusion
SINDICATE_ZCHECK=1 SINDICATE_DEMO=sortall SINDICATE_SORT_RUN=1 cargo run   # crowd everywhere; logs anyone drawn over a building that should hide them
SINDICATE_WINDOW=1280x1010 cargo run                                     # open a window of that size
SINDICATE_DEMO=wreck SINDICATE_SHOT_AT=4.6 SINDICATE_SCREENSHOT=shot.png cargo run   # dents, smoke, a car burning and blowing up
SINDICATE_DEMO=boxin cargo run                                           # sit in a car while wanted; the police box you in
SINDICATE_DEMO=gear SINDICATE_SHOT_AT=3.55 SINDICATE_SCREENSHOT=shot.png cargo run   # pick up a downed officer's gear, switch with Q, fire
SINDICATE_DEMO=story cargo run                                           # reads Vera's lines and does her first three jobs (logged)
SINDICATE_DEMO=heli SINDICATE_SHOT_AT=7 SINDICATE_SCREENSHOT=shot.png cargo run    # five stars: a roadblock ahead, the helicopter's searchlight (logged)
SINDICATE_DEMO=boom SINDICATE_SHOT_AT=4.9 SINDICATE_SCREENSHOT=shot.png cargo run  # rocket into a parked car, grenade into a crowd, helicopter shot down, a cache taken (logged)
```
