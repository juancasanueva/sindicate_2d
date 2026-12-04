//! The story: Vera Kask, who runs a body shop, wants the five grand you owe
//! her. She hands out jobs in short dialogues (Space to continue); every
//! payout goes to the debt until you are square, then the money is yours.

use bevy::prelude::*;

use crate::city::layout::{BLOCK, Dir, GRID, ROAD_HALF, lane_point};
use crate::game::{GameRng, GameSet};
use crate::jobs::{Wallet, Waypoint};
use crate::player::Player;
use crate::stacking::render::WorldPos;
use crate::util::rng::Rng;
use crate::vehicle::damage::Wrecked;
use crate::vehicle::{BeamImage, Car, CarArt, CarKind, spawn_civilian};

/// What you owe Vera at the start.
pub const DEBT: i32 = 5000;
pub const CONTACT: &str = "VERA";
const TORCH_PAY: i32 = 900;
const COP_CAR_PAY: i32 = 1200;
/// A clean car needs this much health.
pub const CLEAN: f32 = 80.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// Any civilian car that still runs; paid by condition.
    AnyCar,
    /// A civilian car without a scratch; paid half again.
    CleanCar,
    /// Burn a marked parked car.
    Torch,
    /// A police car, with the heat lost.
    CopCar,
}

pub struct Chapter {
    pub job: Job,
    pub intro: &'static [&'static str],
    pub outro: &'static [&'static str],
}

pub const OPENING: &[&str] = &[
    "You're up. Good. The rain's been rattling my shutters all night.",
    "My tow truck is at the bottom of the canal, kid, and you were the one driving it.",
    "Five grand. That's what you owe me, and I don't do payment plans.",
    "So you work it off. Cars come in, parts go out, and I keep every cent until we're square.",
];

pub const CHAPTERS: &[Chapter] = &[
    Chapter {
        job: Job::AnyCar,
        intro: &["Start easy. Bring me something with four wheels. The fewer dents, the more it's worth."],
        outro: &["Not bad. The fender's seen better nights, but it'll strip fine."],
    },
    Chapter {
        job: Job::CleanCar,
        intro: &["I've got a buyer who wants a clean one. No dents, no scrapes.", "If it has a scratch on it, don't bother parking it in my bay."],
        outro: &["Look at that paint. You might actually be good at this."],
    },
    Chapter {
        job: Job::Torch,
        intro: &[
            "Different kind of job. Somebody parked a sedan where it hurts my business.",
            "I marked it on your map. Turn it into a bonfire. Shoot it, ram it, I don't care how.",
        ],
        outro: &["Saw the smoke from here. Pretty."],
    },
    Chapter {
        job: Job::CopCar,
        intro: &["The cruisers have the best engines in town. Bring me one.", "And lose the heat before you pull in. I mean it."],
        outro: &["A cop car in my bay. I'm going to have nightmares. Good ones."],
    },
];

/// Work that repeats once the chapters run out, until the debt is gone and after.
const MORE_WORK: &[&str] = &["Keep them coming. Any car, the cleaner the better."];

pub const ENDING: &[&str] = &[
    "That's it. We're square, kid. The tow truck is forgiven.",
    "The door's open if you want more work. From now on, the money's all yours.",
];

#[derive(Resource, Debug)]
pub struct Story {
    pub debt: i32,
    /// Index into `CHAPTERS`; past the end means free work.
    pub chapter: usize,
}

impl Default for Story {
    fn default() -> Self {
        Self { debt: DEBT, chapter: 0 }
    }
}

impl Story {
    pub fn job(&self) -> Job {
        CHAPTERS.get(self.chapter).map_or(Job::AnyCar, |c| c.job)
    }

    pub fn square(&self) -> bool {
        self.debt <= 0
    }

    /// Pays for the finished job: the debt first, the rest into the wallet.
    /// Moves to the next job and returns what Vera says about it.
    pub fn finish(&mut self, payout: i32, wallet: &mut Wallet) -> Vec<&'static str> {
        let was_square = self.square();
        let to_debt = payout.min(self.debt.max(0));
        self.debt -= to_debt;
        wallet.cash += payout - to_debt;
        let mut lines: Vec<&'static str> = CHAPTERS.get(self.chapter).map_or(&[][..], |c| c.outro).to_vec();
        self.chapter += 1;
        if self.square() && !was_square {
            lines.extend(ENDING);
            self.chapter = self.chapter.max(CHAPTERS.len());
        } else {
            lines.extend(self.intro());
        }
        lines
    }

    /// Vera's lines that start the current job.
    pub fn intro(&self) -> &'static [&'static str] {
        CHAPTERS.get(self.chapter).map_or(MORE_WORK, |c| c.intro)
    }

    /// The job box line for the current job.
    pub fn objective(&self) -> &'static str {
        match self.job() {
            Job::AnyCar => "Bring Vera a car. She pays by condition.",
            Job::CleanCar => "Bring Vera a clean car: no dents, 80% or better.",
            Job::Torch => "Burn the marked car. Shoot it or ram it until it blows.",
            Job::CopCar => "Steal a police car and lose the heat.",
        }
    }

    /// The job box line about money.
    pub fn progress(&self, wallet: &Wallet) -> String {
        if self.square() {
            format!("Square with Vera. Yours: {}", crate::hud::format_cash(wallet.cash))
        } else {
            format!("You owe Vera {}", crate::hud::format_cash(self.debt))
        }
    }
}

impl Job {
    /// Whether Vera takes this car for the job, or what she says if not.
    pub fn accepts(self, kind: CarKind, health: f32) -> Result<(), &'static str> {
        if health <= 0.0 {
            return Err("This wreck is worth nothing.");
        }
        match (self, kind) {
            (Job::CopCar, CarKind::Police) => Ok(()),
            (Job::CopCar, _) => Err("I asked for a cop car."),
            (_, CarKind::Police) => Err("A cop car? Not yet. Get it out of my bay."),
            (Job::CleanCar, _) if health < CLEAN => Err("Too banged up. I said clean."),
            (Job::Torch, _) => Err("I don't want it, I want that sedan burning."),
            _ => Ok(()),
        }
    }

    /// What Vera pays for a car delivered with `health`.
    pub fn payout(self, health: f32, rng: &mut Rng) -> i32 {
        let base = 150 + (health * 2.5) as i32 + rng.range_i32(0, 60);
        match self {
            Job::AnyCar => base,
            Job::CleanCar => base * 3 / 2,
            Job::CopCar => COP_CAR_PAY,
            Job::Torch => TORCH_PAY,
        }
    }
}

/// Lines on screen, one at a time; Space shows the next.
#[derive(Resource, Default, Debug)]
pub struct Dialogue {
    lines: Vec<&'static str>,
    at: usize,
}

impl Dialogue {
    pub fn open(&mut self, lines: &[&'static str]) {
        self.lines = lines.to_vec();
        self.at = 0;
    }

    /// The line showing, if the dialogue is open.
    pub fn line(&self) -> Option<&'static str> {
        self.lines.get(self.at).copied()
    }

    pub fn advance(&mut self) {
        self.at = (self.at + 1).min(self.lines.len());
    }

    /// "2/4"-style position, for the hint.
    pub fn position(&self) -> (usize, usize) {
        (self.at + 1, self.lines.len())
    }
}

/// The parked car Vera wants burnt.
#[derive(Component)]
pub struct TorchTarget;

pub struct StoryPlugin;

impl Plugin for StoryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Story>()
            .init_resource::<Dialogue>()
            .add_systems(Startup, spawn_dialogue_box)
            .add_systems(PostStartup, open_story)
            .add_systems(Update, advance_dialogue.in_set(GameSet::Input))
            .add_systems(Update, torch_job.in_set(GameSet::Rules))
            .add_systems(Update, show_dialogue.in_set(GameSet::Present));
    }
}

fn open_story(story: Res<Story>, mut dialogue: ResMut<Dialogue>) {
    let mut lines = OPENING.to_vec();
    lines.extend(story.intro());
    dialogue.open(&lines);
}

fn advance_dialogue(keys: Res<ButtonInput<KeyCode>>, mut dialogue: ResMut<Dialogue>) {
    if dialogue.line().is_some() && keys.just_pressed(KeyCode::Space) {
        dialogue.advance();
    }
}

/// Puts the marked car somewhere across town, points the GPS at it, and
/// pays when it has burnt out.
#[allow(clippy::too_many_arguments)]
fn torch_job(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    art: Res<CarArt>,
    beam: Res<BeamImage>,
    mut rng: ResMut<GameRng>,
    (mut story, mut wallet, mut dialogue, mut waypoint): (ResMut<Story>, ResMut<Wallet>, ResMut<Dialogue>, ResMut<Waypoint>),
    player: Single<&WorldPos, With<Player>>,
    targets: Query<(Entity, &Car, Has<Wrecked>), With<TorchTarget>>,
) {
    if story.job() != Job::Torch {
        return;
    }
    match targets.iter().next() {
        Some((entity, _, true)) => {
            commands.entity(entity).remove::<TorchTarget>();
            let lines = story.finish(TORCH_PAY, &mut wallet);
            dialogue.open(&lines);
        }
        Some((_, car, false)) => waypoint.0 = Some(car.state.pos),
        None => {
            let rng = &mut rng.0;
            let pos = loop {
                let dir = *rng.pick(&[Dir::East, Dir::North]);
                let road = rng.range_i32(1, GRID - 1);
                let along = rng.range_i32(0, GRID - 1) as f32 * BLOCK + rng.range_f32(ROAD_HALF + 30.0, BLOCK - ROAD_HALF - 30.0);
                // The curb lane, so traffic can pass.
                let pos = lane_point(dir, road, along);
                if (450.0..900.0).contains(&pos.distance(player.0)) {
                    break pos;
                }
            };
            let heading = Dir::East.vec().to_angle();
            let car = spawn_civilian(&mut commands, &mut images, &art, &beam, rng, pos, heading);
            commands.entity(car).insert(TorchTarget);
            waypoint.0 = Some(pos);
        }
    }
}

#[derive(Component)]
struct DialogueBox;

#[derive(Component)]
enum DialogueText {
    Line,
    Hint,
}

fn spawn_dialogue_box(mut commands: Commands) {
    let amber = Color::srgb(1.0, 0.72, 0.32);
    let font = |size: f32| TextFont { font_size: FontSize::Px(size), ..default() };
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                bottom: px(150),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Visibility::Hidden,
            DialogueBox,
        ))
        .with_children(|row| {
            row.spawn((
                Node {
                    width: px(600),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    padding: UiRect::axes(px(16), px(12)),
                    border: UiRect::top(px(2)),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.04, 0.05, 0.1, 0.9)),
                BorderColor::all(amber.with_alpha(0.7)),
            ))
            .with_children(|panel| {
                panel.spawn((Text::new(CONTACT), font(12.0), TextColor(amber)));
                panel.spawn((Text::new(""), font(17.0), TextColor(Color::srgb(0.85, 0.88, 0.96)), DialogueText::Line));
                panel.spawn((
                    Node { align_self: AlignSelf::FlexEnd, ..default() },
                    Text::new(""),
                    font(11.0),
                    TextColor(Color::srgba(0.7, 0.75, 0.85, 0.6)),
                    DialogueText::Hint,
                ));
            });
        });
}

fn show_dialogue(dialogue: Res<Dialogue>, mut panel: Single<&mut Visibility, With<DialogueBox>>, mut texts: Query<(&DialogueText, &mut Text)>) {
    let Some(line) = dialogue.line() else {
        **panel = Visibility::Hidden;
        return;
    };
    **panel = Visibility::Inherited;
    let (n, of) = dialogue.position();
    for (kind, mut text) in &mut texts {
        let content = match kind {
            DialogueText::Line => line.to_string(),
            DialogueText::Hint => format!("{n}/{of}   SPACE"),
        };
        if text.0 != content {
            text.0 = content;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payouts_clear_the_debt_before_filling_the_wallet() {
        let mut story = Story::default();
        let mut wallet = Wallet::default();
        story.finish(400, &mut wallet);
        assert_eq!((story.debt, wallet.cash), (DEBT - 400, 0));
        story.debt = 100;
        let lines = story.finish(350, &mut wallet);
        assert_eq!((story.debt, wallet.cash), (0, 250));
        assert!(story.square());
        assert_eq!(&lines[lines.len() - ENDING.len()..], ENDING, "the ending plays once square");
        let after = story.finish(300, &mut wallet);
        assert_eq!(wallet.cash, 550);
        assert!(!after.iter().any(|l| ENDING.contains(l)), "only once");
    }

    #[test]
    fn jobs_run_in_order_then_repeat_any_car() {
        let mut story = Story::default();
        let mut wallet = Wallet::default();
        let mut jobs = vec![story.job()];
        for _ in 0..5 {
            let lines = story.finish(10, &mut wallet);
            assert!(!lines.is_empty());
            jobs.push(story.job());
        }
        assert_eq!(jobs, [Job::AnyCar, Job::CleanCar, Job::Torch, Job::CopCar, Job::AnyCar, Job::AnyCar]);
    }

    #[test]
    fn finishing_a_job_says_the_outro_then_the_next_intro() {
        let mut story = Story::default();
        let lines = story.finish(10, &mut Wallet::default());
        assert_eq!(lines[0], CHAPTERS[0].outro[0]);
        assert_eq!(lines[lines.len() - 1], *CHAPTERS[1].intro.last().unwrap());
    }

    #[test]
    fn vera_takes_only_the_car_the_job_asks_for() {
        assert!(Job::AnyCar.accepts(CarKind::Civilian, 30.0).is_ok());
        assert!(Job::AnyCar.accepts(CarKind::Civilian, 0.0).is_err());
        assert!(Job::AnyCar.accepts(CarKind::Police, 100.0).is_err());
        assert!(Job::CleanCar.accepts(CarKind::Civilian, CLEAN).is_ok());
        assert_eq!(Job::CleanCar.accepts(CarKind::Civilian, CLEAN - 1.0), Err("Too banged up. I said clean."));
        assert!(Job::CopCar.accepts(CarKind::Police, 50.0).is_ok());
        assert!(Job::CopCar.accepts(CarKind::Civilian, 100.0).is_err());
        assert!(Job::Torch.accepts(CarKind::Civilian, 100.0).is_err());
    }

    #[test]
    fn clean_cars_pay_more_than_any_car() {
        let any = Job::AnyCar.payout(100.0, &mut Rng::new(1));
        let clean = Job::CleanCar.payout(100.0, &mut Rng::new(1));
        assert_eq!(clean, any * 3 / 2);
        assert!(Job::AnyCar.payout(100.0, &mut Rng::new(1)) > Job::AnyCar.payout(20.0, &mut Rng::new(1)));
    }

    #[test]
    fn space_walks_through_the_lines_then_closes() {
        let mut dialogue = Dialogue::default();
        assert_eq!(dialogue.line(), None);
        dialogue.open(&["one", "two"]);
        assert_eq!((dialogue.line(), dialogue.position()), (Some("one"), (1, 2)));
        dialogue.advance();
        assert_eq!(dialogue.line(), Some("two"));
        dialogue.advance();
        dialogue.advance();
        assert_eq!(dialogue.line(), None);
    }
}
