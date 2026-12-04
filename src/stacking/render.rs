//! Bevy side of sprite stacking: stacks become `Image`s drawn by ordinary
//! sprites, so they share the engine's renderer, camera and sorting.

use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;

use super::raster::{Fit, StackImage, StackParams, rasterize_fit};
use super::sheet::SliceSheet;
use crate::art::models::palette::OUTLINE;
use crate::projection::{self, SQUASH};

/// Screen pixels between slices.
pub const SPACING: f32 = 1.0;
/// Turning stacks are redrawn when their turn moves by this many degrees.
const TURN_STEP_DEG: f32 = 2.0;

/// Where an object touches the ground, in world units.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct WorldPos(pub Vec2);

/// World heading in radians, 0 = +x. Turning stacks follow it.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Heading(pub f32);

/// Draw order: sorted by ground point, or a fixed layer.
#[derive(Component, Clone, Copy, Debug, Default)]
pub enum Depth {
    #[default]
    Sorted,
    Fixed(f32),
}

/// A stack redrawn at runtime when its heading or frame changes.
#[derive(Component)]
pub struct DynamicStack {
    frames: Vec<Arc<SliceSheet>>,
    pub frame: usize,
    image: Handle<Image>,
    drawn: (i32, usize),
}

pub fn stack_params(heading: f32) -> StackParams {
    StackParams::new(projection::screen_turn(heading), SQUASH, SPACING)
}

fn turn_key(heading: f32) -> i32 {
    let degrees = projection::screen_turn(heading).to_degrees().rem_euclid(360.0);
    (degrees / TURN_STEP_DEG).round() as i32 % (360.0 / TURN_STEP_DEG) as i32
}

fn key_heading(key: i32) -> f32 {
    projection::heading_for_turn((key as f32 * TURN_STEP_DEG).to_radians())
}

/// Uploads a rasterized stack and returns the anchor that puts its ground
/// point on the entity's translation.
pub fn upload(images: &mut Assets<Image>, stack: &StackImage) -> (Handle<Image>, Anchor) {
    let image = Image::new(
        Extent3d { width: stack.width as u32, height: stack.height as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        stack.to_rgba_bytes(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    let anchor = Anchor(Vec2::new(
        stack.origin.0 as f32 / stack.width as f32 - 0.5,
        0.5 - stack.origin.1 as f32 / stack.height as f32,
    ));
    (images.add(image), anchor)
}

/// A stack drawn once, with where its pixels land relative to its ground point.
pub struct Baked {
    pub image: Handle<Image>,
    pub anchor: Anchor,
    pub size: Vec2,
    /// Ground point inside the image, in pixels from the top-left corner.
    pub origin: Vec2,
}

impl Baked {
    /// Screen rectangle covered when the ground point sits at `screen`.
    pub fn screen_rect(&self, screen: Vec2) -> Rect {
        let top_left = Vec2::new(screen.x - self.origin.x, screen.y + self.origin.y);
        Rect::from_corners(top_left, top_left + Vec2::new(self.size.x, -self.size.y))
    }
}

/// Draws a stack that never turns. Pure CPU work, safe to run on any thread.
pub fn draw_static(sheet: &SliceSheet, heading: f32) -> StackImage {
    rasterize_fit(sheet, stack_params(heading), Some(OUTLINE), Fit::Tight)
}

pub fn bake(images: &mut Assets<Image>, sheet: &SliceSheet, heading: f32) -> Baked {
    upload_static(images, &draw_static(sheet, heading))
}

/// Uploads a stack drawn by `draw_static`.
pub fn upload_static(images: &mut Assets<Image>, stack: &StackImage) -> Baked {
    let (image, anchor) = upload(images, stack);
    Baked {
        image,
        anchor,
        size: Vec2::new(stack.width as f32, stack.height as f32),
        origin: Vec2::new(stack.origin.0 as f32, stack.origin.1 as f32),
    }
}

/// A baked stack that never turns, as a plain sprite.
pub fn static_sprite(baked: &Baked, pos: Vec2) -> impl Bundle + use<> {
    (WorldPos(pos), Depth::Sorted, Sprite::from_image(baked.image.clone()), baked.anchor, Transform::default())
}

/// Bakes a stack that never turns into a plain sprite.
pub fn static_stack(images: &mut Assets<Image>, sheet: &SliceSheet, heading: f32, pos: Vec2) -> impl Bundle + use<> {
    static_sprite(&bake(images, sheet, heading), pos)
}

/// A stack that turns with its `Heading`; `frames` are alternative sheets
/// (for example flashing sirens) that share one size.
impl DynamicStack {
    pub fn frames(&self) -> &[Arc<SliceSheet>] {
        &self.frames
    }

    /// Swaps the art (same size), for example for a dented car; redrawn next frame.
    pub fn set_frames(&mut self, frames: Vec<Arc<SliceSheet>>) {
        self.frames = frames;
        self.drawn = (i32::MIN, usize::MAX);
    }
}

pub fn dynamic_stack(
    images: &mut Assets<Image>,
    frames: Vec<Arc<SliceSheet>>,
    pos: Vec2,
    heading: f32,
) -> impl Bundle + use<> {
    let key = turn_key(heading);
    let stack = rasterize_fit(&frames[0], stack_params(key_heading(key)), Some(OUTLINE), Fit::AnyTurn);
    let (image, anchor) = upload(images, &stack);
    (
        WorldPos(pos),
        Heading(heading),
        Depth::Sorted,
        Sprite::from_image(image.clone()),
        anchor,
        Transform::default(),
        DynamicStack { frames, frame: 0, image, drawn: (key, 0) },
    )
}

pub fn redraw_dynamic_stacks(mut images: ResMut<Assets<Image>>, mut stacks: Query<(&Heading, &mut DynamicStack)>) {
    for (heading, mut stack) in &mut stacks {
        let key = turn_key(heading.0);
        let frame = stack.frame.min(stack.frames.len() - 1);
        if stack.drawn == (key, frame) {
            continue;
        }
        let drawn = rasterize_fit(&stack.frames[frame], stack_params(key_heading(key)), Some(OUTLINE), Fit::AnyTurn);
        if let Some(mut image) = images.get_mut(&stack.image) {
            image.data = Some(drawn.to_rgba_bytes());
        }
        stack.drawn = (key, frame);
    }
}

/// Puts every world object on whole screen pixels and sorts it by its ground point.
pub fn place_on_screen(mut objects: Query<(&WorldPos, &Depth, &mut Transform)>) {
    for (pos, depth, mut transform) in &mut objects {
        let screen = projection::to_screen(pos.0);
        let z = match depth {
            Depth::Sorted => projection::depth(pos.0),
            Depth::Fixed(z) => *z,
        };
        transform.translation = screen.extend(z);
    }
}

/// Bevy 0.20 draws sprites as 2D meshes and only works out their draw
/// order when the mesh or material changes, not when they move. Touching
/// the mesh of every sprite whose depth changed makes it sort again.
/// Runs after depths are set and before transforms propagate, so the global
/// depth is still last frame's. Children (lights under cars) are skipped:
/// their local depth never matches their global one.
pub fn resort_moved_sprites(mut sprites: Query<(&Transform, &GlobalTransform, &mut Mesh2d), Without<ChildOf>>) {
    for (transform, global, mut mesh) in &mut sprites {
        if transform.translation.z != global.translation().z {
            mesh.set_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sprites_whose_depth_changed_sort_again() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let sprite = |z: f32, drawn: f32| (Transform::from_xyz(0.0, 0.0, z), GlobalTransform::from_xyz(0.0, 0.0, drawn), Mesh2d::default());
        let moved = world.spawn(sprite(30.4, 30.2)).id();
        let still = world.spawn(sprite(30.2, 30.2)).id();
        let tick = |world: &World, e: Entity| world.entity(e).get_ref::<Mesh2d>().unwrap().last_changed();
        let before = (tick(&world, moved), tick(&world, still));
        world.increment_change_tick();
        world.run_system_once(resort_moved_sprites).unwrap();
        assert_ne!(tick(&world, moved), before.0);
        assert_eq!(tick(&world, still), before.1);
    }

    #[test]
    fn quantized_heading_round_trips() {
        for key in [0, 1, 45, 90, 179] {
            assert_eq!(turn_key(key_heading(key)), key);
        }
    }

    #[test]
    fn small_heading_changes_do_not_force_a_redraw() {
        assert_eq!(turn_key(0.3), turn_key(0.3 + 0.2f32.to_radians()));
    }
}
