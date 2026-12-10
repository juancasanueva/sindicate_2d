//! Chunk streaming. The city's layout (roads, building rects, walls, water,
//! districts) stays global data; only what is drawn exists near the camera.
//!
//! The screen plane (at zoom 1) is cut into square chunks of `CHUNK` pixels,
//! anchored on the ground grid's corner. Every static thing belongs to the
//! chunk its ground point falls in: buildings and landmarks (with their
//! warning lights), barges, lamps with their light pools, props, signals, and
//! the ground tile under the chunk. Chunks overlapping the view grown by
//! `COVER` (how far any of their sprites or reflections reach from their
//! ground point) are needed this frame; chunks a `PREFETCH` beyond the view one
//! zoom step out are baked off the main thread (on Bevy's async compute pool)
//! and uploaded when ready; chunks past a further `HYSTERESIS` are despawned
//! and their images freed. A needed chunk that is not ready is baked on the
//! spot, on every core (a queued background bake of it is dropped), so nothing
//! is ever missing on screen. The first frame draws its whole view that way and
//! is not counted; after it, every such chunk is counted as `late`. Driving at
//! top speed and a single zoom step out stay within the prefetch; a teleport,
//! several zoom steps in one frame, or the background bakes falling behind can
//! still make chunks late.
//!
//! A screen-aligned grid rather than a world-aligned one: the camera is turned
//! 45 degrees, so the view is a rectangle on screen and a diamond in the world.
//! Screen chunks fit it with no waste, and their ground tiles are plain
//! rectangles (world-aligned chunks would be diamonds in half-empty images).
//! Chunk-of-point is still a pure function of the world point.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::tasks::futures::check_ready;
use bevy::tasks::{AsyncComputeTaskPool, ComputeTaskPool, Task, TaskPool};

use super::island::IslandPlan;
use super::layout::{CityLayout, Dir, LampSpot, PropKind, PropSpot, SignalSpot};
use super::{Beacon, Building, City, FACING_SOUTH, Piece, Signal, mirrored, reflection, voxel_screen};
use crate::art::models;
use crate::art::textures::{self, Canvas, GroundGrid};
use crate::camera::{MIN_ZOOM, MainCamera, View};
use crate::projection::{self, PPU, z};
use crate::stacking::raster::StackImage;
use crate::stacking::render::{Baked, Depth, WorldPos, bake, draw_static, dynamic_stack, static_sprite, upload_static};
use crate::stacking::sheet::SliceSheet;
use crate::util::rng::Rng;

/// Side of a chunk in screen pixels at zoom 1: about one block across, so a
/// chunk holds a handful of buildings and bakes in a few tens of milliseconds.
pub const CHUNK: f32 = 256.0;
/// How far a static sprite or its reflection reaches from its ground point,
/// in screen pixels: sideways (the widest lot, a crane's jib), and up or down
/// (the radio mast standing up, its reflection hanging down).
pub const COVER: Vec2 = Vec2::new(160.0, 320.0);
/// Chunks this much further out are baked ahead of need (a car at top speed
/// crosses it in about half a second).
pub const PREFETCH: f32 = 256.0;
/// Loaded chunks are kept this much past the prefetch edge, so driving back
/// and forth across a chunk border does not bake it again and again.
pub const HYSTERESIS: f32 = 128.0;
/// Chunks baking in the background at once.
const IN_FLIGHT: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChunkId(pub IVec2);

/// The chunk grid over the ground grid's screen area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChunkGrid {
    /// Screen position of chunk (0, 0)'s bottom-left corner.
    pub origin: Vec2,
    /// Chunks across and up.
    pub count: IVec2,
}

impl ChunkGrid {
    pub fn over(ground: &GroundGrid) -> Self {
        let count = IVec2::new(ground.w.div_ceil(CHUNK as usize) as i32, ground.h.div_ceil(CHUNK as usize) as i32);
        Self { origin: ground.min, count }
    }

    /// The chunk a screen point falls in (it may be off the grid).
    pub fn of_screen(&self, screen: Vec2) -> ChunkId {
        ChunkId(((screen - self.origin) / CHUNK).floor().as_ivec2())
    }

    /// The chunk that owns something standing at `world`.
    pub fn of(&self, world: Vec2) -> ChunkId {
        self.of_screen(projection::to_screen(world))
    }

    /// The chunk's screen rectangle.
    pub fn rect(&self, id: ChunkId) -> Rect {
        let min = self.origin + id.0.as_vec2() * CHUNK;
        Rect::from_corners(min, min + Vec2::splat(CHUNK))
    }

    pub fn contains(&self, id: ChunkId) -> bool {
        id.0.cmpge(IVec2::ZERO).all() && id.0.cmplt(self.count).all()
    }

    /// Every chunk of the grid that overlaps the screen area (touching its
    /// edge is not overlapping).
    pub fn within(&self, area: Rect) -> Vec<ChunkId> {
        let low = ((area.min - self.origin) / CHUNK).floor().as_ivec2().max(IVec2::ZERO);
        let high = (((area.max - self.origin) / CHUNK).ceil().as_ivec2() - 1).min(self.count - 1);
        let mut out = Vec::new();
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                out.push(ChunkId(IVec2::new(x, y)));
            }
        }
        out
    }
}

/// `area` grown by `by` on each side.
pub fn grown(area: Rect, by: Vec2) -> Rect {
    Rect { min: area.min - by, max: area.max + by }
}

/// What to do with the chunks for a view.
#[derive(Debug, PartialEq)]
pub struct Plan {
    /// Chunks whose sprites may show in the view: they must be up this frame.
    pub needed: Vec<ChunkId>,
    /// Chunks to have loaded, nearest the view's center first.
    pub wanted: Vec<ChunkId>,
    /// Chunks held (loaded or baking) that are now too far away.
    pub dropped: Vec<ChunkId>,
}

/// The screen area a camera showing `view` at `zoom` shows one zoom step out
/// (the same area at the widest zoom).
pub fn zoomed_out(view: Rect, zoom: u32) -> Rect {
    let out = zoom.saturating_sub(1).max(MIN_ZOOM);
    Rect::from_center_size(view.center(), view.size() * zoom.max(MIN_ZOOM) as f32 / out as f32)
}

/// The plan for the screen area `view` shown at `zoom`, given the chunks held
/// now. What is loaded ahead covers the view one zoom step out, so zooming
/// out never has to wait for a bake.
pub fn plan(grid: &ChunkGrid, view: Rect, zoom: u32, held: impl IntoIterator<Item = ChunkId>) -> Plan {
    let needed = grid.within(grown(view, COVER));
    let out = zoomed_out(view, zoom);
    let mut wanted = grid.within(grown(out, COVER + Vec2::splat(PREFETCH)));
    let center = view.center();
    wanted.sort_by(|a, b| grid.rect(*a).center().distance_squared(center).total_cmp(&grid.rect(*b).center().distance_squared(center)));
    let keep = grown(out, COVER + Vec2::splat(PREFETCH + HYSTERESIS));
    let dropped = held.into_iter().filter(|id| grid.rect(*id).intersect(keep).is_empty()).collect();
    Plan { needed, wanted, dropped }
}

/// What a chunk draws, as indices into the city's lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChunkContents {
    pub pieces: Vec<usize>,
    pub barges: Vec<usize>,
    pub lamps: Vec<usize>,
    pub props: Vec<usize>,
    pub signals: Vec<usize>,
}

/// One kind of static thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Piece,
    Barge,
    Lamp,
    Prop,
    Signal,
}

/// Everything a chunk bake needs, shared with the worker threads.
pub struct StreamData {
    /// The island's plan: what the ground shows, and what mirrors.
    pub plan: IslandPlan,
    pub ground: GroundGrid,
    pub grid: ChunkGrid,
    pub pieces: Vec<Piece>,
    pub barges: Vec<Vec2>,
    pub lamps: Vec<LampSpot>,
    pub props: Vec<PropSpot>,
    pub signals: Vec<SignalSpot>,
    pub index: HashMap<ChunkId, ChunkContents>,
    lamp: SliceSheet,
    barge_sheets: Vec<SliceSheet>,
    /// Prop models (palms come in a few variants) and the heading they are drawn at.
    variants: Vec<(PropKind, SliceSheet, f32)>,
    /// The variant each prop shows.
    prop_variant: Vec<usize>,
}

impl StreamData {
    pub fn new(layout: &CityLayout, plan: &IslandPlan) -> Self {
        let ground = GroundGrid::new(textures::ground_area(plan));
        let grid = ChunkGrid::over(&ground);
        // Barges and palms draw from their own seeded sequences, in this order.
        let mut barge_rng = Rng::new(5);
        let barge_sheets = layout.barges.iter().map(|_| models::barge(&mut barge_rng).to_slice_sheet()).collect();
        let mut variants: Vec<(PropKind, SliceSheet, f32)> = Vec::new();
        let mut prop_rng = Rng::new(77);
        for _ in 0..4 {
            variants.push((PropKind::Palm, models::palm(&mut prop_rng).to_slice_sheet(), 0.0));
        }
        variants.push((PropKind::Bin, models::trash_bin().to_slice_sheet(), FACING_SOUTH));
        variants.push((PropKind::Hydrant, models::hydrant().to_slice_sheet(), FACING_SOUTH));
        variants.push((PropKind::NewsBox, models::news_box().to_slice_sheet(), FACING_SOUTH));
        for variant in 0..3 {
            variants.push((PropKind::Stall, models::stall(variant).to_slice_sheet(), FACING_SOUTH));
        }
        variants.push((PropKind::Bollard, models::bollard().to_slice_sheet(), FACING_SOUTH));
        variants.push((PropKind::Crates, models::crates().to_slice_sheet(), FACING_SOUTH));
        variants.push((PropKind::Urn, models::urn().to_slice_sheet(), FACING_SOUTH));
        let prop_variant = layout
            .props
            .iter()
            .map(|prop| {
                let options: Vec<usize> = (0..variants.len()).filter(|&i| variants[i].0 == prop.kind).collect();
                options[(prop.seed % options.len() as u64) as usize]
            })
            .collect();
        let mut data = Self {
            plan: plan.clone(),
            ground,
            grid,
            pieces: Piece::all(layout),
            barges: layout.barges.clone(),
            lamps: layout.lamps.clone(),
            props: layout.props.clone(),
            signals: layout.signals.clone(),
            index: HashMap::new(),
            lamp: models::street_lamp().to_slice_sheet(),
            barge_sheets,
            variants,
            prop_variant,
        };
        for (kind, i, at) in data.ground_points().collect::<Vec<_>>() {
            let contents = data.index.entry(grid.of(at)).or_default();
            let list = match kind {
                Kind::Piece => &mut contents.pieces,
                Kind::Barge => &mut contents.barges,
                Kind::Lamp => &mut contents.lamps,
                Kind::Prop => &mut contents.props,
                Kind::Signal => &mut contents.signals,
            };
            list.push(i);
        }
        data
    }

    /// Every static thing with its index in its list and the ground point it is drawn at.
    pub fn ground_points(&self) -> impl Iterator<Item = (Kind, usize, Vec2)> + '_ {
        let pieces = self.pieces.iter().enumerate().map(|(i, p)| (Kind::Piece, i, p.art_rect().center()));
        let barges = self.barges.iter().enumerate().map(|(i, p)| (Kind::Barge, i, *p));
        let lamps = self.lamps.iter().enumerate().map(|(i, l)| (Kind::Lamp, i, l.pos));
        let props = self.props.iter().enumerate().map(|(i, p)| (Kind::Prop, i, p.pos));
        let signals = self.signals.iter().enumerate().map(|(i, s)| (Kind::Signal, i, s.pos));
        pieces.chain(barges).chain(lamps).chain(props).chain(signals)
    }

    /// The chunk's ground tile and the screen position of its bottom-left
    /// corner, clipped to the ground grid.
    pub fn ground_tile(&self, id: ChunkId) -> Option<(Canvas, Vec2)> {
        if !self.grid.contains(id) {
            return None;
        }
        let c = CHUNK as usize;
        let (i, j) = (id.0.x as usize, id.0.y as usize);
        let cols = i * c..((i + 1) * c).min(self.ground.w);
        let (bottom, top) = (j * c, ((j + 1) * c).min(self.ground.h));
        if cols.is_empty() || bottom >= top {
            return None;
        }
        Some(textures::ground_tile(&self.ground, &self.plan, cols, self.ground.h - top..self.ground.h - bottom))
    }

    fn work(&self, id: ChunkId) -> Vec<Work> {
        let mut work = Vec::new();
        if let Some(c) = self.index.get(&id) {
            // Heaviest first.
            work.extend(c.pieces.iter().map(|&i| Work::Piece(i)));
            work.extend(c.barges.iter().map(|&i| Work::Barge(i)));
            work.extend(c.lamps.iter().map(|&i| Work::Lamp(i)));
            work.extend(c.props.iter().map(|&i| Work::Prop(i)));
        }
        work.push(Work::Ground(id));
        work
    }

    fn run(&self, work: Work) -> Done {
        match work {
            Work::Ground(id) => Done::Ground(self.ground_tile(id)),
            Work::Piece(index) => {
                let piece = &self.pieces[index];
                let (model, lights) = piece.model();
                let sheet = model.to_slice_sheet();
                let center = piece.art_rect().center();
                let lights = lights.into_iter().map(|v| voxel_screen(center, (model.w, model.d), v)).collect();
                Done::Piece(PieceBake { index, stack: draw_static(&sheet, FACING_SOUTH), mirror: mirrored(&self.plan, &sheet, FACING_SOUTH, center), lights })
            }
            Work::Barge(i) => {
                let (sheet, pos) = (&self.barge_sheets[i], self.barges[i]);
                Done::Barge(i, draw_static(sheet, 0.0), mirrored(&self.plan, sheet, 0.0, pos))
            }
            Work::Lamp(i) => {
                let spot = &self.lamps[i];
                Done::Lamp(i, mirrored(&self.plan, &self.lamp, spot.facing.vec().to_angle(), spot.pos))
            }
            Work::Prop(i) => {
                let (_, sheet, heading) = &self.variants[self.prop_variant[i]];
                Done::Prop(i, mirrored(&self.plan, sheet, *heading, self.props[i].pos))
            }
        }
    }

    fn collect(&self, id: ChunkId, done: impl IntoIterator<Item = Done>) -> ChunkBake {
        let mut bake = ChunkBake { id, ..default() };
        for d in done {
            match d {
                Done::Ground(tile) => bake.ground = tile,
                Done::Piece(p) => bake.pieces.push(p),
                Done::Barge(i, stack, mirror) => bake.barges.push((i, stack, mirror)),
                Done::Lamp(i, mirror) => bake.lamps.push((i, mirror)),
                Done::Prop(i, mirror) => bake.props.push((i, mirror)),
            }
        }
        bake.signals = self.index.get(&id).map_or(Vec::new(), |c| c.signals.clone());
        bake
    }

    /// Draws one chunk on this thread.
    pub fn bake(&self, id: ChunkId) -> ChunkBake {
        let start = Instant::now();
        let work = self.work(id);
        let mut bake = self.collect(id, work.into_iter().map(|w| self.run(w)));
        bake.ms = start.elapsed().as_secs_f32() * 1000.0;
        bake
    }

    /// Draws several chunks now, every piece of work on its own task across
    /// all cores. Each chunk's `ms` is the time its own work took, summed over
    /// the cores that drew it (what `bake` would take); the batch's wall time
    /// is the caller's to measure.
    pub fn bake_now(&self, ids: &[ChunkId]) -> Vec<ChunkBake> {
        let jobs: Vec<(usize, Work)> = ids.iter().enumerate().flat_map(|(k, id)| self.work(*id).into_iter().map(move |w| (k, w))).collect();
        let pool = ComputeTaskPool::get_or_init(TaskPool::default);
        let done = pool.scope(|scope| {
            for (k, w) in jobs {
                scope.spawn(async move {
                    let start = Instant::now();
                    let done = self.run(w);
                    (k, done, start.elapsed().as_secs_f32() * 1000.0)
                });
            }
        });
        let mut per_chunk: Vec<(Vec<Done>, f32)> = ids.iter().map(|_| (Vec::new(), 0.0)).collect();
        for (k, d, ms) in done {
            per_chunk[k].0.push(d);
            per_chunk[k].1 += ms;
        }
        ids.iter()
            .zip(per_chunk)
            .map(|(id, (done, ms))| ChunkBake { ms, ..self.collect(*id, done) })
            .collect()
    }
}

enum Work {
    Ground(ChunkId),
    Piece(usize),
    Barge(usize),
    Lamp(usize),
    Prop(usize),
}

enum Done {
    Ground(Option<(Canvas, Vec2)>),
    Piece(PieceBake),
    Barge(usize, StackImage, StackImage),
    Lamp(usize, StackImage),
    Prop(usize, StackImage),
}

pub struct PieceBake {
    pub index: usize,
    pub stack: StackImage,
    pub mirror: StackImage,
    /// Screen positions of its warning lights.
    pub lights: Vec<Vec2>,
}

/// A chunk drawn on the CPU, ready to upload.
pub struct ChunkBake {
    pub id: ChunkId,
    pub ground: Option<(Canvas, Vec2)>,
    pub pieces: Vec<PieceBake>,
    pub barges: Vec<(usize, StackImage, StackImage)>,
    /// Lamps and props share one image per model; only their reflections are their own.
    pub lamps: Vec<(usize, StackImage)>,
    pub props: Vec<(usize, StackImage)>,
    pub signals: Vec<usize>,
    /// Milliseconds it took.
    pub ms: f32,
}

impl Default for ChunkBake {
    fn default() -> Self {
        Self {
            id: ChunkId(IVec2::ZERO),
            ground: None,
            pieces: Vec::new(),
            barges: Vec::new(),
            lamps: Vec::new(),
            props: Vec::new(),
            signals: Vec::new(),
            ms: 0.0,
        }
    }
}

/// Images every chunk shares, uploaded once.
#[derive(Resource)]
pub struct CityArt {
    lamps: Vec<(Dir, Baked)>,
    props: Vec<Baked>,
    pool: Handle<Image>,
    streak: Handle<Image>,
    halo: Handle<Image>,
    signal_frames: Vec<Arc<SliceSheet>>,
}

impl CityArt {
    fn lamp(&self, facing: Dir) -> &Baked {
        &self.lamps.iter().find(|(d, _)| *d == facing).expect("a lamp facing every way").1
    }
}

/// How streaming is going, for logs and checks.
#[derive(Clone, Copy, Debug, Default)]
pub struct StreamStats {
    pub loaded: usize,
    pub baking: usize,
    /// Entities spawned by loaded chunks.
    pub entities: usize,
    pub loads: usize,
    pub unloads: usize,
    /// Chunks needed on screen before they were ready, after the first frame.
    pub late: usize,
    pub slowest_bake_ms: f32,
    /// Chunks drawn for the first frame, and how long that took.
    pub first_chunks: usize,
    pub first_ms: f32,
}

#[derive(Resource)]
pub struct Streamer {
    data: Arc<StreamData>,
    loaded: HashMap<ChunkId, Vec<Entity>>,
    baking: HashMap<ChunkId, Task<ChunkBake>>,
    started: bool,
    /// Log every chunk loaded and unloaded.
    pub log: bool,
    pub stats: StreamStats,
}

impl Streamer {
    pub fn data(&self) -> &StreamData {
        &self.data
    }

    pub fn is_loaded(&self, id: ChunkId) -> bool {
        self.loaded.contains_key(&id)
    }
}

pub fn setup_streaming(mut commands: Commands, mut images: ResMut<Assets<Image>>, city: Res<City>) {
    let start = Instant::now();
    let data = StreamData::new(&city.0, city.plan());
    let lamps = [Dir::North, Dir::West, Dir::South, Dir::East].map(|d| (d, bake(&mut images, &data.lamp, d.vec().to_angle()))).into();
    let props = data.variants.iter().map(|(_, sheet, heading)| bake(&mut images, sheet, *heading)).collect();
    commands.insert_resource(CityArt {
        lamps,
        props,
        pool: images.add(textures::light_pool(34.0 * PPU, [255, 186, 96], 0.42).to_image()),
        streak: images.add(textures::reflection_streak(36, [255, 196, 110]).to_image()),
        halo: images.add(textures::light_pool(8.0, [255, 60, 60], 0.5).to_image()),
        signal_frames: (0..3).map(|lit| Arc::new(models::traffic_signal(lit).to_slice_sheet())).collect(),
    });
    info!(
        "stream: {} chunks ({} with something on them), {} static things, set up in {:.0} ms",
        data.grid.count.x * data.grid.count.y,
        data.index.len(),
        data.ground_points().count(),
        start.elapsed().as_secs_f32() * 1000.0
    );
    let log = std::env::var("SINDICATE_DEMO").as_deref() == Ok("stream") || std::env::var("SINDICATE_STREAM_LOG").is_ok();
    commands.insert_resource(Streamer { data: Arc::new(data), loaded: HashMap::new(), baking: HashMap::new(), started: false, log, stats: default() });
}

/// The screen area the main camera shows (around its position, the viewport
/// over the zoom) and its zoom. Before the camera knows its viewport, the
/// follow camera's view.
fn visible_area(camera: &Camera, projection: &Projection, transform: &Transform, view: &View) -> Option<(Rect, u32)> {
    let scale = match projection {
        Projection::Orthographic(ortho) => ortho.scale,
        _ => 1.0,
    };
    let size = camera.logical_viewport_size().map(|s| s * scale).unwrap_or(view.size);
    let zoom = (1.0 / scale).round().max(MIN_ZOOM as f32) as u32;
    (size.min_element() > 0.0).then(|| (Rect::from_center_size(transform.translation.truncate(), size), zoom))
}

/// Keeps the chunks around the view loaded: drops far ones, uploads finished
/// bakes, draws anything needed on screen that is not ready, and starts
/// baking the next ones.
pub fn stream_chunks(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut streamer: ResMut<Streamer>,
    art: Res<CityArt>,
    view: Res<View>,
    camera: Single<(&Camera, &Projection, &Transform), With<MainCamera>>,
) {
    let (camera, projection, transform) = camera.into_inner();
    let Some((area, zoom)) = visible_area(camera, projection, transform, &view) else { return };
    let streamer = &mut *streamer;
    let data = streamer.data.clone();
    let held: Vec<ChunkId> = streamer.loaded.keys().chain(streamer.baking.keys()).copied().collect();
    let plan = plan(&data.grid, area, zoom, held);

    for id in plan.dropped {
        if let Some(entities) = streamer.loaded.remove(&id) {
            streamer.stats.entities -= entities.len();
            for entity in entities {
                commands.entity(entity).try_despawn();
            }
            streamer.stats.unloads += 1;
            if streamer.log {
                info!("stream: unloaded chunk {}", id.0);
            }
        }
        // Dropping a task cancels it.
        streamer.baking.remove(&id);
    }

    let mut ready = Vec::new();
    streamer.baking.retain(|_, task| match check_ready(task) {
        Some(bake) => {
            ready.push(bake);
            false
        }
        None => true,
    });

    // Anything that may show this frame and is not ready is drawn now, on
    // every core. A background bake of it may still be queued behind others:
    // it is dropped (cancelled) rather than waited for.
    let missing: Vec<ChunkId> =
        plan.needed.iter().copied().filter(|id| !streamer.loaded.contains_key(id) && ready.iter().all(|b| b.id != *id)).collect();
    if !missing.is_empty() {
        let start = Instant::now();
        for id in &missing {
            streamer.baking.remove(id);
        }
        ready.extend(data.bake_now(&missing));
        let ms = start.elapsed().as_secs_f32() * 1000.0;
        if streamer.started {
            streamer.stats.late += missing.len();
            info!("stream: {} chunks needed on screen before they were ready, drawn in {ms:.0} ms", missing.len());
        } else {
            streamer.stats.first_chunks = missing.len();
            streamer.stats.first_ms = ms;
            info!("stream: first frame, {} chunks drawn in {ms:.0} ms", missing.len());
        }
    }
    streamer.started = true;

    for bake in ready {
        let id = bake.id;
        let ms = bake.ms;
        streamer.stats.slowest_bake_ms = streamer.stats.slowest_bake_ms.max(ms);
        let entities = spawn_chunk(&mut commands, &mut images, &art, &data, bake);
        if streamer.log {
            info!("stream: loaded chunk {} ({} entities, baked in {ms:.0} ms)", id.0, entities.len());
        }
        streamer.stats.entities += entities.len();
        streamer.stats.loads += 1;
        streamer.loaded.insert(id, entities);
    }

    let pool = AsyncComputeTaskPool::get();
    for id in plan.wanted {
        if streamer.baking.len() >= IN_FLIGHT {
            break;
        }
        if streamer.loaded.contains_key(&id) || streamer.baking.contains_key(&id) {
            continue;
        }
        let data = data.clone();
        streamer.baking.insert(id, pool.spawn(async move { data.bake(id) }));
    }
    streamer.stats.loaded = streamer.loaded.len();
    streamer.stats.baking = streamer.baking.len();
}

/// Uploads a baked chunk and spawns its sprites; returns every entity spawned.
fn spawn_chunk(commands: &mut Commands, images: &mut Assets<Image>, art: &CityArt, data: &StreamData, bake: ChunkBake) -> Vec<Entity> {
    let mut out = Vec::new();
    if let Some((canvas, corner)) = bake.ground {
        out.push(
            commands
                .spawn((Sprite::from_image(images.add(canvas.to_image())), Anchor::BOTTOM_LEFT, Transform::from_xyz(corner.x, corner.y, z::GROUND)))
                .id(),
        );
    }
    for piece in bake.pieces {
        let spot = &data.pieces[piece.index];
        let center = spot.art_rect().center();
        out.push(commands.spawn(reflection(images, &piece.mirror, center)).id());
        let baked = upload_static(images, &piece.stack);
        let screen_rect = baked.screen_rect(projection::to_screen(center));
        let depth = projection::depth(center);
        let building = Building { rect: spot.footprint(), screen_rect, depth };
        out.push(commands.spawn((static_sprite(&baked, center), building)).id());
        for (i, at) in piece.lights.into_iter().enumerate() {
            // Just over the landmark, under anything drawn in front of it.
            let beacon = commands
                .spawn((
                    Sprite::from_color(Color::srgb(3.2, 0.35, 0.3), Vec2::splat(2.0)),
                    Transform::from_translation(at.round().extend(depth + 0.0005)),
                    Visibility::Hidden,
                    Beacon { phase: i as f32 * 0.37 + center.x * 0.01 },
                ))
                .with_child((Sprite { image: art.halo.clone(), color: Color::srgba(1.0, 1.0, 1.0, 0.8), ..default() }, Transform::from_xyz(0.0, 0.0, -0.0001)))
                .id();
            out.push(beacon);
        }
    }
    // Barges moored out in the harbour basin, mirrored in the water.
    for (i, stack, mirror) in bake.barges {
        let pos = data.barges[i];
        out.push(commands.spawn(reflection(images, &mirror, pos)).id());
        out.push(commands.spawn(static_sprite(&upload_static(images, &stack), pos)).id());
    }
    for (i, mirror) in bake.lamps {
        let spot = &data.lamps[i];
        out.push(commands.spawn(reflection(images, &mirror, spot.pos)).id());
        out.push(commands.spawn(static_sprite(art.lamp(spot.facing), spot.pos)).id());
        let head = spot.pos + spot.facing.vec() * 5.5;
        out.push(commands.spawn((WorldPos(head), Depth::Fixed(z::LIGHT), Sprite::from_image(art.pool.clone()), Transform::default())).id());
        out.push(
            commands
                .spawn((WorldPos(head), Depth::Fixed(z::LIGHT + 0.1), Sprite::from_image(art.streak.clone()), Anchor::TOP_CENTER, Transform::default()))
                .id(),
        );
    }
    for (i, mirror) in bake.props {
        let pos = data.props[i].pos;
        out.push(commands.spawn(reflection(images, &mirror, pos)).id());
        out.push(commands.spawn(static_sprite(&art.props[data.prop_variant[i]], pos)).id());
    }
    for i in bake.signals {
        let spot = &data.signals[i];
        out.push(commands.spawn((dynamic_stack(images, art.signal_frames.clone(), spot.pos, spot.heading), Signal { vertical: spot.vertical })).id());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stacking::raster::{Fit, stack_frame};
    use crate::stacking::render::stack_params;
    use std::collections::HashSet;

    fn data() -> StreamData {
        let island = crate::city::test_island();
        StreamData::new(&island.city, &island.plan)
    }

    fn grid() -> ChunkGrid {
        ChunkGrid::over(&GroundGrid::new(textures::ground_area(&crate::city::test_island().plan)))
    }

    #[test]
    fn a_point_belongs_to_the_chunk_it_is_drawn_in() {
        let grid = grid();
        for world in [Vec2::ZERO, Vec2::new(700.0, 900.0), Vec2::new(1500.0, -100.0), Vec2::splat(1584.0)] {
            let id = grid.of(world);
            assert!(grid.contains(id), "{world} off the grid");
            let screen = projection::to_screen(world);
            let rect = grid.rect(id);
            assert!(screen.cmpge(rect.min).all() && screen.cmplt(rect.max).all(), "{world}: {screen} not in {rect:?}");
        }
        // Chunk borders: the lower edge belongs to the chunk, the upper to the next.
        let corner = grid.origin + Vec2::new(3.0, 2.0) * CHUNK;
        assert_eq!(grid.of_screen(corner), ChunkId(IVec2::new(3, 2)));
        assert_eq!(grid.of_screen(corner - Vec2::splat(0.5)), ChunkId(IVec2::new(2, 1)));
    }

    #[test]
    fn the_view_needs_what_overlaps_it_grown_by_the_cover() {
        let grid = grid();
        let center = grid.origin + Vec2::new(10.5, 6.5) * CHUNK;
        let view = Rect::from_center_size(center, Vec2::new(640.0, 360.0));
        let p = plan(&grid, view, 1, []);
        let needed: HashSet<ChunkId> = p.needed.iter().copied().collect();
        let wanted: HashSet<ChunkId> = p.wanted.iter().copied().collect();
        assert!(needed.is_subset(&wanted));
        for id in grid.within(Rect::from_corners(grid.origin, grid.origin + grid.count.as_vec2() * CHUNK)) {
            let rect = grid.rect(id);
            let overlaps = |by: Vec2| !rect.intersect(grown(view, by)).is_empty();
            assert_eq!(needed.contains(&id), overlaps(COVER), "{id:?}");
            assert_eq!(wanted.contains(&id), overlaps(COVER + Vec2::splat(PREFETCH)), "{id:?}");
        }
        // Nearest first.
        assert!(p.wanted[0] == grid.of_screen(center));
        assert!(p.dropped.is_empty());
        // Off the grid, nothing.
        let far = Rect::from_center_size(grid.origin - Vec2::splat(5000.0), Vec2::new(640.0, 360.0));
        assert!(plan(&grid, far, 1, []).wanted.is_empty());
    }

    #[test]
    fn loaded_chunks_stay_until_the_view_is_well_past_them() {
        let grid = grid();
        let start = grid.origin + Vec2::new(10.5, 6.5) * CHUNK;
        let view_at = |x: f32| Rect::from_center_size(start + Vec2::new(x, 0.0), Vec2::new(640.0, 360.0));
        let held = plan(&grid, view_at(0.0), 1, []).wanted;
        // The leftmost loaded column: dropped only once it is past the hysteresis.
        let left = held.iter().map(|id| id.0.x).min().unwrap();
        let column: Vec<ChunkId> = held.iter().copied().filter(|id| id.0.x == left).collect();
        let edge = grid.rect(column[0]).max.x;
        // Moving right until that column leaves the prefetch area: still held.
        let leaves_wanted = edge + COVER.x + PREFETCH + 320.0 - start.x;
        let p = plan(&grid, view_at(leaves_wanted + 1.0), 1, held.clone());
        assert!(!p.wanted.iter().any(|id| id.0.x == left), "out of the wanted area");
        assert!(p.dropped.is_empty(), "kept by the hysteresis: {:?}", p.dropped);
        // Past the hysteresis too: dropped, and nothing else is.
        let p = plan(&grid, view_at(leaves_wanted + HYSTERESIS + 1.0), 1, held.clone());
        let dropped: HashSet<ChunkId> = p.dropped.iter().copied().collect();
        assert_eq!(dropped, column.iter().copied().collect::<HashSet<_>>());
    }

    #[test]
    fn a_needed_chunk_is_never_dropped() {
        let grid = grid();
        let all = grid.within(Rect::from_corners(grid.origin, grid.origin + grid.count.as_vec2() * CHUNK));
        for (cx, cy) in [(3.0, 2.0), (10.5, 6.5), (0.2, 0.2), (grid.count.x as f32 - 0.5, grid.count.y as f32 - 0.5)] {
            for size in [Vec2::new(1280.0, 720.0), Vec2::new(640.0, 1010.0)] {
                let view = Rect::from_center_size(grid.origin + Vec2::new(cx, cy) * CHUNK, size);
                for zoom in [1, 2, 3] {
                    let p = plan(&grid, view, zoom, all.clone());
                    assert!(p.needed.iter().all(|id| !p.dropped.contains(id)), "{cx},{cy} {size} zoom {zoom}");
                }
            }
        }
    }

    #[test]
    fn every_static_thing_belongs_to_exactly_one_chunk() {
        let data = data();
        let mut seen: HashMap<(Kind, usize), usize> = HashMap::new();
        for (id, c) in &data.index {
            assert!(data.grid.contains(*id), "{id:?} off the grid");
            let lists = [(Kind::Piece, &c.pieces), (Kind::Barge, &c.barges), (Kind::Lamp, &c.lamps), (Kind::Prop, &c.props), (Kind::Signal, &c.signals)];
            for (kind, list) in lists {
                for &i in list {
                    *seen.entry((kind, i)).or_default() += 1;
                }
            }
        }
        let layout = &crate::city::test_island().city;
        let total = layout.buildings.len() + 1 + layout.landmarks.len() + layout.barges.len() + layout.lamps.len() + layout.props.len() + layout.signals.len();
        assert_eq!(seen.len(), total, "every building, landmark, barge, lamp, prop and signal");
        assert!(seen.values().all(|&n| n == 1));
        // Owned by the chunk its ground point is drawn in.
        for (kind, i, at) in data.ground_points() {
            let c = &data.index[&data.grid.of(at)];
            let list = match kind {
                Kind::Piece => &c.pieces,
                Kind::Barge => &c.barges,
                Kind::Lamp => &c.lamps,
                Kind::Prop => &c.props,
                Kind::Signal => &c.signals,
            };
            assert!(list.contains(&i));
        }
    }

    /// How far a stack drawn by the city reaches from its ground point:
    /// left/right, up, and down (its reflection hanging below).
    fn reach(w: usize, d: usize, h: usize) -> Vec2 {
        let params = stack_params(FACING_SOUTH);
        let (width, height, origin) = stack_frame(w, d, h, params, true, Fit::Tight, false);
        let (_, m_height, m_origin) = stack_frame(w, d, h, params, false, Fit::Tight, true);
        let side = origin.0.max(width - origin.0) as f32;
        let up = origin.1 as f32;
        let down = (height - origin.1).max(m_height - m_origin.1) as f32;
        Vec2::new(side, up.max(down))
    }

    #[test]
    fn the_cover_reaches_past_the_tallest_and_widest_sprites() {
        let data = data();
        let mut worst = Vec2::ZERO;
        for piece in &data.pieces {
            let size = (piece.art_rect().size() * PPU).as_uvec2();
            let h = match piece {
                // Floors of 8 voxels, a roof, and maybe a 22-voxel mast (models::building).
                Piece::Building(b) => b.floors * 8 + 5 + 22,
                Piece::Landmark(_) => piece.model().0.h,
            };
            worst = worst.max(reach(size.x as usize, size.y as usize, h));
        }
        // The bound holds for the tallest building as modelled.
        let tallest = data.pieces.iter().filter(|p| matches!(p, Piece::Building(_))).max_by_key(|p| if let Piece::Building(b) = p { b.floors } else { 0 }).unwrap();
        let Piece::Building(b) = tallest else { unreachable!() };
        assert!(tallest.model().0.h <= b.floors * 8 + 5 + 22);
        assert!(worst.y > 250.0, "the radio mast is tall: {worst}");
        assert!(worst.cmple(COVER).all(), "sprites reach {worst}, cover is {COVER}");
        // Lamps, props, signals and barges are small.
        for sheet in [&data.lamp].into_iter().chain(data.barge_sheets.iter()).chain(data.variants.iter().map(|v| &v.1)) {
            assert!(reach(sheet.w, sheet.h, sheet.count).cmple(COVER).all());
        }
    }

    #[test]
    fn the_cover_holds_at_max_zoom_out_in_the_default_window() {
        // At zoom 1 the view is the window; a building just below it still
        // reaches up into it, so its chunk is needed.
        let grid = grid();
        let view = Rect::from_center_size(grid.origin + Vec2::new(11.0, 7.0) * CHUNK, Vec2::new(1280.0, 720.0));
        let needed: HashSet<ChunkId> = plan(&grid, view, 1, []).needed.into_iter().collect();
        let tallest_reach = COVER.y - 1.0;
        let below = Vec2::new(view.center().x, view.min.y - tallest_reach);
        let above = Vec2::new(view.center().x, view.max.y + tallest_reach);
        let side = Vec2::new(view.max.x + COVER.x - 1.0, view.center().y);
        for p in [below, above, side] {
            assert!(needed.contains(&grid.of_screen(p)), "{p}");
        }
    }

    #[test]
    fn a_chunk_bakes_its_ground_and_everything_it_owns() {
        let data = data();
        // The busiest chunk.
        let (&id, contents) = data.index.iter().max_by_key(|(_, c)| c.pieces.len() + c.lamps.len() + c.props.len()).unwrap();
        let bake = data.bake(id);
        assert_eq!(bake.pieces.len(), contents.pieces.len());
        assert_eq!(bake.lamps.len(), contents.lamps.len());
        assert_eq!(bake.props.len(), contents.props.len());
        assert_eq!(bake.signals, contents.signals);
        let (tile, corner) = bake.ground.as_ref().expect("ground under the city");
        let c = CHUNK as usize;
        let expected = (c.min(data.ground.w - id.0.x as usize * c), c.min(data.ground.h - id.0.y as usize * c));
        assert_eq!((tile.w, tile.h), expected);
        assert_eq!(*corner, data.grid.rect(id).min);
        // Baked across cores, the same pictures.
        let now = data.bake_now(&[id]).remove(0);
        assert_eq!(now.ground.as_ref().unwrap().0.px, tile.px);
        let stacks = |b: &ChunkBake| b.pieces.iter().map(|p| (p.index, p.stack.clone())).collect::<HashMap<_, _>>();
        assert_eq!(stacks(&now), stacks(&bake));
    }

    #[test]
    fn one_zoom_step_out_needs_nothing_outside_what_was_wanted() {
        let grid = grid();
        for window in [Vec2::new(1280.0, 720.0), Vec2::new(1920.0, 1080.0)] {
            for (cx, cy) in [(10.5, 6.5), (10.0, 6.0), (3.0, 2.99), (7.01, 4.0), (5.5, 5.0)] {
                let center = grid.origin + Vec2::new(cx, cy) * CHUNK;
                for zoom in [2, 3] {
                    let view = Rect::from_center_size(center, window / zoom as f32);
                    let wanted: HashSet<ChunkId> = plan(&grid, view, zoom, []).wanted.into_iter().collect();
                    let out = Rect::from_center_size(center, window / (zoom - 1) as f32);
                    let z = zoomed_out(view, zoom);
                    assert!(z.min.abs_diff_eq(out.min, 0.01) && z.max.abs_diff_eq(out.max, 0.01), "{z:?} {out:?}");
                    let late: Vec<ChunkId> = plan(&grid, out, zoom - 1, []).needed.into_iter().filter(|id| !wanted.contains(id)).collect();
                    assert!(late.is_empty(), "{window} at {cx},{cy}: zoom {zoom} -> {} needs {late:?}", zoom - 1);
                    // Held chunks are kept while the zoomed-out view still wants them.
                    let dropped = plan(&grid, view, zoom, wanted.iter().copied()).dropped;
                    assert!(dropped.is_empty(), "{dropped:?}");
                }
                // At the widest zoom there is no further step out.
                let widest = Rect::from_center_size(center, window);
                assert_eq!(zoomed_out(widest, MIN_ZOOM), widest);
            }
        }
    }

    #[test]
    fn a_batch_bake_times_each_chunk_on_its_own() {
        let data = data();
        let (&busy, _) = data.index.iter().max_by_key(|(_, c)| c.pieces.len()).unwrap();
        let bare = data.grid.within(Rect::from_corners(data.grid.origin, data.grid.origin + data.grid.count.as_vec2() * CHUNK));
        let bare = *bare.iter().find(|id| !data.index.contains_key(id)).expect("a chunk with only ground");
        let bakes = data.bake_now(&[busy, bare]);
        assert!(bakes[1].ms < bakes[0].ms, "ground only {} ms, busiest {} ms", bakes[1].ms, bakes[0].ms);
    }

    #[test]
    fn edge_tiles_are_clipped_to_the_ground() {
        let data = data();
        let corner = ChunkId(data.grid.count - 1);
        let (tile, at) = data.ground_tile(corner).unwrap();
        assert_eq!(tile.w, data.ground.w - (corner.0.x as usize) * CHUNK as usize);
        assert_eq!(tile.h, data.ground.h - (corner.0.y as usize) * CHUNK as usize);
        assert_eq!(at, data.grid.rect(corner).min);
        assert!(data.ground_tile(ChunkId(data.grid.count)).is_none());
    }
}
