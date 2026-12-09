Objective: original top-down night-city crime game (genre of "Rainy Corner", not a copy) in Rust + Bevy 0.20 with sprite-stacked art.
Branch: feat/stacked-city-prototype · Delivery: ask-on-risk · Test runner: `cargo test`

## Specs

- S1 (L1): "I want to make a 2d game like this one: https://frostpunchgames.itch.io/rainy-corner using 2d stacked-sprites and in Rust with Bevy"
- S2 (L2): Slice art source: "Procedural (Recommended)" — voxel models generated in Rust at startup, sliced into sheets.
- S3 (assumption): Genre features taken from the reference page: walk, steal/drive cars with weight and handbrake, traffic, heat with police pursuit, jobs for cash, rainy neon night mood. Original names, characters and premise.
- S5 (L7): "make thew camera angle similar to https://frostpunchgames.itch.io/rainy-corner" — reference screenshot: streets diagonal (~30° on screen both ways), low tilt, close zoom.
- S6 (L9): "make it more like the rainy corner game" → chosen: "Detail & scale" — bigger, more detailed car and person models, street props (traffic lights, palm trees, bins, signs). Boundary: genre and feel only; no copying of its characters, story, setting, HUD layout or CRT/tilt-shift look.
- S7 (L9): "Street life" — pedestrians on sidewalks, traffic stops at traffic lights, honking, people react to carjackings and crashes.
- S8 (L9): "Action" — on-foot shooting (click), player health, police get out and shoot back, ragdoll-style knockdowns.
- S9 (L9): "HUD & mood" — health and heat bars, minimap with GPS distance, job prompt box, warmer amber-and-blue grade; our own layout and styling.
- S10 (L18): "Wet streets" — mirror-like reflections of buildings, lamps and neon in the wet asphalt, puddle ripples, more neon signs on buildings.
- S11 (L18): "Car damage" — crashes dent and smoke cars, wrecks catch fire and explode, police ram and box the player in.
- S12 (L18): "Weapons & gear" — several weapons switched with Q, ammo, body armour, guns dropped by downed police.
- S13 (L18): "Story & dialogue" — an original contact gives jobs in dialogue boxes (Space to continue), a debt to pay off, jobs told as a short story. Boundary: original names, characters, setting and story; nothing taken from the reference's premise.
- S14 (L23): "Mission variety" — "New kinds of jobs instead of only stealing cars: chase down a car and grab what it drops, a timed getaway, defend a spot against waves of attackers, a car that must stay above a speed, and a final job that combines them." Boundary: original contacts, story and job framing; mechanics only.
- S15 (L23): "Top-heat escalation" — "At the highest heat levels police set up roadblocks and send a helicopter whose searchlight tracks you, so losing them gets harder."
- S16 (L23): "Explosives & ragdolls" — "Rocket launcher and grenades, and people knocked down by blasts or cars tumble with simple physics instead of a fixed fallen pose."
- S17 (L23): "City & systems" — "Several contacts at their own corners, districts with landmarks and water (cars sink), a full-screen map (M), radio stations (N), and typed cheat codes." Boundary: our own districts, landmarks, station names and cheat words; no CRT look.
- S4 (assumption, from stacked-sprite skill): rotate→squash→lift per slice, nearest sampling, lift round(z*spacing), sort whole stacks by ground y, whole-pixel positions, outline once on the finished stack, static stacks baked once.

## Design

- World units = pixels, y-up. Screen mapping: rotate by YAW = -45°, then `screen = round(cx, cy * SQUASH)`, SQUASH = 0.6; depth from camera-space y.
- Stacks rasterized on CPU into an `Image` (inverse mapping, no holes); cars re-rasterize when their turn changes; buildings/lamps baked once.
- PPU = 2 screen px per world unit (art at 2x voxels; physics in world units). Camera: integer zoom (default 2, 1..3) with nearest filtering. WASD on foot is screen-relative.

## Tasks

- [x] T1 S2,S4 inline: stacking core (voxel model → slice sheet → raster + outline) with tests. Commit 5f563da.
- [x] T2 S1,S3 inline: city layout, ground image, buildings, lamps. Layout in 5f563da, spawning in the game-layer commit.
- [x] T3 S3 inline: car physics + player on foot + enter/exit + camera. Physics in 5f563da, systems in the game-layer commit.
- [x] T4 S3 inline: traffic AI, heat, police, jobs, HUD. Routing in 5f563da, systems in the game-layer commit.
- [x] T5 S1 inline: rain, light pools, headlights, vignette. Game-layer commit.
- [x] T6 S5 inline: 45° yaw, squash 0.6, zoom 4; ground and marker drawn through the inverse projection; buildings baked turned with exact screen rects.

- [x] T7 S6 inline: pixels-per-unit 2 in the projection; detailed car (sedan, van, taxi, police), person (walk frames, downed frame), lamps; props (traffic lights, palms, bins, hydrants).
- [x] T8 S7 inline: traffic-light cycle + AI stop lines; sidewalk pedestrians; panic reactions; synthesized horn/rain/siren audio.
- [x] T9 S8 inline: health, hitscan shooting, police officers on foot, knockdowns, going down + respawn.
- [x] T10 S9 inline: bars, rotated minimap + GPS distance, job box, color grade + bloom.

- [x] T11 S10 inline: reflections in wet asphalt, puddle ripples, neon signs. Commit: see L19.
- [x] T12 S11 inline: car health, dents/smoke/fire/explosion, police ramming and boxing in. Commit: see L20.
- [x] T13 S12 inline: weapon set with Q, ammo, armour, pickups from downed police. Commit: see L21.
- [x] T14 S13 inline: contact, dialogue box with Space, debt, story-told jobs. Commit: see L22.

- [x] T15 S15 worker (context backstop): roadblocks at 4+ stars, helicopter with a tracking searchlight at 5 stars that keeps heat from cooling. Commit ece0949.
- [x] T16 S16 worker (context backstop): rocket launcher and grenades (projectiles, explosions not tied to a car), weapon caches; airborne tumbling bodies. Commit 11e865e.
- [ ] T17 S14,S17 inline: contacts at their own corners (E to talk), new job kinds (chase + drop, timed getaway, defend waves, speed bomb, finale), job failure and retry. Commit: pending.
- [ ] T18 S17 inline: districts, landmarks, harbour water where cars sink. Commit: pending.
- [ ] T19 S17 inline: full-screen map (M), synthesized radio stations (N), typed cheat codes. Commit: pending.

## Log

- L1 (2026-12-04): "I want to make a 2d game like this one: https://frostpunchgames.itch.io/rainy-corner using 2d stacked-sprites and in Rust with Bevy"
- L2 (2026-12-04): art source answer: "Procedural (Recommended)".
- L3: Bevy 0.20.1 is current on crates.io; API read from registry source, not memory.
- L4: Window screenshots are black in this environment (even a bare red clear color), so `debug.rs` renders the main camera to an offscreen image for captures. Verified frames: walking, driving (front, headlights and beam aligned), and a police chase at 2 stars.
- L5: Bug found visually: squash 0.75 dropped the front slice row, so building facades lost their windows. Fixed by aligning the lowest slice edge to the pixel grid. RED test `squash_never_drops_the_front_wall` (depth 17: 0 px) → GREEN.
- L6: Next ideas (not requested): pedestrians on sidewalks, sound, more job types, on-foot shooting, tuning police difficulty.
- L7 (2026-12-04): "make thew camera angle similar to https://frostpunchgames.itch.io/rainy-corner" (user attached a gameplay screenshot).
- L8: T6 verified: 49 tests (diagonal streets, round trip, depth band, turn mapping, flat diamond marker), clippy clean, offscreen frames walking and driving (front, taillights and beam aligned). Squash kept at 0.6, not 0.58, per the roofs-get-thin limit.
- L9 (2026-12-04): "make it more like the rainy corner game" → user picked all four areas: "Detail & scale, Street life, Action, HUD & mood".
- L10: T7 verified: 55 tests (car footprints, headlights front, person poses differ, one signal lamp lit per frame, signal axes never both green, props/signals on sidewalks), clippy clean, offscreen frames walking and in a chase. Buildings use solid voxel cores; ground and buildings baked on all cores via `util::par::par_map`.
- L11: T8 verified: 67 tests (stop on red before the line, yellow commit distance, no signals on edge roads, braking never accelerates, sidewalk ring closed and off roads/buildings, WAV header, sounds in range, loops seamless). Traffic queues behind traffic up to 12 s, honks at the player after 1 s. Offscreen frame shows walkers and a car held at a red light. Audio needs the bevy `wav` feature; not audible in this environment, only checked by tests.
- L12: T9 verified: 74 tests (ray hits nearest target, walls stop bullets, behind/out-of-range safe, officer aim falls off, health clamps, clinic bill within wallet). `SINDICATE_DEMO=shoot` run: bystanders knocked down, heat 5, officers deploy and shoot, player went down and was patched up (logged). Fixed: deployed cruisers now count toward the dispatch quota (pile-up); no on-foot arrests at armed heat (shootout instead).
- L13: T10 verified: 79 tests (GPS route axis-aligned along roads, minimap pixel/world round trip with up = screen up, cash separators, building side rule). Offscreen frames: status panel, job box, rotated minimap with route and `GPS 60 m`, flashing heat pips. First grade (temperature 0.06, exposure 0.15) crushed green (roof (48,52,67) -> (54,20,53)); neutral grade measured clean, final grade is saturation-only. Found while checking: people beside big buildings drew over roofs (single-point depth); fixed by ordering against the wall they are past, checked with the deterministic `SINDICATE_DEMO=sort` frame.
- L14 (2026-12-04): "the z order is not correct. some people are shown though the buildings"
- L15: Reproduced with `SINDICATE_DEMO=sort` (tall building, magenta probes that must be hidden): a probe beside the south-west corner drew over the wall. Causes: only the feet were tested against the building's screen box, and the two side corners fell back to single-point depth. Fix: overlap test on the whole sprite box, exact rule (in front only past the south or east wall), depth placed between the buildings it must sit over and under. Also fleeing people ran into the 6-unit alleys between a block's buildings and looked like they stood on low roofs; walls are now one rect per block. 82 tests; sort demo and drive/shoot frames clean.
- L16 (2026-12-04): "i still see some persons that to do have the correct z because they show through buildings when they sould be hidden because theya are behind" / "its not the fade" (screenshot: people standing on roofs).
- L17: Cause: the relaunched game was a stale binary (`cargo test`/`clippy` after the alley change don't relink `target/debug/sindicate`), so alleys were still open; people in the gaps between a block's buildings show over the lower roof. Proof: `SINDICATE_ZCHECK` (validated: 217 reports with sorting off) found 0 errors on the current build with a crowd on every sidewalk, running, in a live window and in drive/shoot runs; reopening alleys reproduced people on roof edges, closing them removed it. Always `cargo build` before launching.
- L18 (2026-12-04): "it works!" (z-order fix 74ab71a). Then: "make it more like the rainy corner game" → user picked all four: "Wet streets, Car damage, Weapons & gear, Story & dialogue". Route: inline, one unit after another (shared HUD, game and combat files make parallel writers collide; one target dir).
- L19: T11 verified: 89 tests (mirrored stack hangs below the ground point with the top slice lowest; wetness puddle > road > sidewalk > 0 = block; reflections fade with distance, lights brightest, dry ground shows nothing; ripples hollow and squashed, grow then vanish; neon signs only on the south and east walls). Offscreen frames: lit windows smear down the road in front of buildings, puddles ring under rain, upright neon signs on facades. Static stacks only (buildings, lamps, props); cars and people have no reflection yet.
- L20: T12 verified: 95 tests (model frame front/right; a dent changes only the hit side and deeper hits reach further; a wreck is dark with dead lights; blast falloff; a moving player is rammed where they are heading; a stopped one is boxed in front, back and both sides, police stop on the spot; explosion sound in range and quiet at both ends). `SINDICATE_DEMO=wreck` frames: scuffed dents, engine smoke, a car burning, its blast setting off the smoking van next to it, a charcoal wreck. `SINDICATE_DEMO=boxin` frame: police cars at the front and back of the parked van, rammed on the way in. First pass looked wrong and was tuned: flames read as white sparkles, wreck was olive, dents were invisible dark specks.
- L21: T13 verified: 101 tests (armour soaks two thirds until it runs out; shots use ammo until empty; Q cycles the weapons carried; pickups never pass a weapon's maximum; pellets fan within the spread and a shotgun spreads; officers always drop a gun, a vest about a third of the time). `SINDICATE_DEMO=gear` frame: a downed officer's gun and vest on the street, then the HUD shows the armour bar at half and `SHOTGUN 10` after a switch and a shot. Weapons: pistol (start, 36 rounds), SMG, shotgun (6 pellets). Armour lives in `Health`, so every damage source goes through it.
- L22: T14 verified: 107 tests (payouts clear the debt before the wallet and the ending plays once; jobs run any car, clean car, torch, cop car, then repeat any car; an outro is followed by the next intro; Vera takes only the car the job asks for; clean cars pay half again; Space walks through the lines then closes). Offscreen frame: opening line in the dialogue box, job box "You owe Vera $5,000". `SINDICATE_DEMO=story` log: opening, any car paid $414, clean car $607, torch target burnt $900, debt $3,079 at the cop-car job. Story is original: Vera Kask's body shop, a sunk tow truck, $5,000.
- L23 (2026-12-10): "make the game more like Rainy Corner https://frostpunchgames.itch.io/rainy-corner" → user picked all four: "Mission variety, Top-heat escalation, Explosives & ragdolls, City & systems". Branch feat/rainy-pass-3 from main 0c5cf14. Route: inline, one unit after another (shared story/jobs/combat/HUD files).
- L24: T15 verified by the parent: 120 tests, clippy clean, `SINDICATE_DEMO=heli` log (roadblock two cruisers across the eastbound road ~370 ahead; helicopter called in 500 away; spot reaches the stopped van) and frame /tmp/t15_verify.png (helicopter with rotor, bluish searchlight pool on the van, roadblock cruisers flashing ahead). Heat cooling extracted unchanged into `Heat::tick(dt, seen)`, pinned by a test. Roadblocks 280-480 ahead (250 was on screen). RDD assess: medium, review not due. Slice boundary: ece0949 alone is ~580 authored lines (over the ~400 guide; one behavior).
- L25: T16 verified by the parent: 138 tests, clippy clean, `SINDICATE_DEMO=boom` log (rocket hit a car, grenade thrown 86 and went off after landing) and aftermath frame /tmp/t16_v4.9.png (bodies down around the blast, wreck smoking, HUD `GRENADES 5`); worker frames show the rocket streak, airborne flail pose with shadows, and the helicopter shot down. `Explosion.car` is now `Option<Entity>`; car explosions go through the shared `Blasts::set_off` with no heat (wreck demo re-run by the worker). 7 caches on block south sides, restock after 60 s. RDD assess: medium, not due.
