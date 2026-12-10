//! Typed cheat codes. Letters typed anywhere build up a short rolling
//! buffer; when it ends with a code word the cheat is applied and named in a
//! toast. Case doesn't matter; any other character typed (a digit, a space,
//! punctuation) starts the word over; keys that type nothing (Shift, arrows)
//! are ignored. The letters still do what they do in the game while typed.

use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::prelude::*;

use crate::combat::weapons::{Arsenal, Weapon};
use crate::combat::{Health, MAX_ARMOUR};
use crate::crime::Heat;
use crate::game::GameSet;
use crate::hud::Toast;
use crate::jobs::Wallet;
use crate::player::Player;
use crate::stacking::render::WorldPos;
use crate::vehicle::Car;
use crate::vehicle::damage::{Burning, Wrecked};

// Runs after the input systems, so a code ending in N names the cheat, not the
// radio station the N also tuned.

/// Letters kept: enough for the longest code.
pub const BUFFER: usize = 16;
/// Cash the money cheat adds.
pub const CASH: i32 = 10_000;
/// Cars this close to the player catch fire with the torch cheat.
pub const TORCH_RADIUS: f32 = 260.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cheat {
    /// Every weapon, at full ammo (rockets and grenades included).
    IronRain,
    /// Full health and armour.
    Stitches,
    /// No heat: the police forget you.
    ColdCase,
    /// Every car near the player catches fire.
    TorchSong,
    /// Cash in hand.
    DeepPockets,
}

impl Cheat {
    pub const ALL: [Cheat; 5] = [Cheat::IronRain, Cheat::Stitches, Cheat::ColdCase, Cheat::TorchSong, Cheat::DeepPockets];

    /// The word to type.
    pub fn code(self) -> &'static str {
        match self {
            Cheat::IronRain => "IRONRAIN",
            Cheat::Stitches => "STITCHES",
            Cheat::ColdCase => "COLDCASE",
            Cheat::TorchSong => "TORCHSONG",
            Cheat::DeepPockets => "DEEPPOCKETS",
        }
    }

    /// The toast shown when it works.
    pub fn toast(self) -> &'static str {
        match self {
            Cheat::IronRain => "IRON RAIN: every weapon, full ammo",
            Cheat::Stitches => "STITCHES: health and armour full",
            Cheat::ColdCase => "COLD CASE: the police forget you",
            Cheat::TorchSong => "TORCH SONG: the street is on fire",
            Cheat::DeepPockets => "DEEP POCKETS: +$10,000",
        }
    }
}

/// The letters typed lately.
#[derive(Resource, Default, Debug)]
pub struct CheatBuffer {
    typed: String,
}

impl CheatBuffer {
    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// Takes one typed character; returns the cheat whose code it completes.
    pub fn type_char(&mut self, c: char) -> Option<Cheat> {
        if !c.is_ascii_alphabetic() {
            self.typed.clear();
            return None;
        }
        self.typed.push(c.to_ascii_uppercase());
        if self.typed.len() > BUFFER {
            self.typed.remove(0);
        }
        let hit = Cheat::ALL.into_iter().find(|cheat| self.typed.ends_with(cheat.code()));
        if hit.is_some() {
            self.typed.clear();
        }
        hit
    }

    /// Takes a run of typed text; returns every cheat completed, in order.
    pub fn type_text(&mut self, text: &str) -> Vec<Cheat> {
        text.chars().filter_map(|c| self.type_char(c)).collect()
    }
}

/// Every weapon carried at its maximum ammo.
pub fn iron_rain(arsenal: &mut Arsenal) {
    for weapon in Weapon::ALL {
        arsenal.add(weapon, weapon.spec().max_ammo);
    }
}

/// Health and armour full.
pub fn stitches(health: &mut Health) {
    health.hp = health.max;
    health.armour = MAX_ARMOUR;
}

/// No heat. With none, cruisers stop chasing and leave, officers stop
/// shooting, and roadblocks and the helicopter are called off.
pub fn cold_case(heat: &mut Heat) {
    heat.level = 0.0;
}

/// The cars to set on fire: every intact one within `TORCH_RADIUS` of
/// `center`, except the one the player is driving.
pub fn torch_targets(center: Vec2, driving: Option<Entity>, cars: impl IntoIterator<Item = (Entity, Vec2, bool)>) -> Vec<Entity> {
    cars.into_iter()
        .filter(|&(entity, pos, intact)| intact && Some(entity) != driving && pos.distance(center) <= TORCH_RADIUS)
        .map(|(entity, _, _)| entity)
        .collect()
}

pub fn deep_pockets(wallet: &mut Wallet) {
    wallet.cash += CASH;
}

pub struct CheatsPlugin;

impl Plugin for CheatsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CheatBuffer>().add_systems(Update, type_cheats.after(GameSet::Input).before(GameSet::Ai));
    }
}

type PlayerParts<'a> = (&'a Player, &'a WorldPos, &'a mut Health, &'a mut Arsenal);

#[allow(clippy::too_many_arguments)]
fn type_cheats(
    mut typing: MessageReader<KeyboardInput>,
    mut buffer: ResMut<CheatBuffer>,
    mut toast: ResMut<Toast>,
    mut wallet: ResMut<Wallet>,
    mut heat: ResMut<Heat>,
    player: Single<PlayerParts>,
    mut cars: Query<(Entity, &mut Car, Has<Burning>, Has<Wrecked>)>,
) {
    let mut cheats = Vec::new();
    for key in typing.read() {
        if key.state != ButtonState::Pressed || key.repeat {
            continue;
        }
        if let Some(text) = &key.text {
            cheats.extend(buffer.type_text(text));
        }
    }
    if cheats.is_empty() {
        return;
    }
    let (driver, pos, mut health, mut arsenal) = player.into_inner();
    for cheat in cheats {
        match cheat {
            Cheat::IronRain => iron_rain(&mut arsenal),
            Cheat::Stitches => stitches(&mut health),
            Cheat::ColdCase => cold_case(&mut heat),
            Cheat::DeepPockets => deep_pockets(&mut wallet),
            Cheat::TorchSong => {
                let all = cars.iter().map(|(e, car, burning, wrecked)| (e, car.state.pos, !burning && !wrecked && car.health > 0.0));
                for entity in torch_targets(pos.0, driver.driving, all.collect::<Vec<_>>()) {
                    // A dead engine catches fire (the same path a crash takes).
                    if let Ok((_, mut car, _, _)) = cars.get_mut(entity) {
                        car.health = 0.0;
                    }
                }
            }
        }
        info!("cheat: {}", cheat.code());
        toast.show(cheat.toast());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_typed_at_the_end_of_the_buffer_fires_once() {
        for cheat in Cheat::ALL {
            let mut buffer = CheatBuffer::default();
            assert_eq!(buffer.type_text(cheat.code()), vec![cheat], "{cheat:?}");
            assert_eq!(buffer.typed(), "", "the buffer starts over after a hit");
            assert!(buffer.type_text(&cheat.code()[1..]).is_empty(), "the tail alone is not the code");
        }
    }

    #[test]
    fn case_does_not_matter_and_junk_before_the_code_is_fine() {
        let mut buffer = CheatBuffer::default();
        assert_eq!(buffer.type_text("wasdqeColdCase"), vec![Cheat::ColdCase]);
        assert_eq!(buffer.type_text("stitches"), vec![Cheat::Stitches]);
    }

    #[test]
    fn a_partial_code_does_nothing_until_it_is_finished() {
        let mut buffer = CheatBuffer::default();
        assert!(buffer.type_text("IRONRAI").is_empty());
        assert_eq!(buffer.typed(), "IRONRAI");
        assert_eq!(buffer.type_char('n'), Some(Cheat::IronRain));
    }

    #[test]
    fn a_code_restarted_halfway_still_counts() {
        // "TORCH" then the whole word again: the code is matched at the end.
        let mut buffer = CheatBuffer::default();
        assert_eq!(buffer.type_text("TORCHTORCHSONG"), vec![Cheat::TorchSong]);
        // Two codes back to back both fire.
        assert_eq!(buffer.type_text("COLDCASEDEEPPOCKETS"), vec![Cheat::ColdCase, Cheat::DeepPockets]);
    }

    #[test]
    fn other_characters_start_the_word_over() {
        let mut buffer = CheatBuffer::default();
        assert!(buffer.type_text("COLD CASE").is_empty());
        assert!(buffer.type_text("STITCH3ES").is_empty());
        assert_eq!(buffer.typed(), "ES");
        assert_eq!(buffer.type_text("1stitches"), vec![Cheat::Stitches]);
    }

    #[test]
    fn the_buffer_stays_bounded() {
        let mut buffer = CheatBuffer::default();
        assert!(buffer.type_text(&"Q".repeat(500)).is_empty());
        assert_eq!(buffer.typed().len(), BUFFER);
        assert_eq!(buffer.type_text("DEEPPOCKETS"), vec![Cheat::DeepPockets]);
        assert!(Cheat::ALL.iter().all(|c| c.code().len() <= BUFFER));
    }

    #[test]
    fn no_code_ends_another_and_none_is_borrowed() {
        for a in Cheat::ALL {
            for b in Cheat::ALL {
                assert!(a == b || !a.code().ends_with(b.code()), "{a:?} ends with {b:?}");
            }
        }
        for borrowed in ["GUNSGUNS", "ASPIRINE", "LEAVEME", "BIGBANG", "FATCAT"] {
            assert!(Cheat::ALL.iter().all(|c| c.code() != borrowed));
        }
    }

    #[test]
    fn iron_rain_fills_every_weapon() {
        let mut arsenal = Arsenal::starting();
        iron_rain(&mut arsenal);
        for weapon in Weapon::ALL {
            assert_eq!(arsenal.ammo(weapon), Some(weapon.spec().max_ammo), "{weapon:?}");
        }
        assert_eq!(arsenal.current().0, Weapon::Pistol, "the weapon in hand stays");
    }

    #[test]
    fn stitches_fills_health_and_armour() {
        let mut health = Health::new(100.0);
        health.hurt(80.0);
        stitches(&mut health);
        assert_eq!((health.hp, health.armour), (100.0, MAX_ARMOUR));
    }

    #[test]
    fn cold_case_clears_the_heat() {
        let mut heat = Heat::default();
        heat.level = 4.5;
        cold_case(&mut heat);
        assert_eq!(heat.stars(), 0);
    }

    #[test]
    fn deep_pockets_adds_cash() {
        let mut wallet = Wallet { cash: 250 };
        deep_pockets(&mut wallet);
        assert_eq!(wallet.cash, 250 + CASH);
    }

    #[test]
    fn torch_song_picks_intact_cars_nearby_but_not_the_players() {
        let [near, far, wreck, mine] = [0, 1, 2, 3].map(Entity::from_raw_u32).map(Option::unwrap);
        let cars = [
            (near, Vec2::new(100.0, 50.0), true),
            (far, Vec2::new(TORCH_RADIUS + 10.0, 0.0), true),
            (wreck, Vec2::new(10.0, 0.0), false),
            (mine, Vec2::ZERO, true),
        ];
        assert_eq!(torch_targets(Vec2::ZERO, Some(mine), cars), vec![near]);
        assert_eq!(torch_targets(Vec2::ZERO, None, cars), vec![near, mine]);
    }
}
