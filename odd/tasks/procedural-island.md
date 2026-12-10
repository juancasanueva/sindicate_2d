# Procedural island

Objective: grow the city into a fixed, seeded procedural island (~25×25 blocks) with water all around, built on chunk streaming so the map no longer has to be baked whole at startup.
Branch: feat/procedural-island (from main c6defe3) · Delivery: ask before push/merge · Test runner: `cargo test` · Architecture: README.md, odd/tasks/stacked-city-prototype.md (history).

## Specs

- S1 (L1): "How can we make it so that you almost never run out of map? provedurally generated? can we altually map a real city? watter all arounf the edges?" → chosen: "Procedural island (recommended)" — "Chunk streaming first, then a seeded island ~25×25 blocks with coastline, water all around, districts by geography."
- S2 (L2): Size: "~25×25 blocks (Recommended)" — "About 7× today's area; a few minutes to drive across."
- S3 (L2): Seed: "One fixed island (Recommended)" — "One tuned seed; contacts, landmarks and jobs always in known places."
- S4 (L2): Coast: "Bridges to a smaller islet" — "A second land mass reached by one or two bridges."; "Harbour basin with the docks" — "Cutwater Docks moves to a sheltered bay on the coast."; "Shore road around the island" — "A ring road along most of the coastline."
- S5 (L2): "Yes, start with chunk streaming" — "Track it as a feature and work through it in reviewable commits."
- S6 (design, L3): layout data (roads, building rects, walls, water, districts) stays global and pure; only drawn things stream by chunk around the player (ground tiles, building/prop/landmark sprites and reflections, parked cars); traffic and pedestrians are spawned near the player instead of city-wide. Every existing system keeps working (z-order ZCHECK 0, missions, contacts, caches, police, helicopter, harbour sinking, minimap, full map M). Boundary: our own geography; no copy of the reference game's island (no lighthouse, beach pier, roundabout).

## Tasks

- [x] T1 S5,S6 worker: chunk streaming at today's map size (behaviour unchanged). Commits 91b43a5, 3fc0e7a (verifier fix), fb2d72b (review fixes).
- [ ] T2 S1-S4 worker: island layout generator (pure, tested): ~25×25 block grid with a coastline mask, water all around, harbour basin for the docks, shore road, islet with bridges; districts by geography; landmarks, contacts, caches, garage re-placed by rules on the fixed seed. Commit: pending.
- [ ] T3 S1-S6 worker: switch the game to the island: water/coast rendering and sinking on every shore, bridges drivable, minimap and full map over the island, police/traffic/missions over the larger map; demos and README. Commit: pending.

## Log

- L1 (2026-12-10): "lets talsk about the map. How can we make it so that you almost never run out of map? provedurally generated?  can we altually map a real city? watter all arounf the edges? lets discuss the options" → options table (bigger fixed city, endless procedural, procedural island, OpenStreetMap real city); user chose "Procedural island (recommended)". Scale note: 1 world unit ≈ 20 cm, today's city is ~320 m across.
- L2 (2026-12-10): answers: size "~25×25 blocks (Recommended)"; seed "One fixed island (Recommended)"; coast "Bridges to a smaller islet, Harbour basin with the docks, Shore road around the island" (not the inland canal); "Yes, start with chunk streaming".
- L3: design decision S6 (data global, drawing streamed). Today the ground (~20M px), every building and the minimap are baked once at startup; 25×25 would be ~7× that.
- L4 (2026-12-10): T1 done. Screen-aligned 256 px chunks (deviation from world-aligned: fits the 45° view), COVER (160,320) px, PREFETCH 256 + one zoom step out, async bakes (IN_FLIGHT 6) with an all-core fallback for late needed chunks. Ground tiles byte-identical to the old whole image. Startup ~0.51 s → ~0.14 s, RSS ~1.25 GB → ~0.63 GB. Risk item 3: independent verify passed (tour captures identical, story/harbour same, traffic/ped density comparable, escape 0/5 base vs 2/5 candidate = random variation from parked-car paint no longer using GameRng); its parked-car advisory fixed in 3fc0e7a (abandoned cars cleared, damage remembered per spot). Native review review-74ec17f8431324c7 approved (15 advisories); fixed in fb2d72b: parking sized from the widest view (big windows), blocked spots retry, streaming ordered after camera::follow, queued bakes dropped and redone instead of block_on, prefetch covers one zoom step out, per-chunk bake times, demos derived from GRID. 266 tests, ZCHECK 0. Last stream run: late 0, slowest frame 41.6 ms (2 frames > 33 ms) with 121 chunks loaded — watch at island size. Minimap BaseMap is still whole-city (~0.8 s est. at 25×25): T3 should tile it. Left: R3-003 no system-level streaming test, R3-005 COVER bound only partly proved.
