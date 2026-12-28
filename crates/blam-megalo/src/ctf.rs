//! Capture the Flag, Halo CE rules, as a Megalo script.
//!
//! The map places a flag stand for each team: an object labelled
//! `ctf_flag_return`, owned by the team, whose multiplayer boundary is the
//! capture zone. The script creates each team's flag (a multiplayer object
//! type the map's object type list adds: one for red and one for blue, or
//! one for both) on its stand, labelled `ctf_flag`, and every tick:
//!
//! - a flag an enemy holds is away; carried into the carrier's own stand's
//!   boundary while the carrier's own flag is home, it scores for the
//!   carrier's team and goes back to its stand;
//! - a dropped flag goes back to its stand when its own team touches it, or
//!   after the reset time on the ground;
//! - a team at the score to win ends the round.
//!
//! The events raise the game's own incidents (`flag_grabbed`, `flag_scored`
//! ...), which reach Unreal's incident handler like any other.
//!
//! Assault plays the same rules with one flag at a time. The defending team's
//! stand makes it, the attackers carry it to their own stand, and a capture or
//! the end of a side's clock swaps the sides. A sim round would swap them too,
//! but MJOLNIR ends a match at the first `round_over`, so the script keeps the
//! defender in a global number and the match stays one round. On maps with
//! Assault points the same flag spawns on the attackers' pickup and scores
//! at either of the defender's posts. Its colour, permissions and link to
//! the defender's stand stay the same.
//!
//! A trigger stops at its first failed condition (`0x423a70`), so each
//! branch is a subroutine of its own; and a label loop leaves its last
//! object as the current one, so the flag being handled is kept in a global.
//!
//! Why a type per team: the simulation's team colours (change colours from
//! the owner team) never reach Unreal, but an object's model variant does,
//! as the actor's `GetVariantName()`. The blue flag's tag defaults to the
//! assault bomb model's `blue` variant and the red flag's to `default`, so
//! MJOLNIRLevelLoader reads each flag's team from the actor itself
//! (docs/game_modes.md, 2.2). A variant set after creation would not reach
//! clients; a tag's default comes with the tag.

use crate::script::{compare, constant, eq, obj, set, Builder, Item};
use crate::variant::{
    object, player, team, Action, Compare, ConditionKind, Filter, Number, Object, Op, Player,
    PlayerSet, ScoreTarget, Subject, Team, TriggerKind, Var, Variables, Variant, ATTR_INIT,
    ATTR_NORMAL,
};

/// Incident indices (`globals\incident\game_incident`, first in
/// `globals\incident_properties`).
pub mod incident {
    pub const BOMB_PLANTED: u16 = 84;
    pub const CTF_GAME_START: u16 = 108;
    pub const FLAG_GRABBED: u16 = 110;
    pub const FLAG_DROPPED: u16 = 112;
    pub const FLAG_SCORED: u16 = 116;
    pub const FLAG_RESET: u16 = 118;
    pub const FLAG_RECOVERED: u16 = 119;
}

/// The label a flag stand carries (a placement's `megalo label`).
pub const STAND_LABEL: &str = "ctf_flag_return";
/// The label the script gives the flags it creates.
pub const FLAG_LABEL: &str = "ctf_flag";

/// Waypoint icon: a flag.
const ICON_FLAG: u8 = 6;
/// Weapon pickup priority: walk over it.
const PICKUP_AUTOMATIC: u8 = 2;
/// Create-object flags: never garbage-collect the flag.
const NEVER_GARBAGE_COLLECT: u8 = 1;

// Filters.
const STANDS: u8 = 0;
const FLAGS: u8 = 1;
/// Spawn point labels (tools/level/gen_ce_level.py), in filter order after
/// the flags', and the team each gets: CE's red and blue starts, and the
/// starts CTF does not use parked on a team no player is on.
const SPAWN_LABELS: [(&str, i8); 3] = [
    ("ctf_spawn_red", 0),
    ("ctf_spawn_blue", 1),
    ("ctf_spawn_none", 2),
];

// Globals.
const NEW_FLAG: u8 = object::global(0);
const STAND: u8 = object::global(1);
const HOME_FLAG: u8 = object::global(2);
const FLAG: u8 = object::global(3);
const CARRIER: u8 = player::global(0);
// Assault and neutral variants. Ordinary Assault can fall back to stands.
const PICKUP: u8 = object::global(4);
const GOAL: u8 = object::global(5);
const ALTERNATE: u8 = object::global(6);
const TARGET: u8 = object::global(7);

// object.number[] on a flag.
const AWAY: u8 = 0;
const CARRIED: u8 = 1;
const COUNTDOWN: u8 = 2;
/// The flag's team as a number, 0 red or 1 blue: incidents carry it as
/// their value (Unreal's `CustomValue`), the only team an incident brings
/// to the announcer.
const TEAM_INDEX: u8 = 3;
// object.object[0]: a flag's stand, a stand's flag.
const LINK: u8 = 0;

// Assault's global numbers: the defending team (0 red, 1 blue), the ticks left
// on this side's clock, and a place to work out the other team.
const DEFENDER: u8 = 0;
const CLOCK: u8 = 1;
const OTHER: u8 = 2;

#[derive(Debug, Clone, Copy)]
pub struct Ctf {
    /// The red flag's index in `multiplayer_object_type_list` (entry 18,
    /// tools/level/build_ctf_flag.sh); both teams' flag when there is no
    /// blue type.
    pub flag_type: u16,
    /// The blue flag's index (entry 20), made on the blue team's stand.
    /// `None` writes the script from before the blue flag tag, the waypoint
    /// icon apart: one type for both teams. The variant names every type it
    /// creates, and the simulation wipes the whole script when the
    /// installed list lacks one (`0x409c40` -> `0x40a310`), so a blue type
    /// needs a CE runtime pack with `pakchunk990-MJOLNIRFLAGB_P` and its
    /// object type list.
    pub blue_flag_type: Option<u16>,
    pub score_to_win: u16,
    /// Ticks a dropped flag lies before it resets.
    pub reset_ticks: i16,
    /// Assault, with the ticks a side defends for. Needs a blue flag type:
    /// one type for both teams has no stand to tell the defender by.
    pub assault: Option<i16>,
    /// Raise marker incidents as the capture check passes each of its tests
    /// (`lap_complete`, `final_lap`, `final_lap_team`, `flag_dropped_neutral`),
    /// for the loader to log.
    pub debug: bool,
}

/// A marker incident when debugging, else nothing.
fn marker(debug: bool, incident: u16) -> Vec<Item> {
    if !debug {
        return Vec::new();
    }
    vec![Item::Do(Action::SendIncident {
        incident,
        cause: Subject::None,
        effect: Subject::None,
        value: None,
    })]
}

fn flag_number(index: u8) -> Var {
    Var::Number(Number::ObjectNumber {
        object: FLAG,
        index,
    })
}

fn flag_team_index() -> Number {
    Number::ObjectNumber {
        object: FLAG,
        index: TEAM_INDEX,
    }
}

fn link(of: u8) -> Var {
    Var::Object(Object::ObjectObject {
        object: of,
        index: LINK,
    })
}

fn global(index: u8) -> Var {
    Var::Number(Number::GlobalNumber(index))
}

/// Send `FLAG` back: unlink it from its stand (whose loop then makes a new
/// one) and delete it.
fn reset_flag(items: &mut Vec<Item>) {
    items.push(set(obj(STAND), link(FLAG)));
    items.push(set(link(STAND), obj(object::NONE)));
    items.push(Item::Do(Action::DeleteObject(Object::Ref(FLAG))));
}

/// Only look up points when making a new objective. The converter parks
/// them with unused starts to avoid consuming any more vehicle filters.
/// Teams never spawn there. Orders 110/111 are pickups, 112/113 the first
/// posts and 114/115 the optional second posts, in red/blue pairs.
fn assault_points(b: &mut Builder, defender: i16) -> Vec<Item> {
    let label = b.label("ctf_spawn_none");
    let mut items = vec![
        set(obj(PICKUP), obj(STAND)),
        set(obj(GOAL), obj(object::NONE)),
        set(obj(ALTERNATE), obj(object::NONE)),
    ];
    let attacker = 1 - defender;
    for (slot, order) in [(PICKUP, 110 + attacker), (GOAL, 112 + defender), (ALTERNATE, 114 + defender)] {
        let point = b.sub(
            TriggerKind::EachObjectWithLabel(label),
            vec![
                eq(Var::Number(Number::SpawnSequence(object::CURRENT)), constant(order)),
                set(obj(slot), obj(object::CURRENT)),
            ],
        );
        items.push(Item::Do(Action::CallTrigger(point)));
    }
    items
}

/// Supply a single boundary to the existing scoring path. Even overlapping
/// posts can score and swap sides only once.
fn assault_target(b: &mut Builder) -> Vec<Item> {
    let mut select = vec![set(obj(TARGET), obj(object::CURRENT))];
    for slot in [GOAL, ALTERNATE] {
        let mut items = vec![compare(obj(slot), obj(object::NONE), Compare::NotEqual)];
        if slot == ALTERNATE {
            items.push(Item::If(ConditionKind::InBoundary {
                object: Object::PlayerBiped(CARRIER),
                shape: Object::Ref(slot),
            }));
        }
        items.push(set(obj(TARGET), obj(slot)));
        select.push(Item::Do(Action::CallTrigger(b.sub(TriggerKind::Do, items))));
    }
    select
}

/// Halo 2's single, shared pickup. A flag goes home to the carrier's side.
/// A bomb goes to the other side, using Assault's immediate scoring rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Neutral {
    Flag,
    Bomb,
}

impl Neutral {
    fn pickup(self) -> i16 {
        match self {
            Self::Flag => 116,
            Self::Bomb => 117,
        }
    }

    /// (marker order, scoring team, object slot). These modes have no
    /// home flag or attacking team's pickup, so reuse those globals.
    fn posts(self) -> &'static [(i16, i8, u8)] {
        match self {
            Self::Flag => &[(118, 0, GOAL), (119, 1, ALTERNATE)],
            Self::Bomb => &[
                (112, 1, GOAL),
                (113, 0, ALTERNATE),
                (114, 1, HOME_FLAG),
                (115, 0, PICKUP),
            ],
        }
    }

    /// Resolve the optional second posts once per new objective, never in
    /// the carrier loop. A missing post cannot turn a stand into a goal.
    fn find_posts(self, b: &mut Builder, label: u8) -> Vec<Item> {
        let mut items = Vec::new();
        for &(order, _, slot) in self.posts() {
            items.push(set(obj(slot), obj(object::NONE)));
            let find = b.sub(
                TriggerKind::EachObjectWithLabel(label),
                vec![
                    eq(
                        Var::Number(Number::SpawnSequence(object::CURRENT)),
                        constant(order),
                    ),
                    set(obj(slot), obj(object::CURRENT)),
                ],
            );
            items.push(Item::Do(Action::CallTrigger(find)));
        }
        items
    }

    /// Select at most one goal before changing the score, even if the
    /// carrier is inside two overlapping volumes.
    fn select_post(self, b: &mut Builder) -> Vec<Item> {
        let mut items = vec![set(obj(TARGET), obj(object::NONE))];
        for &(_, side, slot) in self.posts() {
            let test = b.sub(
                TriggerKind::Do,
                vec![
                    eq(
                        Var::Team(Team::PlayerOwner(CARRIER)),
                        Var::Team(Team::Ref(team::team(side))),
                    ),
                    compare(obj(slot), obj(object::NONE), Compare::NotEqual),
                    Item::If(ConditionKind::InBoundary {
                        object: Object::PlayerBiped(CARRIER),
                        shape: Object::Ref(slot),
                    }),
                    set(obj(TARGET), obj(slot)),
                    // CTF's HUD and announcer both encode an awarded point
                    // as the team *conceding* it. Keep the object neutral.
                    set(flag_number(TEAM_INDEX), constant(1 - i16::from(side))),
                ],
            );
            items.push(Item::Do(Action::CallTrigger(test)));
        }
        items.push(compare(obj(TARGET), obj(object::NONE), Compare::NotEqual));
        items
    }
}

impl Variant {
    pub fn ctf(c: Ctf) -> Variant {
        Self::flag_rules(c, None)
    }

    /// Neutral variants share the red object's installed tag. There is no
    /// defender, timed side swap, second flag, or team recovery on touch.
    pub fn neutral(c: Ctf, mode: Neutral) -> Variant {
        Self::flag_rules(
            Ctf {
                blue_flag_type: None,
                assault: None,
                ..c
            },
            Some(mode),
        )
    }

    fn flag_rules(c: Ctf, neutral: Option<Neutral>) -> Variant {
        assert!(
            c.assault.is_none() || c.blue_flag_type.is_some(),
            "Assault tells the defender's stand by the flag type it makes"
        );
        let mut b = Builder::new(Variant {
            teams: true,
            // Long enough for the first tick to give the spawn points
            // their teams (a first spawn at tick 0 used them neutral).
            initial_spawn_delay: 2,
            vars: Variables {
                global_numbers: if c.assault.is_some() { 3 } else { 0 },
                global_players: 1,
                global_objects: if c.assault.is_some() || neutral.is_some() {
                    8
                } else {
                    4
                },
                object_numbers: 4,
                object_objects: 1,
                ..Variables::default()
            },
            strings: [STAND_LABEL, FLAG_LABEL]
                .into_iter()
                .chain(SPAWN_LABELS.iter().map(|(l, _)| *l))
                .map(String::from)
                .collect(),
            filters: (0..2 + SPAWN_LABELS.len() as u8)
                .map(|label| Filter { label, team: None })
                .collect(),
            object_types: std::iter::once(c.flag_type)
                .chain(c.blue_flag_type)
                .collect(),
            ..Variant::empty(c.score_to_win)
        });
        let carrier = Var::Player(Player(CARRIER));
        let no_player = Var::Player(Player(player::NONE));
        let flag_team = Team::ObjectOwner(FLAG);

        // Assault: the other team defends, with a full clock.
        let swap = c.assault.map(|ticks| {
            b.sub(
                TriggerKind::Do,
                vec![
                    set(global(OTHER), constant(1)),
                    Item::Do(Action::ModifyVariable {
                        a: global(OTHER),
                        b: global(DEFENDER),
                        op: Op::Subtract,
                    }),
                    set(global(DEFENDER), global(OTHER)),
                    set(global(CLOCK), constant(ticks)),
                ],
            )
        });

        // Each stand, as the current object: if the carrier's team owns it,
        // the carrier stands in it and its own flag is home, score. In Assault
        // the attackers have no flag to keep home.
        let mut score = marker(c.debug, 104);
        if let Some(mode) = neutral {
            score.extend(mode.select_post(&mut b));
        } else {
            score.push(eq(
                Var::Team(Team::ObjectOwner(object::CURRENT)),
                Var::Team(Team::PlayerOwner(CARRIER)),
            ));
            score.extend(marker(c.debug, 105));
            let target = if c.assault.is_some() {
                score.extend(assault_target(&mut b));
                TARGET
            } else {
                object::CURRENT
            };
            score.push(Item::If(ConditionKind::InBoundary {
                object: Object::PlayerBiped(CARRIER),
                shape: Object::Ref(target),
            }));
        }
        score.extend(marker(c.debug, 106));
        if c.assault.is_none() && neutral.is_none() {
            score.push(set(obj(HOME_FLAG), link(object::CURRENT)));
            score.push(eq(
                Var::Number(Number::ObjectNumber {
                    object: HOME_FLAG,
                    index: AWAY,
                }),
                constant(0),
            ));
        }
        score.extend(marker(c.debug, 111));
        score.extend([
            Item::Do(Action::ModifyScore {
                target: ScoreTarget::Team(Team::PlayerOwner(CARRIER)),
                op: Op::Add,
                value: Number::Constant(1),
            }),
            Item::Do(Action::SendIncident {
                // Keep the conceding team in the value for both score
                // announcements. The game's medal depends on the incident.
                incident: if neutral == Some(Neutral::Bomb) {
                    incident::BOMB_PLANTED
                } else {
                    incident::FLAG_SCORED
                },
                cause: Subject::Player(Player(CARRIER)),
                effect: Subject::Team(flag_team),
                value: Some(flag_team_index()),
            }),
        ]);
        reset_flag(&mut score);
        score.extend(swap.map(|s| Item::Do(Action::CallTrigger(s))));
        let score = b.sub(
            if neutral.is_some() {
                TriggerKind::Do
            } else {
                TriggerKind::EachObjectWithLabel(STANDS)
            },
            score,
        );

        // The flag has just been picked up.
        let grab = b.sub(
            TriggerKind::Do,
            vec![
                eq(flag_number(CARRIED), constant(0)),
                Item::Do(Action::SendIncident {
                    incident: incident::FLAG_GRABBED,
                    cause: Subject::Player(Player(CARRIER)),
                    effect: Subject::Team(flag_team),
                    value: Some(flag_team_index()),
                }),
                set(flag_number(CARRIED), constant(1)),
                set(flag_number(AWAY), constant(1)),
            ],
        );

        let carried = b.sub(
            TriggerKind::Do,
            vec![
                Item::If(ConditionKind::Compare {
                    a: carrier.clone(),
                    b: no_player.clone(),
                    op: Compare::NotEqual,
                }),
                Item::Do(Action::CallTrigger(grab)),
                set(flag_number(COUNTDOWN), constant(c.reset_ticks)),
                Item::Do(Action::CallTrigger(score)),
            ],
        );

        // The flag has just been dropped.
        let drop = b.sub(
            TriggerKind::Do,
            vec![
                eq(flag_number(CARRIED), constant(1)),
                Item::Do(Action::SendIncident {
                    incident: incident::FLAG_DROPPED,
                    cause: Subject::None,
                    effect: Subject::Team(flag_team),
                    value: Some(flag_team_index()),
                }),
                set(flag_number(CARRIED), constant(0)),
            ],
        );

        // Lying away from its stand too long.
        let mut timeout = vec![
            Item::If(ConditionKind::Compare {
                a: flag_number(COUNTDOWN),
                b: constant(0),
                op: Compare::LessOrEqual,
            }),
            Item::Do(Action::SendIncident {
                incident: incident::FLAG_RESET,
                cause: Subject::None,
                effect: Subject::Team(flag_team),
                value: Some(flag_team_index()),
            }),
        ];
        reset_flag(&mut timeout);
        let timeout = b.sub(TriggerKind::Do, timeout);

        // Touched by its own team. After a reset the flag is gone and its
        // team reads as none, which no player matches.
        let mut recover = vec![
            eq(
                Var::Team(Team::PlayerOwner(player::CURRENT)),
                Var::Team(flag_team),
            ),
            Item::If(ConditionKind::InBoundary {
                object: Object::PlayerBiped(player::CURRENT),
                shape: Object::Ref(FLAG),
            }),
            Item::Do(Action::SendIncident {
                incident: incident::FLAG_RECOVERED,
                cause: Subject::Player(Player(player::CURRENT)),
                effect: Subject::Team(flag_team),
                value: Some(flag_team_index()),
            }),
        ];
        reset_flag(&mut recover);
        let recover = neutral
            .is_none()
            .then(|| b.sub(TriggerKind::EachPlayer, recover));

        let mut away = vec![
            eq(flag_number(AWAY), constant(1)),
            Item::Do(Action::ModifyVariable {
                a: flag_number(COUNTDOWN),
                b: constant(1),
                op: Op::Subtract,
            }),
        ];
        // Keep --single-flag's legacy script byte-identical.
        if c.blue_flag_type.is_some() || neutral.is_some() {
            let label = b.label("ctf_spawn_none");
            away.push(crate::objectives::fall_reset(&mut b, label, FLAG, flag_number(COUNTDOWN)));
        }
        away.push(Item::Do(Action::CallTrigger(timeout)));
        away.extend(recover.map(|t| Item::Do(Action::CallTrigger(t))));
        let away = b.sub(TriggerKind::Do, away);

        let loose = b.sub(
            TriggerKind::Do,
            vec![
                eq(carrier.clone(), no_player),
                Item::Do(Action::CallTrigger(drop)),
                Item::Do(Action::CallTrigger(away)),
            ],
        );

        // A new flag's team index: 0 unless blue.
        let team_index = if neutral.is_some() {
            set(
                Var::Number(Number::ObjectNumber {
                    object: NEW_FLAG,
                    index: TEAM_INDEX,
                }),
                constant(i16::from(team::NEUTRAL)),
            )
        } else {
            Item::Do(Action::CallTrigger(b.sub(
                TriggerKind::Do,
                vec![
                    eq(
                        Var::Team(Team::ObjectOwner(NEW_FLAG)),
                        Var::Team(Team::Ref(team::team(1))),
                    ),
                    set(
                        Var::Number(Number::ObjectNumber {
                            object: NEW_FLAG,
                            index: TEAM_INDEX,
                        }),
                        constant(1),
                    ),
                ],
            )))
        };

        // The spawn points take their CTF teams (they are placed neutral, for
        // every other game type): at init, which runs before the round's
        // first spawn (a per-tick trigger came too late for it, 2026-10-01),
        // and every tick after.
        let spawn_teams: Vec<Item> = SPAWN_LABELS
            .iter()
            .enumerate()
            .map(|(i, (_, t))| {
                let label = b.sub(
                    TriggerKind::EachObjectWithLabel(2 + i as u8),
                    vec![set(
                        Var::Team(Team::ObjectOwner(object::CURRENT)),
                        Var::Team(Team::Ref(team::team(*t))),
                    )],
                );
                Item::Do(Action::CallTrigger(label))
            })
            .collect();
        // Blue defends first, and a side's clock starts full.
        let first: Vec<Item> = c
            .assault
            .into_iter()
            .flat_map(|ticks| {
                [
                    set(global(DEFENDER), constant(1)),
                    set(global(CLOCK), constant(ticks)),
                ]
            })
            .chain(spawn_teams.clone())
            .collect();
        let init = b.trigger(TriggerKind::Do, ATTR_INIT, first);
        b.v.entry_points.init = Some(init);
        b.trigger(TriggerKind::Do, ATTR_NORMAL, spawn_teams);

        // Every tick: a stand without a flag makes one. A flag made on the
        // current stand, `NEW_FLAG`, is linked to it both ways, takes its
        // owner team, can be picked up by the enemy only, shows everyone a
        // waypoint, and gets its team index.
        // A point lookup walks another label. Preserve the stand separately
        // so neither the spawn nor its owner depends on the last marker.
        let owner = if c.assault.is_some() { STAND } else { object::CURRENT };
        let create = |object_type: u16| {
            Item::Do(Action::CreateObject {
                object_type: Some(object_type),
                out: Object::Ref(NEW_FLAG),
                at: Object::Ref(if c.assault.is_some() { PICKUP } else { object::CURRENT }),
                label: Some(FLAGS),
                flags: NEVER_GARBAGE_COLLECT,
                offset: [0, 0, 2],
                name: None,
            })
        };
        let setup = vec![
            set(link(owner), obj(NEW_FLAG)),
            set(link(NEW_FLAG), obj(owner)),
            set(
                Var::Team(Team::ObjectOwner(NEW_FLAG)),
                Var::Team(if neutral.is_some() {
                    Team::Ref(team::NEUTRAL)
                } else {
                    Team::ObjectOwner(owner)
                }),
            ),
            Item::Do(Action::SetPickupPermissions {
                object: Object::Ref(NEW_FLAG),
                who: if neutral.is_some() {
                    PlayerSet::Everyone
                } else {
                    PlayerSet::Enemies
                },
            }),
            Item::Do(Action::SetWeaponPickupPriority {
                object: Object::Ref(NEW_FLAG),
                priority: PICKUP_AUTOMATIC,
            }),
            Item::Do(Action::SetWaypointVisibility {
                object: Object::Ref(NEW_FLAG),
                who: PlayerSet::Everyone,
            }),
            Item::Do(Action::SetWaypointIcon {
                object: Object::Ref(NEW_FLAG),
                icon: ICON_FLAG,
            }),
            team_index,
        ];
        let mut stand = vec![eq(link(object::CURRENT), obj(object::NONE))];
        let mut stands = STANDS;
        match (neutral, c.blue_flag_type) {
            (Some(mode), _) => {
                stands = b.label("ctf_spawn_none");
                stand.push(eq(
                    Var::Number(Number::SpawnSequence(object::CURRENT)),
                    constant(mode.pickup()),
                ));
                stand.push(eq(obj(NEW_FLAG), obj(object::NONE)));
                stand.push(create(c.flag_type));
                stand.push(compare(obj(NEW_FLAG), obj(object::NONE), Compare::NotEqual));
                stand.extend(setup);
                stand.extend(mode.find_posts(&mut b, stands));
            }
            (None, None) => {
                stand.push(create(c.flag_type));
                stand.extend(setup);
            }
            (None, Some(blue_type)) => {
                // The red type on a red stand, the blue type on a blue one,
                // each a subroutine of its own. A subroutine sees the
                // caller's current object, the stand: the call action saves
                // and restores it, and a plain trigger never sets it
                // (`0x399110` action 20, `0x39ed40`). NEW_FLAG is cleared
                // first, so a stand on any other team makes no flag and the
                // setup leaves the last stand's flag alone.
                let mut make = |team: i8, object_type: u16| {
                    let mut items = vec![eq(
                        Var::Team(Team::ObjectOwner(object::CURRENT)),
                        Var::Team(Team::Ref(team::team(team))),
                    )];
                    if c.assault.is_some() {
                        items.push(eq(global(DEFENDER), constant(i16::from(team))));
                        items.push(set(obj(STAND), obj(object::CURRENT)));
                        items.extend(assault_points(&mut b, i16::from(team)));
                    }
                    items.push(create(object_type));
                    b.sub(TriggerKind::Do, items)
                };
                let red = make(0, c.flag_type);
                let blue = make(1, blue_type);
                let mut made = vec![compare(obj(NEW_FLAG), obj(object::NONE), Compare::NotEqual)];
                made.extend(setup);
                let made = b.sub(TriggerKind::Do, made);
                stand.extend([
                    set(obj(NEW_FLAG), obj(object::NONE)),
                    Item::Do(Action::CallTrigger(red)),
                    Item::Do(Action::CallTrigger(blue)),
                    Item::Do(Action::CallTrigger(made)),
                ]);
            }
        }
        b.trigger(TriggerKind::EachObjectWithLabel(stands), ATTR_NORMAL, stand);

        // Every tick: each flag, carried or loose.
        b.trigger(
            TriggerKind::EachObjectWithLabel(FLAGS),
            ATTR_NORMAL,
            vec![
                set(obj(FLAG), obj(object::CURRENT)),
                Item::Do(Action::GetCarrier {
                    object: Object::Ref(FLAG),
                    out: Player(CARRIER),
                }),
                Item::Do(Action::CallTrigger(carried)),
                Item::Do(Action::CallTrigger(loose)),
            ],
        );

        // Every tick of Assault: at the end of a side's clock the flag goes
        // home, carried or not, and the sides swap.
        if let Some(swap) = swap {
            let mut home = vec![
                set(obj(FLAG), obj(object::CURRENT)),
                Item::Do(Action::SendIncident {
                    incident: incident::FLAG_RESET,
                    cause: Subject::None,
                    effect: Subject::Team(flag_team),
                    value: Some(flag_team_index()),
                }),
            ];
            reset_flag(&mut home);
            let home = b.sub(TriggerKind::EachObjectWithLabel(FLAGS), home);
            let expired = b.sub(
                TriggerKind::Do,
                vec![
                    Item::If(ConditionKind::Compare {
                        a: global(CLOCK),
                        b: constant(0),
                        op: Compare::LessOrEqual,
                    }),
                    Item::Do(Action::CallTrigger(home)),
                    Item::Do(Action::CallTrigger(swap)),
                ],
            );
            b.trigger(
                TriggerKind::Do,
                ATTR_NORMAL,
                vec![
                    Item::Do(Action::ModifyVariable {
                        a: global(CLOCK),
                        b: constant(1),
                        op: Op::Subtract,
                    }),
                    Item::Do(Action::CallTrigger(expired)),
                ],
            );
        }

        // Every tick: a team at the score to win ends the round.
        b.trigger(
            TriggerKind::EachTeam,
            ATTR_NORMAL,
            vec![
                Item::If(ConditionKind::Compare {
                    a: Var::Number(Number::TeamScore(team::CURRENT)),
                    b: Var::Number(Number::ScoreToWin),
                    op: Compare::GreaterOrEqual,
                }),
                Item::Do(Action::EndRound),
            ],
        );

        b.v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::variant::tests::check_ranges;
    use crate::variant::{Condition, ATTR_SUBROUTINE};

    /// As released: a 30 s reset at the simulation's 60 ticks a second.
    fn ctf(blue_flag_type: Option<u16>, debug: bool) -> Variant {
        Variant::ctf(Ctf {
            flag_type: 18,
            blue_flag_type,
            score_to_win: 3,
            reset_ticks: 1800,
            assault: None,
            debug,
        })
    }

    fn conditions(v: &Variant, t: u16) -> &[Condition] {
        let t = &v.triggers[t as usize];
        &v.conditions[t.first_condition as usize..][..t.condition_count as usize]
    }

    fn actions(v: &Variant, t: u16) -> &[Action] {
        let t = &v.triggers[t as usize];
        &v.actions[t.first_action as usize..][..t.action_count as usize]
    }

    fn stand_trigger(v: &Variant) -> u16 {
        let stands = v
            .triggers
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                t.kind == TriggerKind::EachObjectWithLabel(STANDS) && t.attribute == ATTR_NORMAL
            })
            .map(|(i, _)| i as u16)
            .collect::<Vec<_>>();
        assert_eq!(stands.len(), 1, "one per-tick trigger over the stands");
        stands[0]
    }

    #[test]
    fn ctf_reads_back_exactly() {
        for blue in [Some(20), None] {
            let v = ctf(blue, true);
            let bytes = v.write().unwrap();
            assert_eq!(Variant::read(&bytes).unwrap(), v);
            assert!(bytes.len() < 0x5000, "{} bytes", bytes.len());
        }
    }

    fn shared(mode: Neutral) -> Variant {
        Variant::neutral(Ctf {
            flag_type: 18,
            blue_flag_type: Some(20),
            score_to_win: 3,
            reset_ticks: 1800,
            assault: None,
            debug: false,
        }, mode)
    }

    #[test]
    fn neutral_objective_is_shared_without_a_defender_or_a_stand_fallback() {
        for (mode, pickup) in [(Neutral::Flag, 116), (Neutral::Bomb, 117)] {
            let rules = shared(mode);
            let bytes = rules.write().unwrap();
            let v = Variant::read(&bytes).unwrap();
            assert_eq!(v, rules);
            check_ranges(&v);
            assert!(bytes.len() < 0x5000);
            assert!(v.teams);
            assert_eq!(v.vars.global_numbers, 0);
            assert_eq!(v.object_types, [18]);
            let makers: Vec<_> = (0..v.triggers.len() as u16).filter(|&i| {
                actions(&v, i).iter().any(|op| matches!(op, Action::CreateObject { .. }))
            }).collect();
            assert_eq!(makers.len(), 1);
            let i = makers[0];
            let TriggerKind::EachObjectWithLabel(label) = v.triggers[i as usize].kind else { panic!("pickup") };
            assert_eq!(v.strings[v.filters[label as usize].label as usize], "ctf_spawn_none");
            assert!(conditions(&v, i).iter().any(|c| c.action_offset == 0 && c.kind == ConditionKind::Compare {
                a: Var::Number(Number::SpawnSequence(object::CURRENT)),
                b: constant(pickup), op: Compare::Equal,
            }));
            assert!(actions(&v, i).contains(&Action::SetPickupPermissions {
                object: Object::Ref(NEW_FLAG), who: PlayerSet::Everyone,
            }));
            assert!(actions(&v, i).contains(&Action::ModifyVariable {
                a: Var::Team(Team::ObjectOwner(NEW_FLAG)),
                b: Var::Team(Team::Ref(team::NEUTRAL)), op: Op::Set,
            }));
            assert!(!v.actions.iter().any(|a| matches!(a, Action::SendIncident {
                incident: incident::FLAG_RECOVERED, ..
            })));
            assert!(!v.triggers.iter().any(|t| t.kind == TriggerKind::EachObjectWithLabel(STANDS)));
        }
    }

    #[test]
    fn neutral_capture_checks_home_for_a_flag_and_enemy_posts_for_a_bomb() {
        for (mode, expected) in [
            (Neutral::Flag, vec![(118, 0), (119, 1)]),
            (Neutral::Bomb, vec![(112, 1), (113, 0), (114, 1), (115, 0)]),
        ] {
            let v = shared(mode);
            let mut actual = Vec::new();
            for i in 0..v.triggers.len() as u16 {
                let guard = conditions(&v, i);
                let [side, exists, inside] = guard else { continue };
                let ConditionKind::InBoundary {
                    object: Object::PlayerBiped(CARRIER), shape: Object::Ref(slot),
                } = inside.kind else { continue };
                let ConditionKind::Compare { a: Var::Team(Team::PlayerOwner(CARRIER)),
                    b: Var::Team(Team::Ref(team)), op: Compare::Equal } = side.kind else { panic!("carrier") };
                assert_eq!(exists.kind, ConditionKind::Compare {
                    a: obj(slot), b: obj(object::NONE), op: Compare::NotEqual,
                });
                assert!(actions(&v, i).contains(&Action::ModifyVariable {
                    a: flag_number(TEAM_INDEX), b: constant(1 - i16::from(team)), op: Op::Set,
                }));
                let lookup = (0..v.triggers.len() as u16).find(|&t| actions(&v, t) == [
                    Action::ModifyVariable { a: obj(slot), b: obj(object::CURRENT), op: Op::Set },
                ]).unwrap();
                let ConditionKind::Compare { a: Var::Number(Number::SpawnSequence(object::CURRENT)),
                    b: Var::Number(Number::Constant(order)), op: Compare::Equal } = conditions(&v, lookup)[0].kind
                    else { panic!("post order") };
                actual.push((order, team));
            }
            assert_eq!(actual, expected);
            assert_eq!(v.actions.iter().filter(|a| matches!(a, Action::ModifyScore { .. })).count(), 1);
            let scores: Vec<_> = v.actions.iter().filter_map(|a| match a {
                Action::SendIncident { incident: id @ (84 | 116), .. } => Some(*id),
                _ => None,
            }).collect();
            assert_eq!(scores, [if mode == Neutral::Bomb { 84 } else { 116 }]);
        }
    }

    #[test]
    fn only_the_marked_box_expires_a_loose_objective_before_its_reset_check() {
        for (v, flag) in [
            (ctf(Some(20), false), true),
            (assault(), true),
            (shared(Neutral::Flag), true),
            (shared(Neutral::Bomb), true),
            (Variant::oddball(120, 18, 60, 1800), false),
            (Variant::team_oddball(120, 18, 60, 1800), false),
        ] {
            let v = Variant::read(&v.write().unwrap()).unwrap();
            let (label, item, timeout) = if flag {
                ("ctf_spawn_none", FLAG, flag_number(COUNTDOWN))
            } else {
                ("oddball_ball", object::global(0), Var::Number(Number::GlobalNumber(2)))
            };
            assert_eq!(v.filters.len(), if flag { 5 } else { 2 });
            let index = v.filters.iter().position(|f| v.strings[f.label as usize] == label).unwrap();
            let check = v.triggers.iter().position(|t| {
                t.kind == TriggerKind::EachObjectWithLabel(index as u8) && t.condition_count == 2
            }).unwrap() as u16;
            let guard = conditions(&v, check);
            assert!(guard.iter().all(|c| !c.negate && c.action_offset == 0));
            assert_ne!(guard[0].or_sequence, guard[1].or_sequence);
            assert_eq!(guard[0].kind, ConditionKind::Compare {
                a: Var::Number(Number::SpawnSequence(object::CURRENT)),
                b: constant(101), op: Compare::Equal,
            });
            assert_eq!(guard[1].kind, ConditionKind::InBoundary {
                object: Object::Ref(item), shape: Object::Ref(object::CURRENT),
            });
            assert_eq!(actions(&v, check), [Action::ModifyVariable {
                a: timeout.clone(), b: constant(0), op: Op::Set,
            }]);
            let i = v.actions.iter().position(|a| *a == Action::CallTrigger(check)).unwrap();
            let Action::CallTrigger(reset) = v.actions[i + 1] else { panic!("missing reset") };
            match &conditions(&v, reset)[0].kind {
                ConditionKind::Compare { a, b, op: Compare::LessOrEqual } if flag => {
                    assert_eq!(a, &timeout);
                    assert_eq!(*b, constant(0));
                }
                ConditionKind::Compare { b, op: Compare::GreaterOrEqual, .. } if !flag => assert_eq!(b, &timeout),
                other => panic!("unexpected reset condition {other:?}"),
            }
        }
    }

    /// The single-type script (`blue_flag_type: None`, `megalo write
    /// --single-flag`) is the one released before the blue flag tag, byte
    /// for byte: the length and rolling hash of `Variant::ctf` alone, taken
    /// from the writer before the blue type was added (2026-10-21).
    #[test]
    fn the_single_type_script_is_unchanged() {
        let mut v = Variant::ctf(Ctf {
            flag_type: 18,
            blue_flag_type: None,
            score_to_win: 3,
            reset_ticks: 900,
            assault: None,
            debug: false,
        });
        // The base traits' jump height came later.
        v.base.player_traits.jump_height = None;
        let bytes = v.write().unwrap();
        let sum = bytes
            .iter()
            .fold(0u32, |h, &b| h.wrapping_mul(31).wrapping_add(b as u32));
        // 0xcdee_fd5d before the flag's waypoint icon was corrected to 6.
        assert_eq!((bytes.len(), sum), (1700, 0xe795_8d7e));
    }

    /// Five minutes a side at the simulation's 60 ticks a second.
    fn assault() -> Variant {
        Variant::ctf(Ctf {
            flag_type: 18,
            blue_flag_type: Some(20),
            score_to_win: 3,
            reset_ticks: 1800,
            assault: Some(18000),
            debug: false,
        })
    }

    /// Every action in the variant, for the rules that do not sit in one
    /// known trigger.
    fn sets_of(v: &Variant, target: u8) -> usize {
        v.actions
            .iter()
            .filter(|a| {
                matches!(a, Action::ModifyVariable { a: Var::Number(Number::GlobalNumber(i)), op: Op::Set, .. }
                    if *i == target)
            })
            .count()
    }

    #[test]
    fn assault_reads_back_and_plain_ctf_carries_none_of_it() {
        let v = assault();
        check_ranges(&v);
        assert_eq!(v.vars.global_numbers, 3);
        assert_eq!(v.object_types, vec![18, 20]);
        assert!(v.teams);
        assert!(v.write().unwrap().len() < 0x5000);

        let plain = ctf(Some(20), false);
        assert_eq!(plain.vars.global_numbers, 0);
        assert_eq!(sets_of(&plain, DEFENDER), 0);
    }

    /// A stand makes a flag only for the defending team: each create sits
    /// behind the stand's team and the defender both, so one flag is out.
    #[test]
    fn only_the_defenders_stand_makes_a_flag() {
        let v = assault();
        let makers: Vec<u16> = (0..v.triggers.len() as u16)
            .filter(|&t| {
                actions(&v, t)
                    .iter()
                    .any(|a| matches!(a, Action::CreateObject { .. }))
            })
            .collect();
        assert_eq!(makers.len(), 2, "one create for each team");
        for t in makers {
            assert_eq!(
                conditions(&v, t).len(),
                2,
                "the stand's team, then the defender"
            );
        }
    }

    #[test]
    fn assault_uses_the_attackers_pickup_and_both_defending_posts() {
        let v = Variant::read(&assault().write().unwrap()).unwrap();
        assert_eq!(v.filters.len(), 5);
        assert_eq!(v.vars.global_objects, 8);
        let mut result = Vec::new();
        for t in 0..v.triggers.len() as u16 {
            let ops = actions(&v, t);
            let Some(Action::CreateObject { at, object_type, .. }) = ops.last() else { continue };
            assert_eq!(*at, Object::Ref(PICKUP));
            let defender = if *object_type == Some(18) { 0 } else { 1 };
            // Old levels have no matching points, so use the stand until
            // a pickup is found and no custom post until one is found.
            for (op, (slot, source)) in ops.iter().zip([
                (STAND, object::CURRENT), (PICKUP, STAND),
                (GOAL, object::NONE), (ALTERNATE, object::NONE),
            ]) {
                assert_eq!(*op, Action::ModifyVariable { a: obj(slot), b: obj(source), op: Op::Set });
            }
            let orders = [(PICKUP, 111 - defender), (GOAL, 112 + defender), (ALTERNATE, 114 + defender)];
            assert_eq!(ops.len(), 8);
            for (op, (slot, order)) in ops[4..7].iter().zip(orders) {
                let Action::CallTrigger(id) = op else { panic!("missing point lookup") };
                let TriggerKind::EachObjectWithLabel(i) = v.triggers[*id as usize].kind else { panic!("label") };
                assert_eq!(v.strings[v.filters[i as usize].label as usize], "ctf_spawn_none");
                assert_eq!(conditions(&v, *id)[0].kind, ConditionKind::Compare {
                    a: Var::Number(Number::SpawnSequence(object::CURRENT)),
                    b: constant(order), op: Compare::Equal,
                });
                assert_eq!(actions(&v, *id), [Action::ModifyVariable {
                    a: obj(slot), b: obj(object::CURRENT), op: Op::Set,
                }]);
            }
            result.push(defender);
        }
        assert_eq!(result, [0, 1]);
        for target in [TARGET, ALTERNATE] {
            assert!(v.conditions.iter().any(|c| c.kind == ConditionKind::InBoundary {
                object: Object::PlayerBiped(CARRIER), shape: Object::Ref(target),
            }));
        }
    }

    /// Blue defends first on a full clock, and the swap puts the other team
    /// in: the sets are init's and the swap's.
    #[test]
    fn a_swap_changes_the_defender_and_refills_the_clock() {
        let v = assault();
        assert_eq!(sets_of(&v, DEFENDER), 2);
        assert_eq!(sets_of(&v, CLOCK), 2);
        let swap = (0..v.triggers.len() as u16)
            .find(|&t| {
                actions(&v, t).iter().any(|a| {
                    matches!(a, Action::ModifyVariable { a: Var::Number(Number::GlobalNumber(i)), op: Op::Subtract, .. }
                        if *i == OTHER)
                })
            })
            .expect("a swap");
        assert_eq!(v.triggers[swap as usize].attribute, ATTR_SUBROUTINE);
        let calls = v
            .actions
            .iter()
            .filter(|a| matches!(a, Action::CallTrigger(t) if *t == swap))
            .count();
        assert_eq!(calls, 2, "a capture and the end of the clock");
    }

    /// Attackers have no flag at home, so the capture must not ask for one:
    /// the home flag global is never read.
    #[test]
    fn a_capture_does_not_need_a_flag_at_home() {
        let number_of_home = |v: &Variant| {
            v.conditions
                .iter()
                .filter(|c| {
                    matches!(
                        c.kind,
                        ConditionKind::Compare {
                            a: Var::Number(Number::ObjectNumber {
                                object: HOME_FLAG,
                                ..
                            }),
                            ..
                        }
                    )
                })
                .count()
        };
        assert_eq!(number_of_home(&ctf(Some(20), false)), 1);
        assert_eq!(number_of_home(&assault()), 0);
    }

    /// The two-type stand logic as `megalo dump` lists it: the object
    /// types 18 and 20; one create of each, alone in a subroutine gated on
    /// the stand's owner team; the stand trigger clears `NEW_FLAG` and calls
    /// red, blue and the setup; and the setup is the single-type script's,
    /// action for action, gated on a flag having been made.
    #[test]
    fn each_team_makes_its_own_flag_type() {
        let v = ctf(Some(20), false);
        assert_eq!(v.object_types, vec![18, 20]);

        let creates: Vec<(u16, u16)> = v
            .triggers
            .iter()
            .enumerate()
            .flat_map(|(t, _)| {
                actions(&v, t as u16).iter().filter_map(move |a| match a {
                    Action::CreateObject {
                        object_type: Some(ty),
                        ..
                    } => Some((t as u16, *ty)),
                    _ => None,
                })
            })
            .collect();
        assert_eq!(
            creates.iter().map(|c| c.1).collect::<Vec<_>>(),
            vec![18, 20],
            "a create of each flag type and nothing else"
        );
        for (&(t, ty), team) in creates.iter().zip([0i8, 1]) {
            let trigger = &v.triggers[t as usize];
            assert_eq!(trigger.kind, TriggerKind::Do);
            assert_eq!(trigger.attribute, ATTR_SUBROUTINE);
            let conds = conditions(&v, t);
            assert_eq!(conds.len(), 1, "type {ty}: one condition");
            assert_eq!(
                conds[0].kind,
                ConditionKind::Compare {
                    a: Var::Team(Team::ObjectOwner(object::CURRENT)),
                    b: Var::Team(Team::Ref(team::team(team))),
                    op: Compare::Equal,
                }
            );
            assert!(!conds[0].negate);
            assert_eq!(
                actions(&v, t),
                &[Action::CreateObject {
                    object_type: Some(ty),
                    out: Object::Ref(NEW_FLAG),
                    at: Object::Ref(object::CURRENT),
                    label: Some(FLAGS),
                    flags: NEVER_GARBAGE_COLLECT,
                    offset: [0, 0, 2],
                    name: None,
                }]
            );
        }

        let stand = stand_trigger(&v);
        let conds = conditions(&v, stand);
        assert_eq!(conds.len(), 1, "the stand trigger asks only for no flag");
        let acts = actions(&v, stand);
        let calls: Vec<u16> = acts[1..]
            .iter()
            .map(|a| match a {
                Action::CallTrigger(t) => *t,
                other => panic!("the stand trigger does {other:?}"),
            })
            .collect();
        assert_eq!(
            acts[0],
            Action::ModifyVariable {
                a: obj(NEW_FLAG),
                b: obj(object::NONE),
                op: Op::Set,
            }
        );
        assert_eq!(&calls[..2], &[creates[0].0, creates[1].0]);
        assert_eq!(calls.len(), 3);
        let made = calls[2];
        assert_eq!(v.triggers[made as usize].kind, TriggerKind::Do);
        assert_eq!(
            conditions(&v, made)
                .iter()
                .map(|c| (c.kind.clone(), c.action_offset))
                .collect::<Vec<_>>(),
            vec![(
                ConditionKind::Compare {
                    a: obj(NEW_FLAG),
                    b: obj(object::NONE),
                    op: Compare::NotEqual,
                },
                0
            )]
        );

        let single = ctf(None, false);
        assert_eq!(single.object_types, vec![18]);
        let single_acts = actions(&single, stand_trigger(&single));
        assert!(matches!(
            single_acts[0],
            Action::CreateObject {
                object_type: Some(18),
                ..
            }
        ));
        // The extra fall check shifts the team-index helper by one.
        // Compare the entire setup, including the target of its final call.
        let setup = actions(&v, made);
        let (a, rest) = setup.split_last().unwrap();
        let (b, other) = single_acts[1..].split_last().unwrap();
        assert_eq!(rest, other);
        let (Action::CallTrigger(a), Action::CallTrigger(b)) = (a, b) else { panic!("team index") };
        assert_eq!(actions(&v, *a), actions(&single, *b));
        assert_eq!(conditions(&v, *a), conditions(&single, *b));
    }

    #[test]
    fn ctf_triggers_cover_their_conditions_and_actions() {
        for blue in [Some(20), None] {
            let v = ctf(blue, true);
            check_ranges(&v);
            for a in &v.actions {
                if let Action::CallTrigger(t) = a {
                    assert_eq!(v.triggers[*t as usize].attribute, ATTR_SUBROUTINE);
                }
            }
        }
    }
}
