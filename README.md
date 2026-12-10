# Sindicate

A rainy, neon-lit night city seen from above, drawn entirely with **sprite stacking**, in Rust with [Bevy](https://bevy.org) 0.20.
You sank Vera Kask's tow truck in the canal and now owe her $5,000. Work it off for the people who stand at their own corners of the city: Vera at her body shop, Marta Quill outside her all-night laundromat, and Teo Varga outside his pirate radio station. Every job pays the debt first; once Marta and Teo have nothing left for you, Vera has one last job against the Glass Saints gang.

## Run

```sh
cargo run
```

| Key | Action |
| --- | --- |
| WASD | Walk / drive |
| Shift | Jog |
| E | Enter or leave a car (taking an occupied one is a carjacking); on foot next to a contact, talk to them (the nearer of the two wins) |
| Left mouse | Shoot, fire a rocket or throw a grenade at the cursor (on foot, hold to keep firing) |
| Q | Switch to the next weapon carried |
| Space | Handbrake (drift); next line of dialogue |
| Mouse wheel | Zoom (integer steps, 1x to 3x) |
| M | Full-screen city map (M or Esc closes it) |
| N | Next radio station, then off |

Heat rises when you carjack someone or take a police car, crash into cars, shoot, or knock people down. Taking a parked car is only a crime if a police car or officer sees you do it (then it is one star); with no police in sight it draws no heat. Police are dispatched per star, and they only know where you are while they can see you: a cruiser or an officer sees about 200 units, never through buildings. Out of sight, cruisers drive to where you were last seen (or to the scene of your latest crime) and search the roads around it, and new cruisers come from around that spot, not from where you are now. To lose them, break the line of sight, take a couple of corners and keep out of view: at two stars or less the heat starts to cool after 3 seconds out of sight and drops half a star a second; from three stars up it waits 5 seconds and drops 0.3 a second. Stay fast or the ones that see you will box you in and bust you. From two stars up, officers get out of their cruisers and shoot back. At four stars they park two cruisers across the road ahead of you (ram through or turn off), and at five a helicopter arrives: its searchlight chases you, slower than a fast car but faster than you can run, and while you are in the light the heat can't cool. Both are called off when the heat drops below three stars. If your health runs out you wake up at the clinic, minus part of your cash. Vera only takes a car when you have no heat. Gunfights with the Glass Saints draw no heat while they are around (nobody calls the police on a gang fight).

You start with a pistol. Downed officers drop an SMG or a shotgun, sometimes a vest. Glowing crates on the sidewalks around the city (orange: rockets, green: grenades) restock a minute after you empty one. A rocket flies straight at the cursor and blows up on the first wall, car or person it meets, or at the cursor; a direct hit sets a car off. A grenade is lobbed in an arc to the cursor (up to 140 away), bounces off walls and goes off after 1.6 seconds. Explosions throw people into the air: they fly spinning with their limbs out, land, and slide. Cars running people down throw them too, the faster the higher; a bullet just knocks them over. A rocket fired at the ground under the helicopter brings it down in flames; the heat stays, and another one comes after a while.

## Jobs

Contacts glow at their corners and show on the minimap; their marker pulses while they have work. Walk up and press E: they start their next job if you aren't already on one (otherwise they tell you to finish it first). The job box shows who it is for, the stage and what to do; the GPS and the screen-edge arrow point the way; a meter at the top shows a countdown or a speed when the job has one.

| Contact | Jobs, in order |
| --- | --- |
| Vera | Any car, a clean car, burn a marked car, a police car (all delivered to her bay); then, once Marta's and Teo's jobs are done, the finale: chase the Saints' courier and take his bag, drive their rigged car across town, then lose the heat and come back (three stages in one job). After that, any car. |
| Marta | **Chase and grab**: a courier waits in his car and bolts when you get near, faster than traffic; ram (or shoot) his car until it gives up, take the bag he drops and bring it back. He escapes if he gets 700 away. **Defend**: hold a corner while three cars of Glass Saints arrive and get out shooting; be away from the corner for more than 6 seconds and it is lost. |
| Teo | **Timed getaway**: wait 4 seconds at the pickup; the alarm raises the heat to four and a half stars (roadblocks, helicopter); lose all of it within two minutes, then go back. **Speed bomb**: get in the rigged car and get it over 90 km/h to arm it; it then has to stay over 72 km/h (under it for more than a second and it blows) until the drop far across town, where it is disarmed: get out. |

A job fails on its own condition (the clock runs out, the bomb goes off, the courier escapes, you leave the corner) or when you go down or get busted during it: nothing is paid, its things are cleared away, and the contact gives you the same job again when you talk to them. Payouts go to the debt first; clearing the debt plays Vera's ending lines but skips none of the remaining jobs.

## Map, radio and cheats

**M** opens a map of the whole city, north up (the streets run straight on it, unlike the turned camera). It shows the four districts in their own tints with their names, the landmarks, the Cut, the contacts in their colors with their names, the weapon caches (dim while empty), police cars, the current job target with the GPS route to it, and you as an arrow; a legend sits beside it. The game keeps running while it is open. M or Esc closes it.

**N** tunes the car radio to the next station, then off, then round again. It plays only in a car (on foot it is silent, and keeps the station for the next car); a change fades the old station out and the new one in from the top. All four stations are synthesized at startup as seamless loops:

| Station | Sound |
| --- | --- |
| NEON DRIFT 88.4 | Synthwave: four on the floor, a pulsing octave bass, a plucked arpeggio over pads |
| SLOW STEAM 93.1 | Lo-fi: a lazy swung beat, electric piano sevenths, vinyl crackle |
| BLUE HOUR 101.7 | Noir jazz: walking upright bass, ride and brushes, minor comping, a vibraphone line |
| RADIO UNDERTOW 87.9 | Teo's pirate station: a half-time dub break, gritty sub bass, echoing stabs, a call-sign beep and static |

**Cheats**: type a word anywhere in the game (case doesn't matter; a space, digit or other character starts the word over). The letters still do what they do while you type, so the radio may change station on the way.

| Word | Effect |
| --- | --- |
| IRONRAIN | Every weapon, rockets and grenades included, at full ammo |
| STITCHES | Full health and armour |
| COLDCASE | No heat: the police forget you |
| TORCHSONG | Every car near you (not yours) catches fire |
| DEEPPOCKETS | +$10,000 |

The streets are alive: traffic stops at signals, queues, and honks when you block it; pedestrians walk the sidewalks and run from carjackings, crashes and gunfire. The HUD shows cash, health and heat (top left), the current job (bottom left), and a minimap turned like the camera with a GPS route and distance, and the station playing (bottom right). All sounds (horn, siren, helicopter rotor, rain, gunshots, crashes, explosions, rocket launches) are synthesized at startup.

## The city

Four districts, each building its own way (`src/city/layout.rs` holds the map and the rules):

| District | Where | Character |
| --- | --- | --- |
| Glasshill | Downtown, north of the middle | Glass towers of 8 to 18 floors, cold light, roof masts, plenty of neon, palms |
| Kettle Row | The west side | Low brick tenements (3 to 7 floors), stone cornices, warm windows, few signs; Marta's laundromat |
| Lantern Mile | Along the middle road and up the east side | Glowing shopfronts under striped awnings, the densest neon, street stalls; Vera's shop |
| Cutwater Docks | The two rows along the water | Corrugated warehouses with roller doors, container yards, crates; Teo's radio station |

Stepping off the road into another district shows its name top right for a few seconds. Landmarks: three harbour cranes on the quay with their jibs out over the water, the red and white pirate radio mast behind Teo's station (guy wires, dishes, blinking aircraft lights), the covered market hall with glowing glass roofs, and a wooden water tower on a Kettle Row roof. They are solid like buildings.

The south edge of the city is the Cut, the harbour canal: a concrete quay with crane rails, bollards and lamps, then dark water with rain rings, glints and the lamps and cranes mirrored in it, and two moored barges. There is no wall along the quay. Drive off it and the car sinks: it slows hard, bobs, darkens and shrinks under the surface with bubbles, and is gone in under three seconds. You are thrown out and swim to the nearest point of the quay, where you climb out. On foot the water's edge is a wall; traffic, police and pedestrians never go into the water.

### The island (planned)

The city is set to grow into a fixed island of about 25×25 blocks with water all around; the game still runs on the city above until the switch. The generator is in place (`src/city/island.rs`, pure data and tested): a seeded coastline over the block grid (smoothed value noise over a falloff from the centre; no lakes, one-block spurs, inlets or channels), roads on every grid line that borders land so a shore road runs along the whole coast behind open quays, a sheltered harbour basin with a narrower entrance on the south coast for Cutwater Docks (cranes on its north quay, barges in it), and Saltgarden, a walled-garden islet that was once the quarantine station, off the east coast across two straight, railed bridges. Glasshill sits at the island's heart, Kettle Row to the west, Lantern Mile to the east; the landmarks, Vera's garage, Marta's and Teo's corners, signals (only at four-way crossings) and 21 weapon caches are placed by rules. `SINDICATE_DEMO=islandplan cargo run` writes its plan to `/tmp/island_plan.png`.

## How the sprite stacking works

All art is procedural: voxel models (`src/art/models.rs`) are cut into **slice sheets**, one top-down layer per pixel of height (`src/stacking/sheet.rs`).
`src/stacking/raster.rs` draws a stack on the CPU. Each slice is turned by the same angle, squashed by the camera tilt (`SQUASH = 0.6`), and lifted 1 px above the one below. Sampling is nearest neighbor and maps backwards, so turned slices have no holes. The outline is drawn once on the finished stack.
The result is an ordinary Bevy `Image` on an ordinary `Sprite`, sorted by the point where the object touches the ground:

- Things that never turn (buildings, lamps, palms, street furniture) are baked once, when the part of the city they stand in is streamed in (below).
- Cars, people and traffic signals are redrawn into a fixed-size buffer whenever their heading changes by 2 degrees or their frame changes (walk cycle, lying down, siren, signal light).
- A single depth per sprite can't order things beside a big building. Every sprite whose screen box overlaps a building is drawn over it only if it stands past the building's south or east wall, and under it otherwise, side corners included. Alleys inside a block are walled off, so nobody stands between buildings.

### Streaming

The city's layout (roads, building rects, walls, water, districts) is plain data kept whole; only what is drawn exists near the camera (`src/city/stream.rs`). The screen plane is cut into 256-pixel chunks, and every static thing (building, landmark, barge, lamp, prop, signal, and the ground tile under the chunk) belongs to the chunk its ground point falls in. Chunks around the view, grown by how far any sprite or reflection reaches from its ground point (the radio mast is the tallest), must be up every frame; chunks one chunk further out are baked ahead on background threads and uploaded when ready; chunks well past that are despawned and their images freed. A needed chunk that is not ready yet is drawn on the spot on every core, so nothing is ever missing on screen. Startup only draws the chunks of the first view. Parked cars come and go with their spots' distance to the player, beyond what the camera shows (`parked.rs`); traffic and pedestrians are spawned in a ring around the player. The minimap and the full map are still drawn whole from the layout at startup.

The camera is turned 45 degrees, so streets run diagonally. A world point is rotated by the camera yaw, scaled by `PPU = 2` (art has two voxels per world unit), and its vertical axis squashed: `screen = round(c.x, c.y * SQUASH)`. Physics, AI and collisions stay in world units. The camera uses integer zoom and nearest filtering, so everything stays pixel-crisp. Bloom picks up lamps, neon, headlights and muzzle flashes, and a light color grade lifts saturation.

## Layout

| Path | What |
| --- | --- |
| `src/stacking/` | Slice sheets, rasterizer, Bevy glue (`WorldPos`, `Heading`, `DynamicStack`) |
| `src/art/` | Procedural voxel models and textures (ground, light pools, beams) |
| `src/city/` | Seeded road grid, districts and their building rules, landmarks, the quay and the Cut, lamps, props, signals and their cycle, parking (`layout.rs` is pure data); the planned island's generator (`island.rs`, `island/`); chunk streaming of everything drawn (`stream.rs`), parked cars on every spot the camera can show (`parked.rs`), blinking warning lights, the district banner |
| `src/vehicle/` | Arcade physics (`physics.rs`), traffic, stop lines and police driving (`ai.rs`), car systems, cars sinking in the Cut (`water.rs`) |
| `src/street.rs` | Pedestrians on sidewalk loops, panic |
| `src/combat/` | Hitscan (`ray.rs`), shooting, knockdowns and thrown bodies, health, officers on foot (`police.rs`), weapons, pickups and caches (`weapons.rs`), rockets and grenades (`explosives.rs`) |
| `src/audio/` | Sound and radio-music synthesis to WAV (`synth.rs`), playback, the car radio (`radio.rs`) |
| `src/player.rs`, `src/crime.rs`, `src/jobs.rs` | On foot (E: enter a car or talk), swimming back to the quay, heat, police and roadblocks, car deliveries to Vera and the GPS waypoint |
| `src/story.rs` | Contacts, their job chains and lines, the debt, the dialogue box |
| `src/missions/` | Jobs with their own rules: contacts at their corners (`contacts.rs`), `chase.rs`, `getaway.rs`, `defend.rs`, `bomb.rs`; each a tested state machine plus its systems. `mod.rs` holds the stage under way, the finale's stages, payment, failure and cleanup |
| `src/heli.rs` | The five-star helicopter, its shadow and its searchlight |
| `src/weather.rs`, `src/camera.rs`, `src/hud/` | Rain and glints on the water, follow camera with bloom and grading, HUD, minimap and the full-screen map (`map.rs`) |
| `src/cheats.rs` | Typed cheat codes: the rolling buffer, the words and their effects |
| `src/debug.rs` | Scripted checks (below) |

## Checks

```sh
cargo test       # chunk of a point, chunks needed and kept for a view, ground tiles without seams, every static thing in exactly one chunk, the cover past the tallest sprite, parked cars and traffic and pedestrians spawned around the player, stacking, physics, AI routing and stop lines, police sight, last known position and search, quiet thefts, heat cooling, layout, districts, landmarks, water, sinking and swimming, projection, hitscan, sound, radio loops, GPS, the map, cheat codes, roadblocks, searchlight, rockets, grenades, caches, thrown bodies, contacts and job chains, every job's state machine, the island generator (coast, roads, bridges, harbour, quays, quarters, placement)
cargo clippy --all-targets
SINDICATE_SCREENSHOT=shot.png cargo run                         # renders offscreen, saves, quits
SINDICATE_DEMO=drive SINDICATE_SHOT_AT=6 SINDICATE_SCREENSHOT=shot.png cargo run   # steal a car, drive in circles
SINDICATE_DEMO=shoot SINDICATE_SHOT_AT=14 SINDICATE_SCREENSHOT=shot.png cargo run  # gunfight with the police
SINDICATE_DEMO=sort SINDICATE_SHOT_AT=2 SINDICATE_SCREENSHOT=shot.png cargo run    # people around one building, to check occlusion
SINDICATE_ZCHECK=1 SINDICATE_DEMO=sortall SINDICATE_SORT_RUN=1 cargo run   # crowd everywhere, the player swept across the city; logs anyone drawn over a building that should hide them
SINDICATE_DEMO=stream cargo run                                          # drive round the whole city and back at top speed; logs chunk loads, unloads, late chunks and frame times, then quits
SINDICATE_DEMO=stream SINDICATE_ZOOM_OUT=1 SINDICATE_SHOT_AT=12 SINDICATE_SCREENSHOT=shot.png cargo run   # the same, zoomed all the way out, captured mid-drive
SINDICATE_WINDOW=1280x1010 cargo run                                     # open a window of that size
SINDICATE_DEMO=wreck SINDICATE_SHOT_AT=4.6 SINDICATE_SCREENSHOT=shot.png cargo run   # dents, smoke, a car burning and blowing up
SINDICATE_DEMO=boxin cargo run                                           # sit in a car while wanted; the police box you in
SINDICATE_DEMO=escape SINDICATE_SHOT_AT=3.6 SINDICATE_SCREENSHOT=shot.png cargo run   # steal a car in sight of a patrol (one star), lose it round corners, deliver to Vera (logged)
SINDICATE_DEMO=gear SINDICATE_SHOT_AT=3.55 SINDICATE_SCREENSHOT=shot.png cargo run   # pick up a downed officer's gear, switch with Q, fire
SINDICATE_DEMO=story cargo run                                           # reads Vera's lines, presses E next to her for each job, does her first three (logged)
SINDICATE_DEMO=missions cargo run                                        # every contact job on autopilot (logged): chase, defend, getaway, bomb blown then redone, the finale
SINDICATE_DEMO=missions SINDICATE_MISSION=defend SINDICATE_SHOT_AT=9.5 SINDICATE_SCREENSHOT=shot.png cargo run   # one job only: chase|defend|getaway|bomb|finale
SINDICATE_DEMO=missions SINDICATE_MISSION=chase SINDICATE_LINE_SECS=1.5 SINDICATE_SHOT_AT=12.2 SINDICATE_SCREENSHOT=shot.png cargo run   # Marta's lines held for a capture
SINDICATE_DEMO=heli SINDICATE_SHOT_AT=7 SINDICATE_SCREENSHOT=shot.png cargo run    # five stars: a roadblock ahead, the helicopter's searchlight (logged)
SINDICATE_DEMO=boom SINDICATE_SHOT_AT=4.9 SINDICATE_SCREENSHOT=shot.png cargo run  # rocket into a parked car, grenade into a crowd, helicopter shot down, a cache taken (logged)
SINDICATE_DEMO=harbour SINDICATE_SHOT_AT=3.3 SINDICATE_SCREENSHOT=shot.png cargo run   # drive off the quay: the car sinks, you swim back and climb out (logged)
SINDICATE_DEMO=tour cargo run                                            # stands at each district and landmark in turn (logged)
SINDICATE_DEMO=tour SINDICATE_SPOT=cranes SINDICATE_SHOT_AT=3 SINDICATE_SCREENSHOT=shot.png cargo run   # one spot: glasshill|kettle|lantern|docks|cranes|mast|hall|tower|cut
SINDICATE_DEMO=map SINDICATE_SHOT_AT=4 SINDICATE_SCREENSHOT=shot.png cargo run     # police out, then M: the full-screen map (logged)
SINDICATE_DEMO=cheats SINDICATE_SHOT_AT=6 SINDICATE_SCREENSHOT=shot.png cargo run  # types every cheat word, logs health, heat, cash, ammo and burning cars after each
SINDICATE_DEMO=islandplan cargo run                                      # the planned island's plan to /tmp/island_plan.png (SINDICATE_PLAN_UNITS world units per pixel, default 6), with generation time and counts
```
