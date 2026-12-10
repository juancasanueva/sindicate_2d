use std::sync::OnceLock;

use bevy::math::{IVec2, Rect, Vec2};

use super::*;
use crate::city::layout::{BLOCK, BuildingKind, CityLayout, Dir, Landmark, LandmarkKind, PropKind, ROAD_HALF, SIDEWALK};
use crate::vehicle::physics::{CIRCLE_RADIUS, circle_vs_rect};

fn island() -> &'static IslandLayout {
    static ISLAND: OnceLock<IslandLayout> = OnceLock::new();
    ISLAND.get_or_init(|| IslandLayout::generate(ISLAND_SEED))
}

fn walls() -> &'static Vec<Rect> {
    static WALLS: OnceLock<Vec<Rect>> = OnceLock::new();
    WALLS.get_or_init(|| island().walls())
}

const N4: [IVec2; 4] = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];

/// The land blocks 4-connected to `start`.
fn landmass(plan: &IslandPlan, start: IVec2) -> Vec<IVec2> {
    let mut seen = vec![start];
    let mut i = 0;
    while i < seen.len() {
        for n in N4.map(|d| seen[i] + d) {
            if plan.is_land(n) && !seen.contains(&n) {
                seen.push(n);
            }
        }
        i += 1;
    }
    seen
}

fn samples(rect: Rect, n: i32) -> impl Iterator<Item = Vec2> {
    (0..=n).flat_map(move |i| (0..=n).map(move |j| rect.min + rect.size() * Vec2::new(i as f32, j as f32) / n as f32))
}

fn solid(p: Vec2) -> bool {
    walls().iter().any(|w| w.contains(p))
}

#[test]
fn the_same_seed_gives_the_same_island() {
    let (a, b) = (IslandLayout::generate(ISLAND_SEED), island());
    assert_eq!(a.plan, b.plan);
    assert_eq!(a.sites, b.sites);
    assert_eq!(a.contacts, b.contacts);
    let (a, b) = (&a.city, &b.city);
    assert_eq!(a.buildings, b.buildings);
    assert_eq!(a.landmarks, b.landmarks);
    assert_eq!(a.lamps, b.lamps);
    assert_eq!(a.props, b.props);
    assert_eq!(a.signals, b.signals);
    assert_eq!(a.parking, b.parking);
    assert_eq!(a.caches, b.caches);
    assert_eq!((a.garage_rect, a.garage_drop, a.player_start), (b.garage_rect, b.garage_drop, b.player_start));
    assert_eq!(a.walls(), b.walls());
    // Another seed is another island.
    assert!(IslandPlan::generate(ISLAND_SEED + 1).land_blocks().ne(island().plan.land_blocks()), "another seed, the same coast");
}

#[test]
fn the_island_is_about_25_blocks_a_side_with_water_all_around() {
    let plan = &island().plan;
    let mainland: Vec<IVec2> = plan.land_blocks().filter(|&b| !plan.islet.contains(b)).collect();
    // About 7 times today's 81 blocks, inside a 25x25 square, filling most of it.
    assert!((420..=600).contains(&mainland.len()), "{} mainland blocks", mainland.len());
    let min = mainland.iter().copied().reduce(IVec2::min).unwrap();
    let max = mainland.iter().copied().reduce(IVec2::max).unwrap();
    let span = max - min + 1;
    assert!(span.cmple(IVec2::splat(ISLAND_BLOCKS)).all() && span.cmpge(IVec2::splat(ISLAND_BLOCKS - 3)).all(), "spans {span}");
    // Every block on the map's edge is open sea, and so is the ring inside it.
    for b in plan.blocks().iter() {
        let edge = b.x < MARGIN || b.y < MARGIN || b.x >= plan.size.x - MARGIN || b.y >= plan.size.y - MARGIN;
        if edge {
            assert!(!plan.is_land(b), "land at the map's edge {b}");
            assert!(plan.is_water(Blocks { min: b, max: b + 1 }.world().center()), "{b} is not open water");
        }
    }
}

#[test]
fn the_land_is_one_island_and_one_islet_without_lakes_spurs_or_corner_joins() {
    let plan = &island().plan;
    let main = landmass(plan, plan.land_blocks().find(|&b| !plan.islet.contains(b)).unwrap());
    let islet = landmass(plan, plan.islet.min);
    assert_eq!(main.len() + islet.len(), plan.land_blocks().count(), "land outside the island and the islet");
    assert!(islet.iter().all(|&b| plan.islet.contains(b)) && islet.len() as i32 == ISLET * ISLET, "the islet is its own square");
    assert!(main.iter().all(|&b| !plan.islet.contains(b)));
    // All water reaches the open sea (no lakes; the harbour too).
    let mut sea = vec![IVec2::ZERO];
    let mut i = 0;
    while i < sea.len() {
        for n in N4.map(|d| sea[i] + d) {
            if plan.blocks().contains(n) && !plan.is_land(n) && !sea.contains(&n) {
                sea.push(n);
            }
        }
        i += 1;
    }
    assert_eq!(sea.len() + plan.land_blocks().count(), (plan.size.x * plan.size.y) as usize, "a lake");
    for b in plan.blocks().iter() {
        let land_around = N4.iter().filter(|&&d| plan.is_land(b + d)).count();
        if plan.is_land(b) {
            assert!(land_around >= 2 || plan.islet.contains(b), "{b} is a one-block spur");
        } else if !plan.is_harbour(b) {
            assert!(land_around <= 2, "{b} is a one-block inlet");
        }
        // No strip of land or channel of water one block wide outside the harbour.
        if !plan.is_harbour(b) && !plan.blocks().iter().any(|h| plan.is_harbour(h) && (h - b).abs().max_element() <= 1) {
            for d in [IVec2::X, IVec2::Y] {
                let (here, a, c) = (plan.is_land(b), plan.is_land(b + d), plan.is_land(b - d));
                assert!(!(a == c && a != here), "{b} is one block wide");
            }
        }
        let [sw, se, nw, ne] = [b, b + IVec2::X, b + IVec2::Y, b + IVec2::ONE].map(|c| plan.is_land(c));
        assert!(!(sw == ne && se == nw && sw != se), "land meets only at a corner at {b}");
    }
}

#[test]
fn roads_border_land_and_never_end_in_the_sea() {
    let plan = &island().plan;
    let segments = plan.segments();
    assert!(segments.iter().any(|s| s.kind == RoadKind::Shore) && segments.iter().any(|s| s.kind == RoadKind::Street));
    for s in &segments {
        let [a, b] = s.sides();
        match s.kind {
            RoadKind::Street => assert!(plan.is_land(a) && plan.is_land(b)),
            RoadKind::Shore => assert!(plan.is_land(a) != plan.is_land(b)),
            RoadKind::Bridge => assert!(!plan.is_land(a) && !plan.is_land(b)),
        }
    }
    // Every land block is ringed by roads; no node is a dead end.
    for b in plan.land_blocks() {
        assert!(plan.road(b, Dir::East).is_some() && plan.road(b, Dir::North).is_some());
        assert!(plan.road(b + IVec2::ONE, Dir::West).is_some() && plan.road(b + IVec2::ONE, Dir::South).is_some());
    }
    for node in (Blocks { min: IVec2::ZERO, max: plan.size + 1 }).iter() {
        assert_ne!(plan.degree(node), 1, "a road ends at {node}");
    }
    // The shore road: segments along the coast, more than the bridges.
    let shore = segments.iter().filter(|s| s.kind == RoadKind::Shore).count();
    assert!(shore > 100, "{shore} shore segments");
}

#[test]
fn every_road_is_connected_over_the_bridges() {
    let plan = &island().plan;
    let start = plan.land_blocks().next().unwrap();
    let mut seen = vec![start];
    let mut i = 0;
    while i < seen.len() {
        for d in Dir::ALL {
            if plan.road(seen[i], d).is_some() {
                let n = seen[i] + d.vec().as_ivec2();
                if !seen.contains(&n) {
                    seen.push(n);
                }
            }
        }
        i += 1;
    }
    let nodes = (Blocks { min: IVec2::ZERO, max: plan.size + 1 }).iter().filter(|&n| plan.degree(n) > 0).count();
    assert_eq!(seen.len(), nodes, "some roads can't be reached");
}

#[test]
fn two_straight_bridges_join_the_islet_to_the_island_over_water() {
    let island = island();
    let plan = &island.plan;
    assert_eq!(plan.bridges.len(), 2);
    for bridge in &plan.bridges {
        assert!(bridge.horizontal() && bridge.from.x < bridge.to.x);
        assert!(bridge.to.x - bridge.from.x == STRAIT, "a short span");
        // It leaves the main island's shore road and lands on the islet's.
        let ends = |n: IVec2| [n, n - IVec2::X, n - IVec2::Y, n - IVec2::ONE];
        assert!(ends(bridge.from).iter().any(|&b| plan.is_land(b) && !plan.islet.contains(b)));
        assert!(ends(bridge.to).iter().any(|&b| plan.islet.contains(b)));
        assert_eq!(plan.road(bridge.from, Dir::West), Some(RoadKind::Street), "it carries on into a street");
        assert_eq!(plan.road(bridge.to, Dir::East), Some(RoadKind::Street), "it carries on into a street");
        // Straight over water: every segment between is a bridge, every node between only carries it.
        for x in bridge.from.x..bridge.to.x {
            assert_eq!(plan.road(IVec2::new(x, bridge.from.y), Dir::East), Some(RoadKind::Bridge));
        }
        for x in bridge.from.x + 1..bridge.to.x {
            assert_eq!(plan.degree(IVec2::new(x, bridge.from.y)), 2);
        }
        // The deck is road, with water right past both railings.
        let deck = bridge.deck();
        let over = Rect::new(bridge.from.x as f32 * BLOCK + SHORE + 2.0, deck.min.y, bridge.to.x as f32 * BLOCK - SHORE - 2.0, deck.max.y);
        for p in samples(over, 10) {
            assert!(plan.on_road(p) && !plan.is_water(p), "{p} off the deck");
            for side in [Vec2::Y, Vec2::NEG_Y] {
                let past = Vec2::new(p.x, deck.center().y) + side * (BRIDGE_HALF + 1.0);
                assert!(plan.is_water(past), "no water past the railing at {past}");
            }
        }
        // Railings are walls: a car on the deck can't leave it sideways.
        for rail in bridge.rails() {
            assert!(island.city.barriers.contains(&rail) && walls().contains(&rail));
        }
        for p in samples(over, 10) {
            for side in [1.0, -1.0] {
                let car = Vec2::new(p.x, deck.center().y + side * (ROAD_HALF + CIRCLE_RADIUS - 2.0));
                assert!(walls().iter().any(|w| circle_vs_rect(car, CIRCLE_RADIUS, *w).is_some()), "nothing stops a car at {car}");
            }
        }
    }
    // Two separate crossings.
    assert!((plan.bridges[0].from.y - plan.bridges[1].from.y).abs() >= 2);
}

#[test]
fn the_harbour_basin_is_sheltered_with_a_narrower_entrance() {
    let plan = &island().plan;
    let (basin, entrance) = (plan.basin, plan.entrance);
    assert!(basin.size().cmpge(IVec2::new(4, 3)).all(), "{:?}", basin.size());
    assert!(entrance.size().x < basin.size().x, "the entrance is narrower than the basin");
    assert!(entrance.min.x > basin.min.x && entrance.max.x < basin.max.x && entrance.max.y == basin.min.y);
    for b in basin.iter().chain(entrance.iter()) {
        assert!(!plan.is_land(b));
    }
    // Land on the west, north and east sides; on the south only the entrance is open.
    for y in basin.min.y..basin.max.y {
        assert!(plan.is_land(IVec2::new(basin.min.x - 1, y)) && plan.is_land(IVec2::new(basin.max.x, y)));
    }
    for x in basin.min.x - 1..=basin.max.x {
        assert!(plan.is_land(IVec2::new(x, basin.max.y)), "open to the north at {x}");
    }
    for x in basin.min.x..basin.max.x {
        let b = IVec2::new(x, basin.min.y - 1);
        assert_eq!(plan.is_land(b), !entrance.contains(b), "{b}");
    }
    // The entrance channel is flanked by land up to the open sea.
    let sea_y = (0..entrance.max.y).rev().find(|&y| !plan.is_land(IVec2::new(entrance.min.x - 1, y)) && !plan.is_land(IVec2::new(entrance.max.x, y))).unwrap();
    let length = entrance.max.y - (sea_y + 1);
    assert!(length >= 2, "the channel is {length} blocks long");
    // Wide open water inside: barges float clear of every quay.
    for &barge in &island().city.barges {
        assert!(basin.world().contains(barge));
        for d in [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y] {
            assert!(plan.is_water(barge + d * 90.0), "barge at {barge} too near a quay");
        }
    }
}

#[test]
fn quays_line_every_coast_and_are_open_to_the_water() {
    let island = island();
    let plan = &island.plan;
    for b in plan.land_blocks() {
        for d in N4 {
            let w = b + d;
            if plan.is_land(w) {
                continue;
            }
            // From the shore road over the quay: dry; past the quay edge: water.
            let line = (b.as_vec2() + 0.5 + d.as_vec2() * 0.5) * BLOCK;
            let out = d.as_vec2();
            let across = Vec2::new(out.y, out.x);
            for t in [-0.3, 0.0, 0.3] {
                let at = line + across * t * BLOCK;
                for depth in [0.0, ROAD_HALF + 1.0, SHORE - 1.0] {
                    assert!(!plan.is_water(at + out * depth), "water on the quay at {}", at + out * depth);
                }
                assert!(plan.on_quay(at + out * (SHORE - 4.0)), "no quay at {}", at + out * (SHORE - 4.0));
            }
            // Off-centre the quay may turn a corner; mid-block the water starts right at its edge.
            assert!(plan.is_water(line + out * (SHORE + 1.0)), "no water past the quay at {}", line + out * (SHORE + 1.0));
            // Open, like today's Cut: from the road over the quay edge, nothing solid between the bollards.
            let lane = (-8..=8).map(|k| line + across * k as f32 * 8.0).find(|&s| {
                let mut free = true;
                let mut depth = 0.0;
                while depth < SHORE + 20.0 {
                    free &= walls().iter().all(|w| circle_vs_rect(s + out * depth, CIRCLE_RADIUS, *w).is_none());
                    depth += 2.0;
                }
                free && plan.on_road(s)
            });
            let crane_quay = d == IVec2::NEG_Y && plan.basin.contains(w);
            assert!(lane.is_some() || crane_quay, "the quay of {b} towards {d} is walled off");
        }
    }
    // Land blocks are never water; the water is never on a road (bridges are road over it).
    for b in plan.land_blocks() {
        assert!(samples(Blocks { min: b, max: b + 1 }.world(), 4).all(|p| !plan.is_water(p)));
    }
    for r in plan.water_rects() {
        assert!(samples(r.inflate(-0.01), 4).all(|p| plan.is_water(p) && !plan.on_road(p)), "{r:?}");
    }
    // The merged rectangles cover all of the open water.
    let rects = plan.water_rects();
    for b in plan.blocks().iter() {
        for p in samples(Blocks { min: b, max: b + 1 }.world().inflate(-0.5), 6) {
            assert_eq!(plan.is_water(p), rects.iter().any(|r| r.contains(p)), "{p}");
        }
    }
    // People on foot can't walk into the water.
    let foot = island.foot_walls();
    for r in plan.water_rects() {
        assert!(foot.contains(&r));
    }
}

#[test]
fn quarters_cover_the_land_by_geography() {
    let plan = &island().plan;
    let glass = District::Glasshill;
    let (kettle, lantern, docks) = (District::KettleRow, District::LanternMile, District::Cutwater);
    let land: Vec<IVec2> = plan.land_blocks().collect();
    let of = |q: District| land.iter().copied().filter(move |&b| plan.quarter(b) == Some(q));
    for q in District::ALL {
        assert!(of(q).count() >= 16, "{} has {} blocks", q.name(), of(q).count());
    }
    assert_eq!(District::ALL.iter().map(|&q| of(q).count()).sum::<usize>(), land.len(), "every land block has one quarter");
    // Saltgarden is the islet, all of it.
    assert!(of(District::Saltgarden).all(|b| plan.islet.contains(b)) && plan.islet.iter().all(|b| plan.quarter(b) == Some(District::Saltgarden)));
    // The docks ring the harbour (a block cut off behind them joins them), and every block on it is docks.
    let harbour: Vec<IVec2> = plan.basin.iter().chain(plan.entrance.iter()).collect();
    let near = |b: IVec2, n: i32| harbour.iter().any(|&h| (h - b).abs().max_element() <= n);
    assert!(of(docks).all(|b| near(b, 3)));
    assert!(land.iter().filter(|&&b| near(b, 1)).all(|&b| plan.quarter(b) == Some(docks)));
    // Glasshill is inland, at the heart of the island.
    let mainland: Vec<IVec2> = land.iter().copied().filter(|&b| !plan.islet.contains(b)).collect();
    let centre = mainland.iter().map(|b| b.as_vec2() + 0.5).sum::<Vec2>() / mainland.len() as f32;
    let mean = |q: District| of(q).map(|b| (b.as_vec2() + 0.5).distance(centre)).sum::<f32>() / of(q).count() as f32;
    assert!(of(glass).all(|b| N4.iter().all(|&d| plan.is_land(b + d) && plan.is_land(b + d * 2))), "Glasshill on the coast");
    assert!(mean(glass) < mean(kettle) && mean(glass) < mean(lantern) && mean(glass) < mean(docks));
    // Kettle Row to the west, Lantern Mile to the east.
    let mean_x = |q: District| of(q).map(|b| b.x as f32).sum::<f32>() / of(q).count() as f32;
    assert!(mean_x(kettle) < centre.x && mean_x(lantern) > centre.x);
    // Each district is one piece.
    for q in District::ALL {
        let blocks: Vec<IVec2> = of(q).collect();
        let mut seen = vec![blocks[0]];
        let mut i = 0;
        while i < seen.len() {
            for n in N4.map(|d| seen[i] + d) {
                if blocks.contains(&n) && !seen.contains(&n) {
                    seen.push(n);
                }
            }
            i += 1;
        }
        assert_eq!(seen.len(), blocks.len(), "{} is in pieces", q.name());
    }
    // The quays belong to the land beside them.
    let quay = (plan.basin.min.as_vec2() + Vec2::new(1.5, 3.0)) * BLOCK - Vec2::Y * (SHORE - 10.0);
    assert!(plan.on_quay(quay));
    assert_eq!(plan.quarter_at(quay), docks);
}

#[test]
fn buildings_follow_their_quarters_and_stay_in_their_lots() {
    let island = island();
    let plan = &island.plan;
    for b in &island.city.buildings {
        let block = crate::city::layout::block_of(b.rect.center());
        let q = plan.quarter(block).expect("a building off the land");
        assert_eq!(b.district, q);
        for p in samples(b.rect, 4) {
            assert!(!plan.on_road(p) && !plan.is_water(p) && plan.is_land(crate::city::layout::block_of(p)), "{:?} leaves its lot", b.rect);
        }
        let rules = q.rules();
        let floors = b.floors as i32;
        match b.kind {
            BuildingKind::Block if block == island.sites.garage => assert_eq!(floors, 8),
            BuildingKind::Block => assert!(floors >= rules.floors.0 && floors <= rules.tall_floors.1, "{floors} floors in {}", rules.name),
            BuildingKind::Containers => assert_eq!(q, District::Cutwater),
        }
    }
    let floors = |q: District| island.city.buildings.iter().filter(move |b| plan.quarter_at(b.rect.center()) == q && b.kind == BuildingKind::Block).map(|b| b.floors);
    assert!(floors(District::Saltgarden).max().unwrap() <= 4, "Saltgarden stays low");
    assert!(floors(District::Glasshill).min().unwrap() >= 8);
}

#[test]
fn landmarks_stand_by_the_rules_clear_of_everything() {
    let island = island();
    let (plan, city, sites) = (&island.plan, &island.city, &island.sites);
    let kinds = |k: LandmarkKind| city.landmarks.iter().filter(move |l| l.kind == k);
    assert_eq!(kinds(LandmarkKind::Crane).count(), 3);
    let quarter = |l: &Landmark| plan.quarter_at(l.rect.center());
    for (kind, district, block) in [
        (LandmarkKind::RadioMast, District::Cutwater, sites.radio_mast),
        (LandmarkKind::MarketHall, District::LanternMile, sites.market_hall),
        (LandmarkKind::WaterTower, District::KettleRow, sites.water_tower),
    ] {
        let l = kinds(kind).next().unwrap_or_else(|| panic!("no {kind:?}"));
        assert_eq!(quarter(l), district, "{kind:?}");
        assert_eq!(crate::city::layout::block_of(l.rect.center()), block);
        assert!(samples(l.rect, 6).all(|p| plan.is_land(crate::city::layout::block_of(p)) && !plan.on_road(p)));
    }
    for crane in kinds(LandmarkKind::Crane) {
        // On the basin's north quay, the jib out over the basin.
        for p in samples(crane.rect, 6) {
            assert!(plan.on_quay(p), "crane off the quay at {p}");
        }
        let jib = crane.art_rect();
        assert!(plan.is_water(Vec2::new(jib.center().x, jib.min.y + 1.0)) && plan.basin.world().contains(jib.min));
        assert_eq!(quarter(crane), District::Cutwater);
    }
    for (i, l) in city.landmarks.iter().enumerate() {
        assert!(samples(l.rect, 6).all(solid), "{:?} not solid", l.kind);
        let others = city.buildings.iter().map(|b| b.rect).chain([city.garage_rect]).chain(city.landmarks.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, o)| o.rect));
        for other in others {
            assert!(other.intersect(l.rect).is_empty(), "{:?} overlaps {other:?}", l.kind);
        }
        let things = city.parking.iter().map(|p| p.pos).chain(city.lamps.iter().map(|l| l.pos)).chain(city.props.iter().map(|p| p.pos)).chain(city.caches.iter().map(|c| c.pos));
        for p in things {
            assert!(!l.rect.inflate(2.0).contains(p), "{:?} on top of {p}", l.kind);
        }
    }
}

#[test]
fn contacts_garage_and_start_stand_in_their_districts_clear_of_walls_and_water() {
    let island = island();
    let (plan, city) = (&island.plan, &island.city);
    let spots = island.contacts.all();
    let districts = [District::LanternMile, District::KettleRow, District::Cutwater];
    for (i, (&p, d)) in spots.iter().zip(districts).enumerate() {
        assert!(!plan.on_road(p) && !plan.is_water(p) && plan.is_land(crate::city::layout::block_of(p)), "{p} not on a sidewalk");
        assert!(walls().iter().all(|w| circle_vs_rect(p, 3.0, *w).is_none()), "{p} inside a wall");
        assert!(city.landmarks.iter().all(|l| !l.art_rect().inflate(3.0).contains(p)), "{p} under a landmark");
        assert_eq!(plan.quarter_at(p), d, "{p}");
        for q in &spots[i + 1..] {
            assert!(p.distance(*q) > 400.0, "{p} and {q} too close");
        }
    }
    // Vera by her shop, where cars are delivered; the player starts near her; Teo by his mast.
    assert!(island.contacts.vera.distance(city.garage_drop) < 60.0);
    assert!(island.contacts.vera.distance(city.player_start) < 100.0);
    let mast = city.landmarks.iter().find(|l| l.kind == LandmarkKind::RadioMast).unwrap();
    assert!(island.contacts.teo.distance(mast.rect.center()) < BLOCK);
    assert!(plan.on_road(city.garage_drop) && plan.is_land(crate::city::layout::block_of(city.player_start)));
    for p in [city.garage_drop, city.player_start] {
        assert!(walls().iter().all(|w| !w.contains(p)) && !plan.is_water(p), "{p} is walled in");
    }
    assert_eq!(plan.quarter(island.sites.garage), Some(District::LanternMile));
    assert!(city.garage_rect.min.y > island.sites.garage.y as f32 * BLOCK, "the garage door opens on its south road");
}

#[test]
fn weapon_caches_are_spread_over_clear_sidewalks() {
    let island = island();
    let (plan, city) = (&island.plan, &island.city);
    assert_eq!(city.caches.len(), 21, "three times today's seven");
    assert_eq!(city.caches.iter().filter(|c| c.rockets).count(), 11);
    let posts: Vec<Vec2> = city.props.iter().map(|p| p.pos).chain(city.lamps.iter().map(|l| l.pos)).chain(city.signals.iter().map(|s| s.pos)).collect();
    for cache in &city.caches {
        let p = cache.pos;
        assert!(!plan.on_road(p) && !plan.is_water(p) && plan.is_land(crate::city::layout::block_of(p)), "{p} not on a sidewalk");
        let footprint = Rect::from_center_half_size(p, Vec2::new(5.0, 4.0));
        assert!(walls().iter().all(|w| w.intersect(footprint).is_empty()), "{p} touches a wall");
        assert!(posts.iter().all(|q| q.distance(p) > 8.0), "{p} on top of street furniture");
        assert!(city.parking.iter().all(|s| s.pos.distance(p) > 10.0), "{p} under a parked car");
        assert!(island.contacts.all().iter().all(|c| c.distance(p) > 30.0), "{p} on a contact");
    }
    // Spread out: never two within three blocks, and some on every side of the island and on the islet.
    for (i, a) in city.caches.iter().enumerate() {
        assert!(city.caches[i + 1..].iter().all(|b| b.pos.distance(a.pos) > 3.0 * BLOCK), "caches bunch up at {}", a.pos);
    }
    assert!(city.caches.iter().any(|c| plan.islet.world().contains(c.pos)));
    assert!(city.caches[0].pos.distance(city.player_start) < 2.5 * BLOCK, "one near the start");
    for q in District::ALL {
        assert!(city.caches.iter().any(|c| plan.quarter_at(c.pos) == q), "no cache in {}", q.name());
    }
}

#[test]
fn lamps_props_and_parking_stand_on_sidewalks_and_quays() {
    let island = island();
    let (plan, city) = (&island.plan, &island.city);
    let in_building = |p: Vec2| city.buildings.iter().any(|b| b.rect.contains(p));
    for p in city.lamps.iter().map(|l| l.pos).chain(city.props.iter().map(|p| p.pos)) {
        assert!(!plan.on_road(p) && !plan.is_water(p) && !in_building(p), "{p} not on a sidewalk or quay");
    }
    for p in &city.props {
        match p.kind {
            PropKind::Bollard => assert!(plan.on_quay(p.pos), "bollard off the quay at {}", p.pos),
            PropKind::Stall => assert_eq!(plan.quarter_at(p.pos), District::LanternMile),
            PropKind::Crates => assert_eq!(plan.quarter_at(p.pos), District::Cutwater),
            _ => assert!(plan.is_land(crate::city::layout::block_of(p.pos))),
        }
    }
    // Quay lamps face the water right past them.
    let quay_lamps: Vec<_> = city.lamps.iter().filter(|l| plan.on_quay(l.pos)).collect();
    assert!(quay_lamps.len() > 100, "{} quay lamps", quay_lamps.len());
    for l in quay_lamps {
        assert!(plan.is_water(l.pos + l.facing.vec() * 10.0), "quay lamp at {} faces away from the water", l.pos);
    }
    // Parked cars at the curb of real streets, or in lots.
    for s in &city.parking {
        assert!(!plan.is_water(s.pos) && walls().iter().all(|w| !w.contains(s.pos)), "{} walled in", s.pos);
        let block = crate::city::layout::block_of(s.pos);
        assert!(plan.is_land(block) || plan.is_land(block - IVec2::Y), "{} parked by the sea", s.pos);
    }
    // Lamps are nowhere near the open sea's middle.
    assert!(city.lamps.iter().all(|l| plan.is_land(crate::city::layout::block_of(l.pos)) || plan.on_quay(l.pos)));
}

#[test]
fn signals_stand_only_at_real_crossings() {
    let island = island();
    let (plan, city) = (&island.plan, &island.city);
    assert!(!city.signals.is_empty());
    assert_eq!(city.signals.len() % 4, 0);
    for s in &city.signals {
        let node = (s.pos / BLOCK).round().as_ivec2();
        assert!(plan.signalled(node), "a signal at {node} without a crossing");
        assert!(Dir::ALL.iter().all(|&d| plan.road(node, d) == Some(RoadKind::Street)), "{node}");
        assert!(!plan.on_road(s.pos) && !plan.is_water(s.pos) && city.buildings.iter().all(|b| !b.rect.contains(s.pos)));
    }
    // Every inland crossing has its four signals; no shore or bridge node has any.
    let at = |node: IVec2| city.signals.iter().filter(|s| (s.pos / BLOCK).round().as_ivec2() == node).count();
    for node in (Blocks { min: IVec2::ZERO, max: plan.size + 1 }).iter() {
        assert_eq!(at(node), if plan.signalled(node) { 4 } else { 0 }, "{node}");
    }
}

#[test]
fn on_road_follows_the_segments() {
    let plan = &island().plan;
    let b = plan.land_blocks().find(|&b| plan.signalled(b)).unwrap();
    let c = b.as_vec2() * BLOCK;
    assert!(plan.on_road(c) && plan.on_road(c + Vec2::new(BLOCK / 2.0, ROAD_HALF)) && plan.on_road(c + Vec2::new(-ROAD_HALF, BLOCK / 2.0)));
    assert!(!plan.on_road(c + Vec2::splat(BLOCK / 2.0)), "mid-block");
    assert!(!plan.on_road(c + Vec2::new(BLOCK / 2.0, ROAD_HALF + SIDEWALK / 2.0)), "the sidewalk");
    // Off the coast, no road.
    assert!(!plan.on_road(Vec2::new(BLOCK, 0.0) * 0.5) && !plan.on_road(Vec2::ZERO));
}

#[test]
fn todays_9x9_city_still_generates_beside_the_island() {
    // Kept for its own tests; it has no barriers and is not what the game runs.
    let city = CityLayout::generate(crate::city::CITY_SEED);
    assert!(city.barriers.is_empty());
    assert_eq!(city.walls().len(), CityLayout::generate(crate::city::CITY_SEED).walls().len());
    assert_ne!(city.walls().len(), island().walls().len());
}

#[test]
fn the_game_runs_on_the_island() {
    use crate::city::{City, CityPlugin, FootWalls, Walls};
    let mut app = bevy::app::App::new();
    app.add_plugins(CityPlugin);
    let world = app.world();
    let city = world.resource::<City>();
    assert_eq!(city.plan(), &island().plan);
    assert_eq!(city.0.player_start, island().city.player_start);
    assert_eq!(city.contacts(), &island().contacts);
    assert_eq!(world.resource::<Walls>().0.all(), &island().walls()[..]);
    assert_eq!(world.resource::<FootWalls>().0.all(), &island().foot_walls()[..]);
    assert!(island().walls().len() > 5000, "{} walls", island().walls().len());
}

#[test]
fn saltgarden_is_its_own_district_with_its_own_banner_and_props() {
    use crate::city::layout::DistrictWatch;
    let island = island();
    let plan = &island.plan;
    let middle = plan.islet.world().center();
    let lot = (crate::city::layout::block_of(middle).as_vec2() + 0.5) * BLOCK;
    assert_eq!(plan.district_entered(lot), Some(District::Saltgarden));
    let mut watch = DistrictWatch::default();
    let entered = watch.update(plan.district_entered(lot)).expect("noticed");
    assert_eq!((entered.rules().name, entered.rules().tagline), ("SALTGARDEN", "walled gardens on the old quarantine isle"));
    // On the bridge (a road) nothing is announced.
    assert_eq!(plan.district_entered(plan.bridges[0].deck().center()), None);
    // Its buildings are villas drawn as Saltgarden, its corners have urns, its sidewalks palms.
    let on_islet = |p: Vec2| plan.islet.contains(crate::city::layout::block_of(p));
    assert!(island.city.buildings.iter().filter(|b| on_islet(b.rect.center())).all(|b| b.district == District::Saltgarden));
    assert!(island.city.props.iter().any(|p| p.kind == PropKind::Urn && on_islet(p.pos)));
    assert!(island.city.props.iter().filter(|p| p.kind == PropKind::Urn).all(|p| on_islet(p.pos)));
}

#[test]
fn quay_lamps_face_the_water_every_way_round() {
    let island = island();
    let plan = &island.plan;
    for dir in Dir::ALL {
        let n = island.city.lamps.iter().filter(|l| plan.on_quay(l.pos) && l.facing == dir).count();
        assert!(n >= 8, "{n} quay lamps facing {dir:?}");
    }
}

#[test]
fn the_plan_picture_is_a_png_of_the_whole_map() {
    let pic = picture::render(island(), 24.0);
    let size = island().plan.world_size() / 24.0;
    assert_eq!((pic.width, pic.height), (size.x.ceil() as u32, size.y.ceil() as u32));
    let png = picture::png(pic.width, pic.height, &pic.rgb);
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), pic.width);
    assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    // The corner of the map is open sea, and the colours are not all one.
    assert_eq!(&pic.rgb[..3], &[22, 44, 78]);
    assert!(pic.rgb.chunks(3).any(|c| c != [22, 44, 78]));
}


/// Walks `from` towards `target(p)` in steps of 4 (a car or a person
/// following the brain), for at most `steps`; returns where it got to and
/// panics with `what` if a point stands in the water.
fn walk(plan: &IslandPlan, what: &str, from: Vec2, steps: usize, target: impl Fn(Vec2) -> Vec2) -> Vec2 {
    let mut p = from;
    for _ in 0..steps {
        p += (target(p) - p).clamp_length_max(4.0);
        assert!(!plan.is_water(p), "{what}: in the water at {p}");
    }
    p
}

/// How close a cruiser must get to its goal to start searching (`crime::ARRIVED`).
const ARRIVED: f32 = 40.0;

#[test]
fn police_reach_an_off_road_goal_in_a_block() {
    // From the edge of a crossing to a spot inside a land block: the target
    // must not flip between the goal and the corner for ever.
    let plan = &island().plan;
    let goal = Vec2::new(1537.1967, 2901.306);
    let end = walk(plan, "police", Vec2::new(1441.121, 2968.7498), 2000, |p| crate::vehicle::ai::police_target(plan, p, goal));
    assert!(end.distance(goal) < ARRIVED, "stalled at {end}");
}

#[test]
fn police_and_people_on_foot_reach_random_goals_anywhere_on_land() {
    use crate::util::rng::Rng;
    use crate::vehicle::ai::{foot_target, police_target};
    let plan = &island().plan;
    let mut rng = Rng::new(0x5EED);
    let size = plan.world_size();
    let land: Vec<IVec2> = plan.land_blocks().collect();
    let random_point = |rng: &mut Rng| Vec2::new(rng.range_f32(0.0, size.x), rng.range_f32(0.0, size.y));
    let road_point = |rng: &mut Rng| loop {
        let p = random_point(rng);
        if plan.on_road(p) && !plan.is_water(p) && !plan.on_rail(p) {
            return p;
        }
    };
    let quay_point = |rng: &mut Rng| loop {
        let p = random_point(rng);
        if plan.on_quay(p) {
            return p;
        }
    };
    let block_point = |rng: &mut Rng| {
        let b = *rng.pick(&land);
        (b.as_vec2() + Vec2::new(rng.range_f32(0.2, 0.8), rng.range_f32(0.2, 0.8))) * BLOCK
    };
    let mut checked = 0;
    for i in 0..80 {
        let from = road_point(&mut rng);
        let goal = match i % 3 {
            0 => road_point(&mut rng),
            1 => quay_point(&mut rng),
            _ => block_point(&mut rng),
        };
        // Bounded: the road distance there, three times over, with room to spare.
        let steps = ((from - goal).abs().element_sum() * 3.0 / 4.0) as usize + 400;
        // A cruiser stays on the roads: a goal on a quay is reached at the road by it.
        let reach = plan.ashore(goal);
        let end = walk(plan, &format!("police {from} -> {goal}"), from, steps, |p| police_target(plan, p, goal));
        assert!(end.distance(reach) < ARRIVED, "police {from} -> {goal} (reach {reach}): stalled at {end}");
        let end = walk(plan, &format!("on foot {from} -> {goal}"), from, steps, |p| foot_target(plan, p, goal));
        assert!(end.distance(goal) < ARRIVED, "on foot {from} -> {goal}: stalled at {end}");
        checked += 1;
    }
    assert_eq!(checked, 80);
}
