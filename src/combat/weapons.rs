//! The player's guns and gear: a few weapons switched with Q, ammo, body
//! armour, the guns and vests that downed police leave behind, and weapon
//! caches with rockets and grenades.

use bevy::prelude::*;

use super::{Downed, Health, Knocked, MAX_ARMOUR};
use crate::art::{models, textures};
use crate::city::City;
use crate::game::{GameRng, dt};
use crate::hud::Toast;
use crate::player::Player;
use crate::projection::z;
use crate::stacking::render::{Baked, WorldPos, bake, static_sprite};
use crate::stacking::sheet::Voxel;
use crate::util::rng::Rng;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weapon {
    Pistol,
    Smg,
    Shotgun,
    /// Fires a rocket that explodes on whatever it hits.
    Rocket,
    /// Throws a grenade in an arc; it goes off after its fuse.
    Grenade,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponSpec {
    pub name: &'static str,
    /// Seconds between shots.
    pub interval: f32,
    /// Damage of each pellet.
    pub damage: f32,
    pub pellets: usize,
    /// Each pellet turns up to this many radians off the aim.
    pub spread: f32,
    pub range: f32,
    pub max_ammo: u32,
}

impl Weapon {
    pub const ALL: [Weapon; 5] = [Weapon::Pistol, Weapon::Smg, Weapon::Shotgun, Weapon::Rocket, Weapon::Grenade];

    pub fn spec(self) -> WeaponSpec {
        match self {
            Weapon::Pistol => WeaponSpec { name: "PISTOL", interval: 0.28, damage: 34.0, pellets: 1, spread: 0.02, range: 230.0, max_ammo: 120 },
            Weapon::Smg => WeaponSpec { name: "SMG", interval: 0.09, damage: 18.0, pellets: 1, spread: 0.09, range: 200.0, max_ammo: 300 },
            Weapon::Shotgun => WeaponSpec { name: "SHOTGUN", interval: 0.8, damage: 22.0, pellets: 6, spread: 0.26, range: 120.0, max_ammo: 40 },
            // Explosives do their damage through the blast, not the shot.
            Weapon::Rocket => WeaponSpec { name: "ROCKETS", interval: 1.2, damage: 0.0, pellets: 1, spread: 0.0, range: 320.0, max_ammo: 4 },
            Weapon::Grenade => WeaponSpec { name: "GRENADES", interval: 0.8, damage: 0.0, pellets: 1, spread: 0.0, range: super::explosives::THROW_RANGE, max_ammo: 6 },
        }
    }
}

/// The weapons the player carries, each with its ammo, and the one in hand.
#[derive(Component, Debug)]
pub struct Arsenal {
    slots: Vec<(Weapon, u32)>,
    current: usize,
}

impl Arsenal {
    pub const START_AMMO: u32 = 36;

    pub fn starting() -> Self {
        Self { slots: vec![(Weapon::Pistol, Self::START_AMMO)], current: 0 }
    }

    /// The weapon in hand and its ammo.
    pub fn current(&self) -> (Weapon, u32) {
        self.slots[self.current]
    }

    /// Ammo carried for `weapon`, or `None` if it isn't carried.
    pub fn ammo(&self, weapon: Weapon) -> Option<u32> {
        self.slots.iter().find(|(w, _)| *w == weapon).map(|(_, ammo)| *ammo)
    }

    /// Switches to the next weapon carried.
    pub fn cycle(&mut self) {
        self.current = (self.current + 1) % self.slots.len();
    }

    /// Uses one round of the weapon in hand; `None` when it is empty.
    pub fn take_shot(&mut self) -> Option<Weapon> {
        let (weapon, ammo) = &mut self.slots[self.current];
        (*ammo > 0).then(|| {
            *ammo -= 1;
            *weapon
        })
    }

    /// Picks up a weapon or ammo for one carried; returns the rounds that fit.
    pub fn add(&mut self, weapon: Weapon, ammo: u32) -> u32 {
        let index = match self.slots.iter().position(|(w, _)| *w == weapon) {
            Some(index) => index,
            None => {
                self.slots.push((weapon, 0));
                self.slots.len() - 1
            }
        };
        let carried = &mut self.slots[index].1;
        let taken = ammo.min(weapon.spec().max_ammo - *carried);
        *carried += taken;
        taken
    }
}

/// Directions of the pellets of one shot aimed along `dir`.
pub fn pellet_dirs(dir: Vec2, spec: &WeaponSpec, rng: &mut Rng) -> Vec<Vec2> {
    (0..spec.pellets).map(|_| Vec2::from_angle(rng.range_f32(-spec.spread, spec.spread)).rotate(dir)).collect()
}

/// Something lying on the street for the player to walk over.
#[derive(Component, Clone, Copy, Debug)]
pub enum Pickup {
    Gun(Weapon, u32),
    Vest(f32),
}

/// Seconds before a pickup is gone.
#[derive(Component)]
pub struct PickupLife(f32);

/// A police officer, even once knocked down (unlike `Officer`).
#[derive(Component)]
pub struct Cop;

const PICKUP_TIME: f32 = 45.0;
const PICKUP_REACH: f32 = 7.0;

#[derive(Resource)]
pub struct PickupArt {
    smg: Baked,
    shotgun: Baked,
    vest: Baked,
    glow: Handle<Image>,
    rocket_crate: Baked,
    grenade_crate: Baked,
    rocket_glow: Handle<Image>,
    grenade_glow: Handle<Image>,
}

/// Rocket and grenade crates glow in these colors.
const ROCKET_ACCENT: Voxel = Voxel::glow(255, 120, 40);
const GRENADE_ACCENT: Voxel = Voxel::glow(110, 255, 90);

impl FromWorld for PickupArt {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        let mut bake_model = |model: crate::stacking::sheet::VoxelModel| bake(&mut images, &model.to_slice_sheet(), 0.6);
        Self {
            smg: bake_model(models::gun(14, models::palette::NEON[1])),
            shotgun: bake_model(models::gun(20, models::palette::NEON[2])),
            vest: bake_model(models::vest()),
            rocket_crate: bake_model(models::cache_crate(ROCKET_ACCENT)),
            grenade_crate: bake_model(models::cache_crate(GRENADE_ACCENT)),
            glow: images.add(textures::light_pool(9.0, [255, 210, 140], 0.5).to_image()),
            rocket_glow: images.add(textures::light_pool(30.0, [255, 130, 50], 0.7).to_image()),
            grenade_glow: images.add(textures::light_pool(30.0, [120, 255, 100], 0.6).to_image()),
        }
    }
}

/// What a downed officer drops: always a gun with some ammo, sometimes a vest.
pub fn officer_drop(rng: &mut Rng) -> Vec<Pickup> {
    let gun = if rng.chance(0.6) { Pickup::Gun(Weapon::Smg, rng.range_i32(30, 60) as u32) } else { Pickup::Gun(Weapon::Shotgun, rng.range_i32(6, 12) as u32) };
    let mut drops = vec![gun];
    if rng.chance(0.35) {
        drops.push(Pickup::Vest(50.0));
    }
    drops
}

pub fn switch_weapon(keys: Res<ButtonInput<KeyCode>>, mut toast: ResMut<Toast>, mut arsenal: Single<&mut Arsenal, With<Player>>) {
    if keys.just_pressed(KeyCode::KeyQ) {
        arsenal.cycle();
        let (weapon, ammo) = arsenal.current();
        toast.show(format!("{}  {ammo}", weapon.spec().name));
    }
}

pub fn drop_gear(
    mut commands: Commands,
    art: Res<PickupArt>,
    mut rng: ResMut<GameRng>,
    downed: Query<&WorldPos, (Added<Knocked>, With<Cop>)>,
) {
    for pos in &downed {
        for (i, pickup) in officer_drop(&mut rng.0).into_iter().enumerate() {
            spawn_pickup(&mut commands, &art, pickup, pos.0 + Vec2::new(5.0 * i as f32 - 2.0, -3.0 * i as f32 + 4.0));
        }
    }
}

/// Puts a pickup on the street with a small glow under it.
pub fn spawn_pickup(commands: &mut Commands, art: &PickupArt, pickup: Pickup, at: Vec2) {
    let baked = match pickup {
        Pickup::Gun(Weapon::Shotgun, _) => &art.shotgun,
        Pickup::Gun(..) => &art.smg,
        Pickup::Vest(_) => &art.vest,
    };
    commands.spawn((static_sprite(baked, at), pickup, PickupLife(PICKUP_TIME))).with_child((
        Sprite::from_image(art.glow.clone()),
        Transform::from_xyz(0.0, 0.0, z::UNDER_OBJECTS),
    ));
}

/// Seconds before a cache that was taken is stocked again.
pub const CACHE_RESPAWN: f32 = 60.0;
const CACHE_REACH: f32 = 10.0;

/// A weapon cache on the sidewalk. Walking over it takes what it holds; it
/// is stocked again `CACHE_RESPAWN` seconds later.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Cache {
    pub weapon: Weapon,
    pub ammo: u32,
    /// Seconds until it is stocked again; 0 while stocked.
    pub empty_for: f32,
}

impl Cache {
    pub fn new(rockets: bool) -> Self {
        if rockets {
            Self { weapon: Weapon::Rocket, ammo: 3, empty_for: 0.0 }
        } else {
            Self { weapon: Weapon::Grenade, ammo: 4, empty_for: 0.0 }
        }
    }

    pub fn stocked(&self) -> bool {
        self.empty_for <= 0.0
    }

    /// Empties the cache and returns what it held, if it was stocked.
    pub fn take(&mut self) -> Option<(Weapon, u32)> {
        self.stocked().then(|| {
            self.empty_for = CACHE_RESPAWN;
            (self.weapon, self.ammo)
        })
    }

    /// Advances the restock timer; true on the tick it is stocked again.
    pub fn tick(&mut self, dt: f32) -> bool {
        if self.stocked() {
            return false;
        }
        self.empty_for -= dt;
        self.stocked()
    }
}

/// Puts a crate at every cache spot of the city.
pub fn spawn_caches(mut commands: Commands, art: Res<PickupArt>, city: Res<City>) {
    for spot in &city.0.caches {
        let (baked, glow) = if spot.rockets { (&art.rocket_crate, &art.rocket_glow) } else { (&art.grenade_crate, &art.grenade_glow) };
        commands.spawn((static_sprite(baked, spot.pos), Cache::new(spot.rockets), Name::new("weapon cache"))).with_child((
            Sprite::from_image(glow.clone()),
            Transform::from_xyz(0.0, 0.0, z::UNDER_OBJECTS),
        ));
    }
}

pub fn collect_caches(
    time: Res<Time>,
    downed: Res<Downed>,
    mut toast: ResMut<Toast>,
    player: Single<(&Player, &WorldPos, &mut Arsenal)>,
    mut caches: Query<(&WorldPos, &mut Cache, &mut Visibility), Without<Player>>,
) {
    let (player, pos, mut arsenal) = player.into_inner();
    let can_take = player.driving.is_none() && downed.0.is_none();
    for (at, mut cache, mut visibility) in &mut caches {
        if cache.tick(dt(&time)) {
            *visibility = Visibility::Inherited;
        }
        if !can_take || !cache.stocked() || at.0.distance(pos.0) > CACHE_REACH {
            continue;
        }
        // Full up: leave it for later.
        let taken = arsenal.add(cache.weapon, cache.ammo);
        if taken == 0 {
            toast.show_once("Can't carry any more.");
            continue;
        }
        cache.take();
        *visibility = Visibility::Hidden;
        toast.show(format!("{} +{taken}", cache.weapon.spec().name));
        info!("cache: took {} x{taken} at {:.0}", cache.weapon.spec().name, at.0);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn collect_pickups(
    mut commands: Commands,
    time: Res<Time>,
    downed: Res<Downed>,
    mut toast: ResMut<Toast>,
    player: Single<(&Player, &WorldPos, &mut Arsenal, &mut Health)>,
    mut pickups: Query<(Entity, &WorldPos, &Pickup, &mut PickupLife, &mut Visibility)>,
) {
    let (player, pos, mut arsenal, mut health) = player.into_inner();
    let can_take = player.driving.is_none() && downed.0.is_none();
    for (entity, at, pickup, mut life, mut visibility) in &mut pickups {
        life.0 -= dt(&time);
        if life.0 <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        // Blink in the last few seconds.
        let blink = life.0 < 5.0 && (life.0 * 6.0) as i32 % 2 == 0;
        *visibility = if blink { Visibility::Hidden } else { Visibility::Inherited };
        if !can_take || at.0.distance(pos.0) > PICKUP_REACH {
            continue;
        }
        match *pickup {
            Pickup::Gun(weapon, ammo) => {
                let taken = arsenal.add(weapon, ammo);
                toast.show(format!("{} +{taken}", weapon.spec().name));
            }
            Pickup::Vest(armour) => {
                health.armour = (health.armour + armour).min(MAX_ARMOUR);
                toast.show("ARMOUR");
            }
        }
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shots_use_ammo_until_the_gun_is_empty() {
        let mut arsenal = Arsenal::starting();
        for _ in 0..Arsenal::START_AMMO {
            assert_eq!(arsenal.take_shot(), Some(Weapon::Pistol));
        }
        assert_eq!(arsenal.take_shot(), None);
        assert_eq!(arsenal.current(), (Weapon::Pistol, 0));
    }

    #[test]
    fn q_cycles_through_the_weapons_carried() {
        let mut arsenal = Arsenal::starting();
        arsenal.cycle();
        assert_eq!(arsenal.current().0, Weapon::Pistol, "only one weapon");
        arsenal.add(Weapon::Shotgun, 8);
        arsenal.add(Weapon::Smg, 40);
        let seen: Vec<Weapon> = (0..3).map(|_| {
            arsenal.cycle();
            arsenal.current().0
        }).collect();
        assert_eq!(seen, [Weapon::Shotgun, Weapon::Smg, Weapon::Pistol]);
    }

    #[test]
    fn picked_up_ammo_never_passes_the_weapon_maximum() {
        let mut arsenal = Arsenal::starting();
        let max = Weapon::Pistol.spec().max_ammo;
        assert_eq!(arsenal.add(Weapon::Pistol, 1000), max - Arsenal::START_AMMO);
        assert_eq!(arsenal.current().1, max);
        assert_eq!(arsenal.add(Weapon::Pistol, 5), 0);
        assert_eq!(arsenal.add(Weapon::Shotgun, 12), 12);
    }

    #[test]
    fn pellets_fan_out_within_the_spread() {
        let mut rng = Rng::new(4);
        let dir = Vec2::new(0.6, 0.8);
        for weapon in [Weapon::Pistol, Weapon::Smg, Weapon::Shotgun] {
            let spec = weapon.spec();
            let pellets = pellet_dirs(dir, &spec, &mut rng);
            assert_eq!(pellets.len(), spec.pellets);
            assert!(pellets.iter().all(|p| p.angle_to(dir).abs() <= spec.spread + 1e-5 && (p.length() - 1.0).abs() < 1e-4));
        }
        let shot = pellet_dirs(dir, &Weapon::Shotgun.spec(), &mut rng);
        assert!(shot.windows(2).any(|w| w[0] != w[1]), "a shotgun spreads");
    }

    #[test]
    fn explosives_join_the_q_cycle_only_once_carried() {
        let mut arsenal = Arsenal::starting();
        assert_eq!(arsenal.add(Weapon::Rocket, 10), Weapon::Rocket.spec().max_ammo, "few rockets fit");
        arsenal.add(Weapon::Grenade, 2);
        let seen: Vec<_> = (0..3).map(|_| {
            arsenal.cycle();
            arsenal.current()
        }).collect();
        assert_eq!(seen, [(Weapon::Rocket, 4), (Weapon::Grenade, 2), (Weapon::Pistol, Arsenal::START_AMMO)]);
        assert!(Weapon::Rocket.spec().interval > Weapon::Shotgun.spec().interval, "slow to reload");
        assert_eq!(Weapon::Grenade.spec().max_ammo, 6);
    }

    #[test]
    fn a_cache_restocks_a_minute_after_it_is_taken() {
        let mut cache = Cache::new(true);
        assert_eq!(cache.take(), Some((Weapon::Rocket, 3)));
        assert_eq!(cache.take(), None, "empty right after");
        let mut t = 0.0;
        while !cache.tick(0.5) {
            t += 0.5;
            assert_eq!(cache.take(), None, "still empty at {t}");
            assert!(t < CACHE_RESPAWN + 1.0, "never restocked");
        }
        assert!((t + 0.5 - CACHE_RESPAWN).abs() < 1e-3, "restocked after {t}");
        assert!(!cache.tick(0.5), "restocks once");
        assert_eq!(cache.take(), Some((Weapon::Rocket, 3)));
        assert_eq!(Cache::new(false).weapon, Weapon::Grenade);
    }

    #[test]
    fn officers_always_drop_a_gun() {
        let mut rng = Rng::new(2);
        let mut vests = 0;
        for _ in 0..100 {
            let drops = officer_drop(&mut rng);
            assert!(matches!(drops[0], Pickup::Gun(Weapon::Smg | Weapon::Shotgun, ammo) if ammo > 0));
            vests += drops.iter().filter(|d| matches!(d, Pickup::Vest(_))).count();
        }
        assert!((15..60).contains(&vests), "{vests}");
    }
}
