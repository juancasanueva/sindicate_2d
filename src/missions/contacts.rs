//! The contacts standing at their corners: Vera outside her shop, Marta
//! outside her laundromat, Teo outside his radio station. Each has their own
//! look, a glow at their feet, a marker over their head that pulses while they
//! have work, and a dot on the minimap. Walk up and press E to talk.

use std::sync::Arc;

use bevy::prelude::*;

use super::Mission;
use crate::art::models::{Look, palette};
use crate::art::textures;
use crate::city::City;
use crate::city::layout::{BLOCK, CityLayout, ROAD_HALF, SIDEWALK, nearest_line};
use crate::hud::minimap::MapMarker;
use crate::player::{Player, TalkTo, Talker, person_frames};
use crate::projection::{self, z};
use crate::stacking::render::{Heading, WorldPos, dynamic_stack};
use crate::stacking::sheet::{SliceSheet, Voxel};
use crate::story::{Contact, Dialogue, Story};

/// Screen pixels from a contact's feet to their marker.
const MARKER_LIFT: f32 = 36.0;

/// Where each contact stands: Vera on the sidewalk by her garage door, the
/// others by the south-east corner of their block, in front of its buildings
/// so the camera always sees them; stepped west along the sidewalk until
/// clear of lamp posts, signals and street furniture.
pub fn spot(contact: Contact, layout: &CityLayout) -> Vec2 {
    let inset = ROAD_HALF + SIDEWALK / 2.0;
    let start = match contact {
        Contact::Vera => {
            let drop = layout.garage_drop;
            Vec2::new(drop.x + 34.0, nearest_line(drop.y) as f32 * BLOCK + inset)
        }
        Contact::Marta => Vec2::new(2.0 * BLOCK - inset, 5.0 * BLOCK + inset),
        Contact::Teo => Vec2::new(7.0 * BLOCK - inset, BLOCK + inset),
    };
    let walls = layout.walls();
    (0..12)
        .map(|k| start - Vec2::X * (k as f32 * 4.0))
        .find(|p| walls.iter().all(|w| crate::vehicle::physics::circle_vs_rect(*p, 4.0, *w).is_none()))
        .unwrap_or(start)
}

pub fn look(contact: Contact) -> Look {
    match contact {
        // Orange overalls, grey hair.
        Contact::Vera => Look { shirt: Voxel::solid(214, 118, 40), pants: Voxel::solid(150, 82, 30), skin: palette::SKIN[0], hair: palette::HAIR[2] },
        // A long teal coat.
        Contact::Marta => Look { shirt: Voxel::solid(34, 150, 140), pants: Voxel::solid(28, 30, 40), skin: palette::SKIN[1], hair: palette::HAIR[1] },
        // A violet bomber jacket.
        Contact::Teo => Look { shirt: Voxel::solid(160, 64, 190), pants: palette::PANTS[2], skin: palette::SKIN[2], hair: palette::HAIR[0] },
    }
}

#[derive(Resource)]
pub struct ContactArt {
    frames: Vec<Vec<Arc<SliceSheet>>>,
    glows: Vec<Handle<Image>>,
}

impl FromWorld for ContactArt {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        Self {
            frames: Contact::ALL.iter().map(|&c| person_frames(look(c))).collect(),
            glows: Contact::ALL.iter().map(|c| images.add(textures::light_pool(20.0, c.color(), 0.55).to_image())).collect(),
        }
    }
}

/// The marker over a contact's head.
#[derive(Component)]
pub struct HeadMarker;

pub fn spawn_contacts(mut commands: Commands, mut images: ResMut<Assets<Image>>, art: Res<ContactArt>, city: Res<City>) {
    // Facing the street, towards the camera.
    let facing = projection::from_camera(Vec2::new(0.4, -1.0)).to_angle();
    for contact in Contact::ALL {
        let [r, g, b] = contact.color();
        let glow = |k: f32| Color::srgb(r as f32 / 255.0 * k, g as f32 / 255.0 * k, b as f32 / 255.0 * k);
        commands
            .spawn((
                dynamic_stack(&mut images, art.frames[contact.index()].clone(), spot(contact, &city.0), facing),
                contact,
                Talker,
                MapMarker { color: [r, g, b, 255], size: 2, rim: true },
                Name::new(contact.name()),
            ))
            .with_children(|parent| {
                parent.spawn((Sprite::from_image(art.glows[contact.index()].clone()), Transform::from_xyz(0.0, 0.0, z::UNDER_OBJECTS)));
                parent.spawn((
                    Sprite::from_color(glow(2.2), Vec2::splat(5.0)),
                    Transform::from_xyz(0.0, MARKER_LIFT, 0.5).with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4)),
                    HeadMarker,
                ));
            });
    }
}

/// E next to a contact: they talk, and start their next job if you are free.
pub fn talk(
    mut talks: MessageReader<TalkTo>,
    contacts: Query<(&Contact, &WorldPos)>,
    mut story: ResMut<Story>,
    mut dialogue: ResMut<Dialogue>,
    mut mission: ResMut<Mission>,
) {
    for TalkTo(entity) in talks.read() {
        let Ok((&contact, at)) = contacts.get(*entity) else { continue };
        let free = story.job().is_none();
        let lines = story.talk(contact);
        if free && let Some(job) = story.job() {
            mission.begin(contact, job, at.0);
            info!("talk: {} gives {job:?}", contact.name());
        } else {
            info!("talk: {} says {:?}", contact.name(), lines.first().map(|l| l.1));
        }
        dialogue.open(&lines);
    }
}

/// Contacts turn to face the player when near; their marker bobs, bright
/// and pulsing while they have work, dim otherwise.
#[allow(clippy::type_complexity)]
pub fn idle(
    time: Res<Time>,
    story: Res<Story>,
    player: Single<&WorldPos, With<Player>>,
    mut contacts: Query<(&Contact, &WorldPos, &mut Heading, &Children), Without<Player>>,
    mut markers: Query<(&mut Transform, &mut Sprite), With<HeadMarker>>,
) {
    let t = time.elapsed_secs();
    for (contact, at, mut heading, children) in &mut contacts {
        let to = player.0 - at.0;
        if to.length() < 70.0 && to.length() > 1.0 {
            let want = to.to_angle();
            // Turn in steps so the stack isn't redrawn every frame.
            if crate::vehicle::ai::wrap_angle(want - heading.0).abs() > 0.3 {
                heading.0 = want;
            }
        }
        let work = story.has_work(*contact);
        let [r, g, b] = contact.color();
        let k = if work { 1.6 + 0.9 * (t * 4.0).sin().abs() } else { 0.5 };
        for child in children {
            if let Ok((mut transform, mut sprite)) = markers.get_mut(*child) {
                transform.translation.y = MARKER_LIFT + if work { (t * 3.0).sin() * 2.0 } else { 0.0 };
                sprite.color = Color::srgb(r as f32 / 255.0 * k, g as f32 / 255.0 * k, b as f32 / 255.0 * k);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city::layout::on_road;
    use crate::vehicle::physics::circle_vs_rect;

    #[test]
    fn contacts_stand_on_sidewalks_far_apart_and_clear_of_walls() {
        let layout = CityLayout::generate(crate::city::CITY_SEED);
        let walls = layout.walls();
        let spots: Vec<Vec2> = Contact::ALL.iter().map(|&c| spot(c, &layout)).collect();
        for (i, p) in spots.iter().enumerate() {
            assert!(!on_road(*p), "{p} on the road");
            assert!(walls.iter().all(|w| circle_vs_rect(*p, 3.0, *w).is_none()), "{p} inside a wall");
            assert!(layout.landmarks.iter().all(|l| !l.art_rect().inflate(3.0).contains(*p)), "{p} under a landmark");
            assert!(!crate::city::layout::is_water(*p), "{p} in the water");
            for q in &spots[i + 1..] {
                assert!(p.distance(*q) > 400.0, "{p} and {q} too close");
            }
        }
        // Vera is by her shop, where cars are delivered; each stands in their own district.
        assert!(spots[0].distance(layout.garage_drop) < 60.0);
        use crate::city::layout::{District, district_at};
        assert_eq!(spots.iter().map(|p| district_at(*p)).collect::<Vec<_>>(), [District::LanternMile, District::KettleRow, District::Cutwater]);
    }

    #[test]
    fn every_contact_looks_different() {
        let looks: Vec<Voxel> = Contact::ALL.iter().map(|&c| look(c).shirt).chain([Look::police().shirt, Look::rival().shirt]).collect();
        for (i, a) in looks.iter().enumerate() {
            assert!(looks[i + 1..].iter().all(|b| b != a));
        }
    }
}
