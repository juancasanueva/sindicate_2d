//! The story: Vera Kask, who runs a body shop, wants the five grand you owe
//! her. She and two other contacts around town (Marta Quill at her
//! laundromat, Teo Varga at his pirate radio station) hand out jobs in short
//! dialogues (E to talk, Space to continue). One job at a time; every payout
//! goes to the debt until you are square, then the money is yours. When
//! Marta's and Teo's work is done, Vera has one last, bigger job.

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
const TORCH_PAY: i32 = 900;
const COP_CAR_PAY: i32 = 1200;
const CHASE_PAY: i32 = 700;
const GETAWAY_PAY: i32 = 800;
const DEFEND_PAY: i32 = 900;
const BOMB_PAY: i32 = 1000;
const FINALE_PAY: i32 = 2500;
/// A clean car needs this much health.
pub const CLEAN: f32 = 80.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Job {
    /// Any civilian car that still runs; paid by condition.
    AnyCar,
    /// A civilian car without a scratch; paid half again.
    CleanCar,
    /// Burn a marked parked car.
    Torch,
    /// A police car, with the heat lost.
    CopCar,
    /// Run down a fleeing courier, take the bag it drops, bring it back.
    Chase,
    /// Wait at a pickup until the alarm goes, then lose the heat in time.
    Getaway,
    /// Hold a corner against waves of armed rivals.
    Defend,
    /// Drive a rigged car across town without dropping under its speed.
    SpeedBomb,
    /// Vera's last job: a chase, a bomb run and a getaway in one.
    Finale,
}

impl Job {
    /// Jobs finished by driving a car into Vera's bay.
    pub fn delivers_car(self) -> bool {
        matches!(self, Job::AnyCar | Job::CleanCar | Job::CopCar)
    }
}

/// Someone who hands out work, standing at their own corner of the city.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Component)]
pub enum Contact {
    /// Vera Kask, the body shop. You owe her.
    Vera,
    /// Marta Quill, the all-night laundromat.
    Marta,
    /// Teo Varga, Radio Undertow.
    Teo,
}

/// A line of dialogue and who says it.
pub type Line = (Contact, &'static str);

pub struct Chapter {
    pub job: Job,
    pub intro: &'static [&'static str],
    pub outro: &'static [&'static str],
}

/// What a contact says outside their jobs.
struct Voice {
    /// Asked while you work for somebody else.
    busy: &'static str,
    /// Asked while you are on their job.
    reminder: &'static str,
    /// Nothing left to give.
    idle: &'static str,
    /// Asked again after a failed job, before the intro.
    retry: &'static str,
    /// The job just failed.
    failed: &'static str,
}

impl Contact {
    pub const ALL: [Contact; 3] = [Contact::Vera, Contact::Marta, Contact::Teo];

    pub fn index(self) -> usize {
        self as usize
    }

    /// Name on the dialogue box.
    pub fn name(self) -> &'static str {
        match self {
            Contact::Vera => "VERA",
            Contact::Marta => "MARTA",
            Contact::Teo => "TEO",
        }
    }

    /// Name in a sentence.
    pub fn title(self) -> &'static str {
        match self {
            Contact::Vera => "Vera",
            Contact::Marta => "Marta",
            Contact::Teo => "Teo",
        }
    }

    /// Their color: marker, glow and minimap dot.
    pub fn color(self) -> [u8; 3] {
        match self {
            Contact::Vera => [255, 170, 60],
            Contact::Marta => [70, 230, 210],
            Contact::Teo => [230, 110, 255],
        }
    }

    pub fn chain(self) -> &'static [Chapter] {
        match self {
            Contact::Vera => CHAPTERS,
            Contact::Marta => MARTA,
            Contact::Teo => TEO,
        }
    }

    fn voice(self) -> &'static Voice {
        match self {
            Contact::Vera => &Voice {
                busy: "You're running someone else's errand. Finish it, then we'll talk.",
                reminder: "You've already got my job. Get to it.",
                idle: "Nothing tonight. Get some sleep.",
                retry: "Again. Try not to embarrass me this time.",
                failed: "That fell apart. Come back when you're ready to do it right.",
            },
            Contact::Marta => &Voice {
                busy: "You've got someone else's job in your pocket. Finish it, then talk to me.",
                reminder: "My job is still waiting. The map knows where.",
                idle: "Nothing in the wash tonight. Come back when the city gets dirty again.",
                retry: "Again, then. Properly this time.",
                failed: "That went badly. Come and see me when you're ready to try again.",
            },
            Contact::Teo => &Voice {
                busy: "Whoa, you've already got a job going. One thing at a time, friend.",
                reminder: "You're still on my thing, right? Right. Go, go.",
                idle: "No work, just music tonight. Stay tuned.",
                retry: "Take two. Rolling.",
                failed: "Ugh. Dead air. Come back and we'll try it again.",
            },
        }
    }
}

pub const OPENING: &[&str] = &[
    "You're up. Good. The rain's been rattling my shutters all night.",
    "My tow truck is at the bottom of the canal, kid, and you were the one driving it.",
    "Five grand. That's what you owe me, and I don't do payment plans.",
    "So you work it off. Cars come in, parts go out, and I keep every cent until we're square.",
];

/// Vera's jobs. The last one waits until Marta and Teo have nothing left for you.
pub const CHAPTERS: &[Chapter] = &[
    Chapter {
        job: Job::AnyCar,
        intro: &["Start easy. Bring me something with four wheels. The fewer dents, the more it's worth."],
        outro: &[
            "Not bad. The fender's seen better nights, but it'll strip fine.",
            "Two friends of mine have work too. Marta, at her laundromat up north-west, and Teo, at his radio shack down south-east.",
            "They're on your map. Whatever they pay comes to me first, remember. Come back to me when you want the next car.",
        ],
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
    Chapter {
        job: Job::Finale,
        intro: &[
            "Sit down, kid. The Glass Saints sent word: they want my shop. They asked nicely, which means they won't ask twice.",
            "So we go first. Their courier is running tonight's take across town. Take the bag off him.",
            "Then they've got a car parked full of their own surprise. Drive it to their door, and don't you dare slow down.",
            "After that, every cop in the city will want you. Shake them and come home.",
        ],
        outro: &[
            "The Saints are picking glass out of their hair, the shop's still mine, and you're still breathing.",
            "Rain's letting up. First time in a month. Go get some sleep, partner.",
        ],
    },
];

pub const MARTA: &[Chapter] = &[
    Chapter {
        job: Job::Chase,
        intro: &[
            "You're Vera's driver. I'm Marta. I wash things: shirts, sheets, money.",
            "A Glass Saints courier is carrying a bag of mine across town. I want it back before it dries.",
            "He spooks easily and drives fast. Ram him until his car gives up, then bring me the bag.",
        ],
        outro: &["Every bill accounted for. You're cleaner than you look."],
    },
    Chapter {
        job: Job::Defend,
        intro: &[
            "The Saints want my drop corner. They'll come by car, three times, and they'll come shooting.",
            "Stand on that corner until they stop coming. If you walk away, they keep it.",
        ],
        outro: &["Three cars, no survivors standing. The corner is mine again."],
    },
];

pub const TEO: &[Chapter] = &[
    Chapter {
        job: Job::Getaway,
        intro: &[
            "Teo. Radio Undertow, the only station that plays after midnight. Listen, I need a hand.",
            "My transmitter parts are at a pawn shop whose owner is, let's say, not selling. Wait out back while I work the door.",
            "When the alarm goes, every siren in town comes running. Lose them before the clock runs out, then come back here.",
        ],
        outro: &["We're back on the air! Hear that hiss? That's freedom, man."],
    },
    Chapter {
        job: Job::SpeedBomb,
        intro: &[
            "Bad news: the Saints left a car outside my building with a bomb in it.",
            "Good news: it only goes off if the car slows down. Get it rolling, keep it fast, take it to the far side of town.",
            "Once it's armed, don't drop under the line. Not for more than a heartbeat. Park it there and walk away.",
        ],
        outro: &["You did it and you've still got all your fingers. Next song's for you."],
    },
];

/// Vera's repeat work: any car, when she has nothing else.
const MORE_WORK: &[&str] = &["Keep them coming. Any car, the cleaner the better."];
/// Vera's chain is done but the others still have work for you.
const NUDGE: &str = "Marta and Teo still have work for you. Finish theirs, then come back. I've got something bigger.";
/// Said after a repeat car.
const REPEAT_OUTRO: &str = "Another one for the pile.";
/// Said by whoever hands out the last job before Vera's finale opens.
const FINALE_READY: &str = "Vera's been calling around for you. Sounds like something big. Go and see her.";

pub const ENDING: &[&str] = &[
    "That's it. We're square, kid. The tow truck is forgiven.",
    "The door's open if you want more work. From now on, the money's all yours.",
];

#[derive(Resource, Debug)]
pub struct Story {
    pub debt: i32,
    /// Jobs finished in each contact's chain, by `Contact::index`.
    pub done: [usize; 3],
    /// The job under way, and who gave it.
    pub active: Option<(Contact, Job)>,
    /// The last job that failed, so its contact mentions it when asked again.
    failed: Option<(Contact, Job)>,
}

impl Default for Story {
    fn default() -> Self {
        Self { debt: DEBT, done: [0; 3], active: None, failed: None }
    }
}

impl Story {
    /// The job under way, if any.
    pub fn job(&self) -> Option<Job> {
        self.active.map(|(_, job)| job)
    }

    pub fn square(&self) -> bool {
        self.debt <= 0
    }

    /// Whether every job of the contact's chain is done.
    pub fn chain_done(&self, contact: Contact) -> bool {
        self.done[contact.index()] >= contact.chain().len()
    }

    /// Vera's finale opens once Marta and Teo have nothing left.
    pub fn finale_open(&self) -> bool {
        self.chain_done(Contact::Marta) && self.chain_done(Contact::Teo)
    }

    /// The chapter the contact is up to, if it can be given now.
    fn chapter(&self, contact: Contact) -> Option<&'static Chapter> {
        let chapter = contact.chain().get(self.done[contact.index()])?;
        (chapter.job != Job::Finale || self.finale_open()).then_some(chapter)
    }

    /// The job the contact would give if asked now.
    pub fn offer(&self, contact: Contact) -> Option<Job> {
        match (self.chapter(contact), contact) {
            (Some(chapter), _) => Some(chapter.job),
            (None, Contact::Vera) => Some(Job::AnyCar),
            (None, _) => None,
        }
    }

    /// Whether the contact has a job for you right now (nothing else under way).
    pub fn has_work(&self, contact: Contact) -> bool {
        self.active.is_none() && self.offer(contact).is_some()
    }

    /// Talks to a contact: starts their next job if you are free and they
    /// have one, and returns what they say.
    pub fn talk(&mut self, contact: Contact) -> Vec<Line> {
        let voice = contact.voice();
        match self.active {
            Some((who, _)) if who == contact => return vec![(contact, voice.reminder)],
            Some(_) => return vec![(contact, voice.busy)],
            None => {}
        }
        let Some(job) = self.offer(contact) else { return vec![(contact, voice.idle)] };
        let mut lines = Vec::new();
        if self.failed == Some((contact, job)) {
            lines.push(voice.retry);
        }
        match self.chapter(contact) {
            Some(chapter) => lines.extend(chapter.intro),
            None if self.done[contact.index()] < contact.chain().len() => lines.extend([NUDGE].iter().chain(MORE_WORK)),
            None => lines.extend(MORE_WORK),
        }
        self.active = Some((contact, job));
        lines.into_iter().map(|line| (contact, line)).collect()
    }

    /// Pays for the finished job: the debt first, the rest into the wallet.
    /// The contact moves on to their next job; returns what is said about it.
    pub fn finish(&mut self, payout: i32, wallet: &mut Wallet) -> Vec<Line> {
        let Some((contact, job)) = self.active.take() else { return Vec::new() };
        let was_square = self.square();
        let to_debt = payout.min(self.debt.max(0));
        self.debt -= to_debt;
        wallet.cash += payout - to_debt;
        self.failed = None;
        let was_open = self.finale_open();
        let mut lines: Vec<Line> = match self.chapter(contact) {
            Some(chapter) if chapter.job == job => {
                self.done[contact.index()] += 1;
                chapter.outro.iter().map(|line| (contact, *line)).collect()
            }
            _ => vec![(contact, REPEAT_OUTRO)],
        };
        if self.square() && !was_square {
            lines.extend(ENDING.iter().map(|line| (Contact::Vera, *line)));
        }
        if self.finale_open() && !was_open {
            lines.push((contact, FINALE_READY));
        }
        lines
    }

    /// The job under way failed: nothing is paid, the contact will give the
    /// same job again. Returns what they say.
    pub fn fail(&mut self) -> Vec<Line> {
        let Some((contact, job)) = self.active.take() else { return Vec::new() };
        self.failed = Some((contact, job));
        vec![(contact, contact.voice().failed)]
    }

    /// The job box line for the current car job, or for no job at all. Jobs
    /// with their own rules (see `missions`) write their own.
    pub fn objective(&self) -> &'static str {
        match self.job() {
            None => "Find work: walk up to a contact and press E. They glow on the map.",
            Some(Job::AnyCar) => "Bring Vera a car. She pays by condition.",
            Some(Job::CleanCar) => "Bring Vera a clean car: no dents, 80% or better.",
            Some(Job::Torch) => "Burn the marked car. Shoot it or ram it until it blows.",
            Some(Job::CopCar) => "Steal a police car and lose the heat.",
            Some(Job::Chase) => "Run down the courier and take the bag.",
            Some(Job::Getaway) => "Wait at the pickup, then lose the heat in time.",
            Some(Job::Defend) => "Hold the corner against every wave.",
            Some(Job::SpeedBomb) => "Drive the rigged car across town. Don't slow down.",
            Some(Job::Finale) => "Take the Saints' bag, deliver their bomb, get clear.",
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
            (Job::AnyCar | Job::CleanCar, _) => Ok(()),
            _ => Err("That's not the job you're on."),
        }
    }

    /// What the job pays; car jobs by the `health` of the car delivered.
    pub fn payout(self, health: f32, rng: &mut Rng) -> i32 {
        let base = || 150 + (health * 2.5) as i32;
        match self {
            Job::AnyCar => base() + rng.range_i32(0, 60),
            Job::CleanCar => (base() + rng.range_i32(0, 60)) * 3 / 2,
            Job::CopCar => COP_CAR_PAY,
            Job::Torch => TORCH_PAY,
            Job::Chase => CHASE_PAY,
            Job::Getaway => GETAWAY_PAY,
            Job::Defend => DEFEND_PAY,
            Job::SpeedBomb => BOMB_PAY,
            Job::Finale => FINALE_PAY,
        }
    }
}

/// Lines on screen, one at a time; Space shows the next.
#[derive(Resource, Default, Debug)]
pub struct Dialogue {
    lines: Vec<Line>,
    at: usize,
}

impl Dialogue {
    pub fn open(&mut self, lines: &[Line]) {
        self.lines = lines.to_vec();
        self.at = 0;
    }

    /// The line showing, if the dialogue is open.
    pub fn line(&self) -> Option<&'static str> {
        self.lines.get(self.at).map(|(_, line)| *line)
    }

    /// Who says the line showing.
    pub fn speaker(&self) -> Option<Contact> {
        self.lines.get(self.at).map(|(who, _)| *who)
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

/// The player wakes up next to Vera, who starts the first job.
fn open_story(mut story: ResMut<Story>, mut dialogue: ResMut<Dialogue>) {
    let mut lines: Vec<Line> = OPENING.iter().map(|line| (Contact::Vera, *line)).collect();
    lines.extend(story.talk(Contact::Vera));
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
    mut objective: ResMut<crate::hud::Objective>,
) {
    if story.job() != Some(Job::Torch) {
        return;
    }
    objective.0 = story.objective().into();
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
    Speaker,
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
                panel.spawn((Text::new(""), font(12.0), TextColor(amber), DialogueText::Speaker));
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

fn show_dialogue(
    dialogue: Res<Dialogue>,
    mut panel: Single<&mut Visibility, With<DialogueBox>>,
    mut texts: Query<(&DialogueText, &mut Text, &mut TextColor)>,
) {
    let (Some(line), Some(speaker)) = (dialogue.line(), dialogue.speaker()) else {
        **panel = Visibility::Hidden;
        return;
    };
    **panel = Visibility::Inherited;
    let (n, of) = dialogue.position();
    for (kind, mut text, mut color) in &mut texts {
        let content = match kind {
            DialogueText::Speaker => {
                let [r, g, b] = speaker.color();
                color.0 = Color::srgb_u8(r, g, b);
                speaker.name().to_string()
            }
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
    fn car_job_payouts_and_checks_are_unchanged() {
        use crate::util::rng::Rng;
        use crate::vehicle::CarKind;
        assert_eq!(Job::Torch.payout(50.0, &mut Rng::new(3)), TORCH_PAY);
        assert_eq!(Job::CopCar.payout(50.0, &mut Rng::new(3)), COP_CAR_PAY);
        let any = Job::AnyCar.payout(100.0, &mut Rng::new(3));
        assert!((400..460).contains(&any), "150 + 250 + 0..60, got {any}");
        for job in [Job::Chase, Job::Getaway, Job::Defend, Job::SpeedBomb, Job::Finale] {
            assert!(job.accepts(CarKind::Civilian, 100.0).is_err() && !job.delivers_car(), "{job:?}");
        }
        assert!(Job::AnyCar.accepts(CarKind::Civilian, 1.0).is_ok());
    }

    fn texts(lines: &[Line]) -> Vec<&'static str> {
        lines.iter().map(|(_, line)| *line).collect()
    }

    #[test]
    fn payouts_clear_the_debt_before_filling_the_wallet() {
        let mut story = Story::default();
        let mut wallet = Wallet::default();
        story.talk(Contact::Vera);
        story.finish(400, &mut wallet);
        assert_eq!((story.debt, wallet.cash), (DEBT - 400, 0));
        story.debt = 100;
        story.talk(Contact::Vera);
        let lines = texts(&story.finish(350, &mut wallet));
        assert_eq!((story.debt, wallet.cash), (0, 250));
        assert!(story.square());
        assert_eq!(&lines[lines.len() - ENDING.len()..], ENDING, "the ending plays once square");
        story.talk(Contact::Vera);
        let after = texts(&story.finish(300, &mut wallet));
        assert_eq!(wallet.cash, 550);
        assert!(!after.iter().any(|l| ENDING.contains(l)), "only once");
    }

    #[test]
    fn clearing_the_debt_skips_no_job() {
        let mut story = Story { debt: 100, ..Default::default() };
        story.talk(Contact::Vera);
        let lines = story.finish(900, &mut Wallet::default());
        assert!(story.square() && texts(&lines).ends_with(ENDING));
        assert!(lines[lines.len() - 1].0 == Contact::Vera, "the ending is Vera's");
        assert_eq!(story.offer(Contact::Vera), Some(Job::CleanCar), "her next chapter, not the end");
        assert_eq!(story.offer(Contact::Marta), Some(Job::Chase));
        assert_eq!(story.offer(Contact::Teo), Some(Job::Getaway));
    }

    /// Talks to `contact` and finishes whatever they give; returns the job.
    fn run(story: &mut Story, contact: Contact) -> Option<Job> {
        story.talk(contact);
        let job = story.job();
        story.finish(10, &mut Wallet::default());
        job
    }

    #[test]
    fn each_contact_has_their_own_chain() {
        let mut story = Story::default();
        let vera: Vec<_> = (0..6).map(|_| run(&mut story, Contact::Vera)).collect();
        use Job::*;
        assert_eq!(vera, [AnyCar, CleanCar, Torch, CopCar, AnyCar, AnyCar].map(Some), "the finale waits; any car meanwhile");
        assert_eq!(story.done[Contact::Vera.index()], 4, "repeats don't move the chain on");
        assert_eq!([run(&mut story, Contact::Marta), run(&mut story, Contact::Marta)], [Some(Chase), Some(Defend)]);
        assert!(story.chain_done(Contact::Marta));
        let idle = story.talk(Contact::Marta);
        assert_eq!((story.job(), idle.len()), (None, 1), "nothing more from Marta");
        assert_eq!(run(&mut story, Contact::Teo), Some(Getaway));
        assert_eq!(run(&mut story, Contact::Teo), Some(SpeedBomb));
        assert_eq!(run(&mut story, Contact::Teo), None);
    }

    #[test]
    fn the_finale_opens_after_the_other_chains_whatever_the_order() {
        let mut story = Story::default();
        assert_eq!(run(&mut story, Contact::Teo), Some(Job::Getaway));
        assert_eq!(run(&mut story, Contact::Marta), Some(Job::Chase));
        assert_eq!(run(&mut story, Contact::Teo), Some(Job::SpeedBomb));
        assert!(!story.finale_open());
        story.talk(Contact::Marta);
        let lines = story.finish(10, &mut Wallet::default());
        assert!(story.finale_open());
        assert_eq!(lines.last(), Some(&(Contact::Marta, FINALE_READY)), "the last contact sends you to Vera");
        // Vera still wants her own chain done first.
        assert_eq!(story.offer(Contact::Vera), Some(Job::AnyCar));
        for _ in 0..4 {
            run(&mut story, Contact::Vera);
        }
        assert_eq!(run(&mut story, Contact::Vera), Some(Job::Finale));
        assert_eq!(run(&mut story, Contact::Vera), Some(Job::AnyCar), "free work after the finale");
    }

    #[test]
    fn vera_nudges_you_to_the_others_while_the_finale_waits() {
        let mut story = Story { done: [4, 0, 0], ..default() };
        let lines = texts(&story.talk(Contact::Vera));
        assert_eq!(lines, [NUDGE, MORE_WORK[0]]);
        assert_eq!(story.job(), Some(Job::AnyCar));
    }

    #[test]
    fn one_job_at_a_time() {
        let mut story = Story::default();
        story.talk(Contact::Marta);
        assert_eq!(story.active, Some((Contact::Marta, Job::Chase)));
        assert_eq!(story.talk(Contact::Teo), vec![(Contact::Teo, Contact::Teo.voice().busy)]);
        assert_eq!(story.talk(Contact::Marta), vec![(Contact::Marta, Contact::Marta.voice().reminder)]);
        assert_eq!(story.active, Some((Contact::Marta, Job::Chase)), "still on Marta's job");
        assert!(!story.has_work(Contact::Teo) && !story.has_work(Contact::Marta));
    }

    #[test]
    fn a_failed_job_pays_nothing_and_is_given_again() {
        let mut story = Story::default();
        let mut wallet = Wallet { cash: 40 };
        let intro = texts(&story.talk(Contact::Teo));
        let lines = story.fail();
        assert_eq!(lines, vec![(Contact::Teo, Contact::Teo.voice().failed)]);
        assert_eq!((story.debt, wallet.cash, story.done, story.job()), (DEBT, 40, [0; 3], None));
        let again = texts(&story.talk(Contact::Teo));
        assert_eq!(story.job(), Some(Job::Getaway), "the same job");
        assert_eq!(again[0], Contact::Teo.voice().retry);
        assert_eq!(&again[1..], intro.as_slice());
        story.finish(GETAWAY_PAY, &mut wallet);
        assert_eq!(story.debt, DEBT - GETAWAY_PAY);
        assert_eq!(texts(&story.talk(Contact::Teo))[0], TEO[1].intro[0], "no retry line for the next job");
        assert!(story.fail().len() == 1 && story.fail().is_empty(), "nothing to fail twice");
    }

    #[test]
    fn finishing_a_job_says_its_outro() {
        let mut story = Story::default();
        story.talk(Contact::Vera);
        let lines = texts(&story.finish(10, &mut Wallet::default()));
        assert_eq!(lines, CHAPTERS[0].outro);
        assert_eq!(texts(&story.talk(Contact::Vera)), CHAPTERS[1].intro);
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
        assert!(Job::SpeedBomb.accepts(CarKind::Civilian, 100.0).is_err());
    }

    #[test]
    fn clean_cars_pay_more_than_any_car() {
        let any = Job::AnyCar.payout(100.0, &mut Rng::new(1));
        let clean = Job::CleanCar.payout(100.0, &mut Rng::new(1));
        assert_eq!(clean, any * 3 / 2);
        assert!(Job::AnyCar.payout(100.0, &mut Rng::new(1)) > Job::AnyCar.payout(20.0, &mut Rng::new(1)));
        assert!(Job::Finale.payout(0.0, &mut Rng::new(1)) > Job::SpeedBomb.payout(0.0, &mut Rng::new(1)));
    }

    #[test]
    fn space_walks_through_the_lines_then_closes() {
        let mut dialogue = Dialogue::default();
        assert_eq!(dialogue.line(), None);
        dialogue.open(&[(Contact::Vera, "one"), (Contact::Teo, "two")]);
        assert_eq!((dialogue.line(), dialogue.position()), (Some("one"), (1, 2)));
        dialogue.advance();
        assert_eq!((dialogue.line(), dialogue.speaker()), (Some("two"), Some(Contact::Teo)));
        dialogue.advance();
        dialogue.advance();
        assert_eq!((dialogue.line(), dialogue.speaker()), (None, None));
    }
}
