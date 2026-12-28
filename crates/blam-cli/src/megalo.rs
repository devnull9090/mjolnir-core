//! `mjolnir megalo` — write Megalo game variants (docs/re/megalo_engine.md)
//! the simulation can load from a `.mglo` file.

use std::path::PathBuf;

use anyhow::{Context, Result};
use blam_megalo::Variant;
use clap::{Args, Subcommand, ValueEnum};

#[derive(Args)]
pub struct MegaloArgs {
    #[command(subcommand)]
    pub command: MegaloCommand,
}

#[derive(Subcommand)]
pub enum MegaloCommand {
    /// Write a variant as the simulation's decoder reads it.
    Write(WriteArgs),
    /// Read a variant back and print what it holds.
    Read {
        /// The `.mglo` file.
        file: PathBuf,
    },
    /// List everything a variant holds, through the simulation's grammar
    /// (blam_megalo::raw): header, options, traits, teams, strings, and
    /// the script as triggers with named conditions and actions. Reads a
    /// `.mglo` stream or an MCC Halo Reach `.bin` (BLF; Megalo variants
    /// only), and checks that it encodes back bit for bit.
    Dump {
        /// The `.mglo` or `.bin` file.
        file: PathBuf,
        /// Write the listing here instead of printing it.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Check a `.mglo` is one the simulation can decode safely, within its
    /// store capacities — the guard to run on distributed variant content
    /// before the simulation's file loader decodes it. Exits non-zero if the
    /// file is malformed or out of bounds (docs/re/variant_network_safety.md).
    Validate {
        /// The `.mglo` file.
        file: PathBuf,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Mode {
    /// Pelican Warfare: red/blue deployment, persistent three-site control,
    /// respawns at permanent homes; native transport consumes replicated phases.
    Warfare,
    /// No rules: players spawn, nothing scores.
    Empty,
    /// Free-for-all Slayer: a kill scores 1, a suicide costs 1; the round
    /// ends at the score to win.
    Slayer,
    /// Team Slayer, Red against Blue: a kill of an enemy scores 1, a kill of
    /// a teammate or a suicide costs 1, and a team wins at the score to win.
    TeamSlayer,
    /// Interpreter smoke test: every player scores 1 every tick.
    Tick,
    /// Trait test, not a released mode: Slayer with every living player at
    /// 150% speed, 150% damage and in active camo, to measure them in game.
    TraitTest,
    /// Capture the Flag (CE rules): flags on the map's `ctf_flag_return`
    /// stands; carry the enemy's to your own while yours is home.
    Ctf,
    /// Assault: CTF with one flag at a time. Attackers carry the defender's
    /// flag to their own stand; a capture or the clock swaps the sides.
    Assault,
    /// Both teams can take the shared flag to their own return post.
    NeutralFlag,
    /// Carry the shared objective to an enemy bomb site for an immediate score.
    NeutralBomb,
    /// Free-for-all Oddball: hold the neutral skull to score seconds.
    Oddball,
    /// Team Oddball: Oddball, the carrier's seconds counting for their team.
    TeamOddball,
    /// Juggernaut, CE's rule: kill it to become it; it scores for its kills,
    /// and killing it scores. The Juggernaut deals extra damage.
    Juggernaut,
    /// Stalker: Juggernaut, the Juggernaut invisible and fast, everyone else
    /// taking half damage.
    Stalker,
    /// Reverse Tag: passed like Juggernaut, but "it" scores a point a second,
    /// slowed; kills score nothing.
    ReverseTag,
    /// King: one fixed hill all game; uncontested control scores seconds.
    Koth,
    /// Crazy King: King, the hill moving to a random other one.
    CrazyKing,
    /// Team King: the hill moves, Red against Blue.
    TeamKoth,
    /// Race: touch the flags in order; a lap scores 1.
    Race,
    /// Team Race: laps add up across the team.
    TeamRace,
    /// Rally: touch the one live flag; it scores 1 and moves.
    Rally,
    /// Team Rally: flags add up across the team.
    TeamRally,
}

#[derive(Args)]
pub struct WriteArgs {
    #[arg(long, value_enum, default_value = "slayer")]
    pub mode: Mode,
    /// Score to win (default 25; 50 for Team Slayer; 3 captures for CTF; 120
    /// seconds for Oddball, King and Reverse Tag; 15 for Juggernaut, Rally and
    /// Team Rally; 10 for Stalker; 3 laps for Race). Team Race defaults to 6:
    /// CE's is 3 laps of each
    /// team's slowest player, and a team's score here is only ever its
    /// players' sum.
    #[arg(long)]
    pub score: Option<u16>,
    /// Warfare: connected players required to start the warmup countdown.
    #[arg(long, default_value_t = 2)]
    pub minimum_players: u8,
    /// Warfare: seconds of warmup once the minimum player count is met, for
    /// the rest to join and get ready.
    #[arg(long, default_value_t = 60)]
    pub warmup_seconds: u16,
    /// Warfare: length of the initial transport/drop phase.
    #[arg(long, default_value_t = 60)]
    pub insertion_seconds: u16,
    /// Warfare: seconds to capture a neutral site (twice this to take an enemy site).
    #[arg(long, default_value_t = 15)]
    pub capture_seconds: u16,
    /// Warfare: seconds for Covenant AI alone in a zone to take it from neutral
    /// (a team's zone drains to neutral first, at the capture rate).
    #[arg(long, default_value_t = 30)]
    pub covenant_capture_seconds: u16,
    /// Warfare: let living vehicle occupants capture and contest sites.
    #[arg(long)]
    pub allow_mounted_capture: bool,
    /// Warfare: minutes of combat after deployment (independent of the base round timer).
    #[arg(long, default_value_t = 20)]
    pub warfare_minutes: u8,
    /// Warfare: seconds the Covenant must hold all three zones to win the match
    /// (both teams lose); 0 turns the rule off.
    #[arg(long, default_value_t = 60)]
    pub covenant_hold_seconds: u16,
    /// Rounds in a game (1..=31). An end of round before the last resets
    /// the round in place; the last ends the game, and the game's own return
    /// to the menu then drops every fireteam client. MJOLNIR's matches are
    /// one round: at its end MJOLNIRHud shows who won and the host takes the
    /// fireteam back to the lobby itself, so the default keeps the game from
    /// ever ending on its own (docs/multiplayer_postgame.md).
    #[arg(long, default_value_t = 31)]
    pub rounds: u8,
    /// CTF: the red flag's index in `multiplayer_object_type_list` (entry
    /// 18, which tools/level/build_ctf_flag.sh adds); with `--single-flag`,
    /// both teams' flag.
    #[arg(long, default_value_t = 18)]
    pub flag_type: u16,
    /// CTF: the blue flag's index in `multiplayer_object_type_list` (entry
    /// 20, `flag_blue`, from the same script). Its tag's default model
    /// variant is `blue`, which MJOLNIRLevelLoader reads off the actor to
    /// colour the flag (docs/game_modes.md, 2.2).
    #[arg(long, default_value_t = 20)]
    pub blue_flag_type: u16,
    /// CTF: one flag type for both teams (`--flag-type`), the script from
    /// before the blue flag tag, for a CE runtime pack without
    /// `pakchunk990-MJOLNIRFLAGB_P`: the simulation drops a variant whose
    /// object types the installed list lacks, rules and all. With
    /// `--tick-rate 30` and `--no-random-items` as well it writes the
    /// ctf.mglo released before, but for the flag's corrected waypoint icon
    /// (the idle random item pool declares no object type, so it needs no
    /// newer pack either).
    #[arg(long)]
    pub single_flag: bool,
    /// Seconds a dropped flag or loose ball lies before it resets. Halo 2
    /// ball stands marked for a 40-second return use their own rule.
    #[arg(long, default_value_t = 30)]
    pub reset_seconds: u16,
    /// Assault: seconds a side defends before the sides swap.
    #[arg(long, default_value_t = 300)]
    pub side_seconds: u16,
    /// CTF: raise marker incidents through the capture check (diagnostic).
    #[arg(long)]
    pub debug_capture: bool,
    /// Halo CE health packs (blam_megalo::powerups): the pack's index in
    /// `multiplayer_object_type_list` (the entry
    /// tools/level/build_ctf_flag.sh adds).
    #[arg(long, default_value_t = 19)]
    pub health_type: u16,
    /// Seconds before a taken health pack comes back.
    #[arg(long, default_value_t = 30)]
    pub health_respawn_seconds: u16,
    /// How close a player must come to a health pack, in feet (ten to a
    /// world unit).
    #[arg(long, default_value_t = 8)]
    pub health_reach_feet: i16,
    /// Leave health packs out.
    #[arg(long)]
    pub no_health_packs: bool,
    /// Random item spots (blam_megalo::random_items): fill the pool's slots
    /// from this level file's `random_items` (or a JSON list of such
    /// groups), taking the groups whose families include this mode's. For a
    /// variant made for one map, and for tests: the shared variants are
    /// written without it, their slots idle, and MJOLNIRLevelLoader fills
    /// them from the level when a match starts.
    #[arg(long, value_name = "FILE")]
    pub random_items: Option<PathBuf>,
    /// How far from its spot a random item may lie and still be the spot's,
    /// in feet (ten to a world unit); farther, the spot counts down to its
    /// next draw.
    #[arg(long, default_value_t = 10)]
    pub random_item_reach_feet: i16,
    /// How near a player's biped a random item that left its spot counts as
    /// that player's, in feet: the spot then does not delete it when it
    /// draws again.
    #[arg(long, default_value_t = 10)]
    pub random_item_held_feet: i16,
    /// Leave the random item pool out. The idle pool declares no object
    /// type, so this is not needed for an older CE runtime pack; only a
    /// variant written with `--random-items` declares its groups' types.
    #[arg(long)]
    pub no_random_items: bool,
    /// Simulation ticks per second, by which `--reset-seconds` and
    /// `--health-respawn-seconds` become the tick counts the script counts
    /// down. The simulation runs 60 (its game options' tick rate, 0x3c;
    /// docs/game_modes.md, 1.2); at 30 both lasted half as long as asked.
    #[arg(long, default_value_t = 60)]
    pub tick_rate: u16,
    /// Crazy King and Team King: seconds before the hill moves.
    #[arg(long, default_value_t = 60)]
    pub hill_seconds: u16,
    /// A Megalo label the map's "hide unless megalo required" objects must
    /// carry to be placed (repeatable): an object filter on the label, which
    /// the script itself never uses. CE's vehicle sets per game type
    /// (docs/ce_map_conversion.md, "Vehicle sets").
    #[arg(long = "require-label", value_name = "LABEL")]
    pub require_labels: Vec<String>,
    /// Put CE's vehicle set labels (`ce_<type>_<rank>`, VEHICLE_SET_TYPES x
    /// 1..=VEHICLE_SET_RANKS) and the spawn set labels (`spawn_set_<k>`,
    /// 0..SPAWN_SET_POOL) in the string table, and write `<out>.layout.json`
    /// beside the variant: the bit its object filters begin at, the filters
    /// it has, and each label's string index, from which MJOLNIRLevelLoader
    /// adds a map's spawn and vehicle set filters when a match starts.
    #[arg(long)]
    pub vehicle_label_pool: bool,
    #[command(flatten)]
    pub base: BaseArgs,
    #[arg(long)]
    pub out: PathBuf,
}

/// The base options a host can change (docs/host_game_settings.md), each
/// left at MJOLNIR's default when not given.
#[derive(Args)]
pub struct BaseArgs {
    /// Minutes before the round ends (0: no limit).
    #[arg(long)]
    pub time_limit: Option<u8>,
    /// Sudden death, stored plus one (0: unlimited, 1: none, n: n-1 s).
    #[arg(long)]
    pub sudden_death_raw: Option<u8>,
    /// Lives per round (0: unlimited; at most 63).
    #[arg(long)]
    pub lives: Option<u8>,
    /// Lives per team (0: unlimited; at most 127).
    #[arg(long)]
    pub team_lives: Option<u8>,
    /// Seconds before a respawn (default 5).
    #[arg(long)]
    pub respawn_seconds: Option<u8>,
    /// Seconds added after a suicide (default 5).
    #[arg(long)]
    pub suicide_seconds: Option<u8>,
    /// Seconds added after killing a teammate (default 5).
    #[arg(long)]
    pub betrayal_seconds: Option<u8>,
    /// Seconds added to each successive respawn (at most 15).
    #[arg(long)]
    pub respawn_growth: Option<u8>,
    /// Social options' team changing field (u2).
    #[arg(long)]
    pub team_changing: Option<u8>,
    /// Social options' five flags as one number (u5; order unverified).
    #[arg(long)]
    pub social_flags: Option<u8>,
    /// What the map variant may place (u6; default 0b011111).
    #[arg(long)]
    pub map_flags: Option<u8>,
    /// Every player's trait, `name=value` (repeatable; names in
    /// blam_megalo::variant::TRAITS, 0 = unchanged).
    #[arg(long = "trait", value_name = "NAME=VALUE")]
    pub traits: Vec<String>,
    /// A respawn trait, `name=value` (repeatable).
    #[arg(long = "respawn-trait", value_name = "NAME=VALUE")]
    pub respawn_traits: Vec<String>,
    /// Seconds the respawn traits last (at most 63).
    #[arg(long)]
    pub respawn_traits_seconds: Option<u8>,
}

fn set_traits(t: &mut blam_megalo::variant::Traits, pairs: &[String]) -> Result<()> {
    for pair in pairs {
        let (name, value) = pair
            .split_once('=')
            .with_context(|| format!("{pair}: expected NAME=VALUE"))?;
        let value: u8 = value
            .parse()
            .with_context(|| format!("{pair}: the value is not a number"))?;
        t.set(name, value)
            .map_err(|e| anyhow::anyhow!("{pair}: {e}"))?;
    }
    Ok(())
}

impl BaseArgs {
    fn apply(&self, b: &mut blam_megalo::variant::BaseOptions) -> Result<()> {
        let fields = [
            (self.time_limit, &mut b.time_limit),
            (self.sudden_death_raw, &mut b.sudden_death_raw),
            (self.lives, &mut b.lives),
            (self.team_lives, &mut b.team_lives),
            (self.respawn_seconds, &mut b.respawn_seconds),
            (self.suicide_seconds, &mut b.suicide_seconds),
            (self.betrayal_seconds, &mut b.betrayal_seconds),
            (self.respawn_growth, &mut b.respawn_growth),
            (self.team_changing, &mut b.team_changing),
            (self.social_flags, &mut b.social_flags),
            (self.map_flags, &mut b.map_flags),
            (self.respawn_traits_seconds, &mut b.respawn_traits_seconds),
        ];
        for (value, field) in fields {
            if let Some(v) = value {
                *field = v;
            }
        }
        set_traits(&mut b.player_traits, &self.traits)?;
        set_traits(&mut b.respawn_traits, &self.respawn_traits)
    }
}

/// Object filters the simulation holds (see `--require-label`).
pub const MAX_FILTERS: usize = 16;

/// CE's vehicle set categories, as tools/level/gen_ce_level.py labels them.
pub const VEHICLE_SET_TYPES: [&str; 7] = [
    "warthog", "rwarthog", "scorpion", "ghost", "banshee", "turret", "other",
];
/// Ranks per category and team (`ce_<type>_<rank>`); a map's further ones
/// share the last.
pub const VEHICLE_SET_RANKS: u8 = 10;
/// Spawn set labels (`spawn_set_<k>`, 0..SPAWN_SET_POOL), as
/// tools/level/gen_ce_level.py gives a map's hidden spawn points (#360).
pub const SPAWN_SET_POOL: u8 = 16;

/// The multiplayer object type list by index (entries 0-17 the game's, the
/// rest tools/level/build_ctf_flag.sh's).
const OBJECT_TYPES: &str = include_str!("../../../defs/level/object-types.json");

/// The object types a random item spot can create: the list's `random_item`
/// entries.
pub fn random_item_types() -> Result<Vec<u16>> {
    let table: serde_json::Value =
        serde_json::from_str(OBJECT_TYPES).context("defs/level/object-types.json")?;
    let rows = table["object_types"]
        .as_array()
        .context("object-types.json: no object_types")?;
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        anyhow::ensure!(
            row["index"].as_u64() == Some(i as u64),
            "object-types.json: entry {i} is out of order"
        );
        if row["random_item"].as_bool() == Some(true) {
            out.push(i as u16);
        }
    }
    Ok(out)
}

/// The lowest version a dependency range admits, as the launcher reads
/// ranges (`semver` requirements; a bare full version is an exact pin). 0.0.0
/// for a range with no lower bound. `>1.32.0` counts from 1.32.0: nothing
/// between it and the next release is told apart.
pub fn range_floor(range: &str) -> Result<semver::Version> {
    let range = range.trim();
    let normalized = if semver::Version::parse(range).is_ok() {
        format!("={range}")
    } else {
        range.to_string()
    };
    let req = semver::VersionReq::parse(&normalized)
        .with_context(|| format!("unsupported runtime range {range:?}"))?;
    let mut floor = semver::Version::new(0, 0, 0);
    for c in &req.comparators {
        if matches!(c.op, semver::Op::Less | semver::Op::LessEq) {
            continue;
        }
        let low = semver::Version::new(c.major, c.minor.unwrap_or(0), c.patch.unwrap_or(0));
        floor = floor.max(low);
    }
    Ok(floor)
}

/// Why a level cannot go into a pack that asks for the CE runtime range
/// `runtime`: a line for each random item group and object type whose entry
/// of the multiplayer object type list a later runtime added (its `runtime`
/// in defs/level/object-types.json) than the range's lowest. The loader
/// declares those types in the game variant, and the simulation of a
/// runtime without them drops the variant's whole script. Empty when the
/// level can be packed. tools/level/runtime_needs.py is the same check for
/// the tools that bake before they pack.
pub fn random_item_runtime_problems(level: &serde_json::Value, runtime: &str) -> Result<Vec<String>> {
    let Some(groups) = level["random_items"].as_array().filter(|g| !g.is_empty()) else {
        return Ok(Vec::new());
    };
    let table: serde_json::Value =
        serde_json::from_str(OBJECT_TYPES).context("defs/level/object-types.json")?;
    let rows = table["object_types"]
        .as_array()
        .context("object-types.json: no object_types")?;
    let floor = range_floor(runtime)?;
    let mut out = Vec::new();
    for group in groups {
        let mut name = format!("random_items group {}", group["order"]);
        if let Some(collection) = group["collection"].as_str() {
            name += &format!(" ({collection})");
        }
        for item in group["items"].as_array().into_iter().flatten() {
            let row = item["object_type"].as_u64().and_then(|i| rows.get(i as usize));
            let Some(row) = row else {
                out.push(format!(
                    "{name}: object type {} is not in the multiplayer object type list (defs/level/object-types.json)",
                    item["object_type"]
                ));
                continue;
            };
            let Some(needs) = row["runtime"].as_str() else {
                continue;
            };
            let version = semver::Version::parse(needs)
                .with_context(|| format!("object-types.json: entry {}'s runtime", row["index"]))?;
            if version > floor {
                out.push(format!(
                    "{name}: {} (object type {}) needs CE runtime {needs} or later; the pack's runtime range {runtime} admits {floor}",
                    row["name"].as_str().unwrap_or("?"),
                    row["index"]
                ));
            }
        }
    }
    Ok(out)
}

/// The family a game type takes a map's pickups as, on a map from `game`
/// (`halo1`, `halo2`, ...): MJOLNIRLevelLoader's `VehicleSets.spawnFamily`,
/// which gives a game type it has no family for (Warfare) Slayer's. None for
/// the test variants, which no release builds; every other variant carries
/// the random item pool.
pub fn item_family(mode: Mode, game: Option<&str>) -> Option<&'static str> {
    Some(match mode {
        Mode::Slayer | Mode::TeamSlayer | Mode::Warfare => "slayer",
        Mode::Ctf | Mode::Assault | Mode::NeutralFlag | Mode::NeutralBomb => "ctf",
        Mode::Koth | Mode::CrazyKing | Mode::TeamKoth => "king",
        Mode::Oddball | Mode::TeamOddball | Mode::Stalker | Mode::ReverseTag => "oddball",
        // Halo 2 on has Juggernaut placements of its own; CE's plays as Oddball.
        Mode::Juggernaut => match game {
            None | Some("halo1") => "oddball",
            Some(_) => "juggernaut",
        },
        Mode::Race | Mode::TeamRace | Mode::Rally | Mode::TeamRally => "race",
        Mode::Empty | Mode::Tick | Mode::TraitTest => return None,
    })
}

/// A level's `random_items` groups that `family` plays with, as slots.
/// `respawn_seconds` 0 is a pickup that never comes back; a time past what
/// the script's 16-bit countdown holds is cut to it (546 s at 60 ticks).
pub fn random_item_groups(
    file: &std::path::Path,
    mode: Mode,
    tick_rate: u16,
) -> Result<Vec<blam_megalo::random_items::Group>> {
    use blam_megalo::random_items::{Entry, Group};
    let text =
        std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let doc: serde_json::Value =
        serde_json::from_str(&text).with_context(|| format!("{}: not JSON", file.display()))?;
    let (rows, game) = match &doc {
        serde_json::Value::Array(rows) => (rows.clone(), None),
        level => (
            level["random_items"].as_array().cloned().unwrap_or_default(),
            level["game"].as_str(),
        ),
    };
    let Some(family) = item_family(mode, game) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let at = || format!("{}: random_items[{i}]", file.display());
        let families = row["families"].as_array().with_context(|| format!("{}: no families", at()))?;
        if !families.iter().any(|f| f.as_str() == Some(family)) {
            continue;
        }
        let slot = row["slot"].as_u64().with_context(|| format!("{}: no slot", at()))? as usize;
        // The spawn order the group's spots carry.
        let order = row["order"]
            .as_i64()
            .and_then(|n| i16::try_from(n).ok())
            .with_context(|| format!("{}: no order", at()))?;
        let seconds = row["respawn_seconds"]
            .as_u64()
            .with_context(|| format!("{}: no respawn_seconds", at()))?;
        let mut items = Vec::new();
        for item in row["items"].as_array().with_context(|| format!("{}: no items", at()))? {
            let number = |key: &str| {
                item[key]
                    .as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .with_context(|| format!("{}: an item's {key} is not a whole number", at()))
            };
            items.push(Entry {
                object_type: number("object_type")?,
                weight: number("weight")?,
            });
        }
        let ticks = (seconds * u64::from(tick_rate)).min(i16::MAX as u64) as i16;
        out.push(Group {
            slot,
            order,
            items,
            respawn_ticks: (seconds > 0).then_some(ticks),
        });
    }
    Ok(out)
}

pub fn run(a: MegaloArgs) -> Result<()> {
    match a.command {
        MegaloCommand::Write(w) => {
            anyhow::ensure!(
                w.tick_rate > 0 && w.tick_rate <= 32767,
                "--tick-rate must be 1..32767"
            );
            if matches!(w.mode, Mode::Ctf | Mode::Assault)
                && !w.single_flag
                && w.blue_flag_type == w.flag_type
            {
                anyhow::bail!(
                    "--blue-flag-type is --flag-type ({}): one type for both teams is --single-flag",
                    w.flag_type
                );
            }
            anyhow::ensure!(
                !(matches!(w.mode, Mode::Assault) && w.single_flag),
                "Assault tells the defender's stand by its flag type: --single-flag cannot work"
            );
            let reset_ticks = || {
                anyhow::ensure!(
                    (w.tick_rate as i16).checked_mul(blam_megalo::objectives::H2_BALL_SECONDS).is_some(),
                    "Halo 2 oddball reset exceeds 32767 ticks"
                );
                i16::try_from(u32::from(w.reset_seconds) * u32::from(w.tick_rate))
                    .context("oddball reset exceeds 32767 ticks")
            };
            let hill_ticks = || {
                i16::try_from(u32::from(w.hill_seconds) * u32::from(w.tick_rate))
                    .context("hill duration exceeds 32767 ticks")
            };
            let tick_rate = w.tick_rate as i16;
            if w.allow_mounted_capture && !matches!(w.mode, Mode::Warfare) {
                anyhow::bail!("--allow-mounted-capture requires --mode warfare");
            }
            let v = match w.mode {
                Mode::Warfare => Variant::warfare(blam_megalo::warfare::Warfare {
                    score_to_win: w.score.unwrap_or(500),
                    tick_rate: w.tick_rate,
                    minimum_players: w.minimum_players,
                    warmup_seconds: w.warmup_seconds,
                    insertion_seconds: w.insertion_seconds,
                    capture_seconds: w.capture_seconds,
                    covenant_capture_seconds: w.covenant_capture_seconds,
                    allow_mounted_capture: w.allow_mounted_capture,
                    match_minutes: w.warfare_minutes,
                    covenant_hold_seconds: w.covenant_hold_seconds,
                })
                .map_err(|e| anyhow::anyhow!("{e}"))?,
                Mode::Empty => Variant::empty(w.score.unwrap_or(25)),
                Mode::Slayer => Variant::slayer(w.score.unwrap_or(25)),
                Mode::TeamSlayer => Variant::team_slayer(w.score.unwrap_or(50)),
                Mode::Tick => Variant::tick(w.score.unwrap_or(25)),
                Mode::TraitTest => Variant::trait_test(w.score.unwrap_or(25)),
                Mode::Oddball => Variant::oddball(
                    w.score.unwrap_or(120),
                    w.flag_type,
                    tick_rate,
                    reset_ticks()?,
                ),
                Mode::TeamOddball => Variant::team_oddball(
                    w.score.unwrap_or(120),
                    w.flag_type,
                    tick_rate,
                    reset_ticks()?,
                ),
                Mode::Juggernaut => Variant::juggernaut(w.score.unwrap_or(15)),
                Mode::Stalker => Variant::stalker(w.score.unwrap_or(10)),
                Mode::ReverseTag => Variant::reverse_tag(w.score.unwrap_or(120), tick_rate),
                Mode::Koth => Variant::koth(w.score.unwrap_or(120), tick_rate),
                Mode::CrazyKing => {
                    Variant::crazy_king(w.score.unwrap_or(120), tick_rate, hill_ticks()?)
                }
                Mode::TeamKoth => {
                    Variant::team_koth(w.score.unwrap_or(120), tick_rate, hill_ticks()?)
                }
                Mode::Race => Variant::race(w.score.unwrap_or(3)),
                Mode::TeamRace => Variant::team_race(w.score.unwrap_or(6)),
                Mode::Rally => Variant::rally(w.score.unwrap_or(15)),
                Mode::TeamRally => Variant::team_rally(w.score.unwrap_or(15)),
                Mode::Ctf | Mode::Assault | Mode::NeutralFlag | Mode::NeutralBomb => {
                    use blam_megalo::ctf::{Ctf, Neutral};
                    let rules = Ctf {
                        flag_type: w.flag_type,
                        blue_flag_type: (!w.single_flag).then_some(w.blue_flag_type),
                        score_to_win: w.score.unwrap_or(3),
                        reset_ticks: i16::try_from(
                            u32::from(w.reset_seconds) * u32::from(w.tick_rate),
                        )
                        .context("--reset-seconds times --tick-rate is past 32767 ticks")?,
                        assault: if matches!(w.mode, Mode::Assault) {
                            let ticks = u32::from(w.side_seconds) * u32::from(w.tick_rate);
                            Some(i16::try_from(ticks).context(
                                "--side-seconds times --tick-rate is past 32767 ticks",
                            )?)
                        } else {
                            None
                        },
                        debug: w.debug_capture,
                    };
                    match w.mode {
                        Mode::NeutralFlag => Variant::neutral(rules, Neutral::Flag),
                        Mode::NeutralBomb => Variant::neutral(rules, Neutral::Bomb),
                        _ => Variant::ctf(rules),
                    }
                }
            };
            let mut v = Variant {
                rounds: w.rounds,
                ..v
            };
            if !matches!(
                w.mode,
                Mode::Empty | Mode::Tick | Mode::TraitTest | Mode::Warfare
            ) {
                v = v.with_time_limit();
            }
            w.base.apply(&mut v.base)?;
            let ticks = |seconds: u16, what: &str| {
                i16::try_from(u32::from(seconds) * u32::from(w.tick_rate))
                    .with_context(|| format!("{what} times --tick-rate is past 32767 ticks"))
            };
            let v = if w.no_health_packs
                || matches!(
                    w.mode,
                    Mode::Empty | Mode::Tick | Mode::TraitTest | Mode::Warfare
                ) {
                v
            } else {
                v.with_health_packs(blam_megalo::powerups::HealthPacks {
                    object_type: w.health_type,
                    respawn_ticks: ticks(w.health_respawn_seconds, "--health-respawn-seconds")?,
                    reach_feet: w.health_reach_feet,
                })
                .map_err(|e| anyhow::anyhow!("{e}"))?
            };
            let mut v = v;
            for spec in &w.require_labels {
                // `LABEL` or `LABEL@TEAM` (0-based team: 0 red, 1 blue).
                let (label, team) = match spec.split_once('@') {
                    Some((l, t)) => (
                        l,
                        Some(
                            t.parse::<u8>()
                                .with_context(|| format!("{spec}: team must be a number"))?,
                        ),
                    ),
                    None => (spec.as_str(), None),
                };
                let label = &label.to_string();
                let s = match v.strings.iter().position(|s| s == label) {
                    Some(i) => i,
                    None => {
                        v.strings.push(label.clone());
                        v.strings.len() - 1
                    }
                };
                let s = u8::try_from(s).context("too many strings for a label")?;
                let f = blam_megalo::variant::Filter { label: s, team };
                if !v.filters.contains(&f) {
                    v.filters.push(f);
                }
            }
            // The format counts to 31, but the simulation holds 16: 17 put
            // every object out of play and lost the GPU device (Death
            // Island, 2026-10-08); 9 were fine.
            let mut pool = serde_json::Map::new();
            if w.vehicle_label_pool {
                for t in VEHICLE_SET_TYPES {
                    for r in 1..=VEHICLE_SET_RANKS {
                        let label = format!("ce_{t}_{r}");
                        let i = match v.strings.iter().position(|s| *s == label) {
                            Some(i) => i,
                            None => {
                                v.strings.push(label.clone());
                                v.strings.len() - 1
                            }
                        };
                        pool.insert(label, serde_json::json!(i));
                    }
                }
                for k in 0..SPAWN_SET_POOL {
                    let label = format!("spawn_set_{k}");
                    let i = match v.strings.iter().position(|s| *s == label) {
                        Some(i) => i,
                        None => {
                            v.strings.push(label.clone());
                            v.strings.len() - 1
                        }
                    };
                    pool.insert(label, serde_json::json!(i));
                }
                if v.strings.len() > 127 {
                    anyhow::bail!("{} strings; the table holds at most 127", v.strings.len());
                }
            }
            // The random item pool goes in last: its numbers' places in the
            // stream, which the layout lists, depend on everything before
            // them.
            let mut random_layout = None;
            if w.random_items.is_some() && w.no_random_items {
                anyhow::bail!("--random-items with --no-random-items");
            }
            if !w.no_random_items && item_family(w.mode, None).is_some() {
                use blam_megalo::random_items as ri;
                let pool = ri::RandomItems {
                    object_types: random_item_types()?,
                    reach_feet: w.random_item_reach_feet,
                    held_feet: w.random_item_held_feet,
                    groups: match &w.random_items {
                        Some(file) => random_item_groups(file, w.mode, w.tick_rate)?,
                        None => Vec::new(),
                    },
                };
                let slots = ri::layout(&v, &pool).map_err(|e| anyhow::anyhow!("{e}"))?;
                let type_bits = ri::type_bits(&v, &pool).map_err(|e| anyhow::anyhow!("{e}"))?;
                let (first_bit, end_bit) = ri::extent(&slots);
                random_layout = Some(serde_json::json!({
                    "label": ri::SPOT_LABEL,
                    "tick_rate": w.tick_rate,
                    "bits": ri::FIELD_BITS,
                    "never": ri::NEVER,
                    "items": ri::ITEMS,
                    "max_order": ri::MAX_ORDER,
                    // The bits the slots' fields lie in, first to past the
                    // last: the loader writes a field nowhere else.
                    "extent": [first_bit, end_bit],
                    // The types a slot may name, and the bit of the stream
                    // that declares each (set for the types a map's groups use).
                    "object_types": pool.object_types,
                    "object_type_bits": type_bits,
                    "slots": slots.iter().map(|s| serde_json::json!({
                        "order": s.order,
                        "respawn": s.respawn,
                        "total": s.total,
                        "thresholds": s.thresholds,
                        "types": s.types,
                    })).collect::<Vec<_>>(),
                }));
                v = v.with_random_items(&pool).map_err(|e| anyhow::anyhow!("{e}"))?;
            }
            if v.filters.len() > MAX_FILTERS {
                anyhow::bail!(
                    "{} object filters; the simulation holds at most {MAX_FILTERS}",
                    v.filters.len()
                );
            }
            let (bytes, filters_at) = v.write_layout().map_err(|e| anyhow::anyhow!("{e}"))?;
            if w.vehicle_label_pool {
                let mut layout = serde_json::json!({
                    "filters_at": filters_at,
                    "max_filters": MAX_FILTERS,
                    "filters": v.filters.iter().map(|f| serde_json::json!({"label": f.label, "team": f.team})).collect::<Vec<_>>(),
                    "labels": pool,
                });
                // Where MJOLNIRLevelLoader writes a map's random item groups
                // (random_items.lua).
                if let Some(r) = random_layout {
                    layout["random_items"] = r;
                }
                let path = w.out.with_extension("layout.json");
                std::fs::write(&path, serde_json::to_string_pretty(&layout)?)
                    .with_context(|| format!("writing {}", path.display()))?;
            }
            // Read back through the decoder's grammar and the simulation's
            // capacity bounds before anything ships.
            Variant::validate(&bytes).map_err(|e| anyhow::anyhow!("reads back wrong: {e}"))?;
            std::fs::write(&w.out, &bytes)
                .with_context(|| format!("writing {}", w.out.display()))?;
            println!(
                "wrote {} ({} bytes): {} condition(s), {} action(s), {} trigger(s), score to win {}, {} round(s)",
                w.out.display(),
                bytes.len(),
                v.conditions.len(),
                v.actions.len(),
                v.triggers.len(),
                v.score_to_win,
                v.rounds
            );
            Ok(())
        }
        MegaloCommand::Dump { file, out } => {
            let text = dump(&file)?;
            match out {
                Some(path) => std::fs::write(&path, text)
                    .with_context(|| format!("writing {}", path.display()))?,
                None => print!("{text}"),
            }
            Ok(())
        }
        MegaloCommand::Read { file } => {
            let bytes =
                std::fs::read(&file).with_context(|| format!("reading {}", file.display()))?;
            let v = Variant::read(&bytes).map_err(|e| anyhow::anyhow!("{e}"))?;
            println!("{v:#?}");
            Ok(())
        }
        MegaloCommand::Validate { file } => {
            let bytes =
                std::fs::read(&file).with_context(|| format!("reading {}", file.display()))?;
            Variant::validate(&bytes)
                .map_err(|e| anyhow::anyhow!("{}: rejected: {e}", file.display()))?;
            println!("{}: ok ({} bytes)", file.display(), bytes.len());
            Ok(())
        }
    }
}

/// The `megalo dump` listing of a `.mglo` or BLF `.bin` file.
fn dump(file: &std::path::Path) -> Result<String> {
    use blam_megalo::{blf, raw};
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let mut notes = vec![format!("file: {}", file.display())];
    let (payload, start, prefix): (&[u8], usize, Vec<(u64, u32)>) = if blf::is_blf(&bytes) {
        let v =
            blf::game_variant(&bytes).map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))?;
        if v.engine != blf::ENGINE_MEGALO {
            anyhow::bail!(
                "{}: a {} variant (engine type {}); only Megalo variants (engine type {}) are dumped",
                file.display(),
                blf::engine_name(v.engine),
                v.engine,
                blf::ENGINE_MEGALO
            );
        }
        notes.push(format!(
            "container: BLF `{}` chunk {}.{}, {}-byte payload, engine type {} ({}), variant from bit 4",
            String::from_utf8_lossy(&v.chunk),
            v.major,
            v.minor,
            v.payload.len(),
            v.engine,
            blf::engine_name(v.engine)
        ));
        (v.payload, 4, vec![(u64::from(v.engine), 4)])
    } else {
        notes.push(format!(
            "container: raw .mglo stream, {} bytes",
            bytes.len()
        ));
        (&bytes, 0, Vec::new())
    };
    let tree =
        raw::decode_at(payload, start).map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))?;
    if !tree.is_megalo() {
        let v = tree.version().unwrap_or(-1);
        anyhow::bail!(
            "{}: encoding version {v:#x} is not a Megalo variant's (the simulation reads only 0x6a and 0x6b)",
            file.display()
        );
    }
    notes.push(match raw::round_trip(payload, start, &prefix) {
        Ok(rt) => format!(
            "round trip: encodes back bit for bit; {} bit(s) after the variant, {} of them set",
            rt.trailing_bits, rt.trailing_ones
        ),
        Err(e) => format!("round trip: FAILS: {e}"),
    });
    blam_megalo::dump::dump(&tree, &notes).map_err(|e| anyhow::anyhow!("{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        write: WriteArgs,
    }

    fn write(args: &[&str], out: &std::path::Path) {
        let mut argv = vec!["megalo-write"];
        argv.extend_from_slice(args);
        argv.extend(["--out", out.to_str().unwrap()]);
        run(MegaloArgs {
            command: MegaloCommand::Write(Cli::parse_from(argv).write),
        })
        .unwrap();
    }

    /// tools/tests/fixtures/random_items, which the loader's Lua test
    /// (tools/tests/test_random_items.lua) writes a level's groups into, are
    /// what this writer makes now. After a change to the script, write them
    /// again: `MJOLNIR_UPDATE_FIXTURES=1 cargo test -p blam-cli fixtures`.
    #[test]
    fn the_random_item_fixtures_are_what_the_writer_makes() {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tools/tests/fixtures/random_items");
        let dir = std::env::temp_dir().join(format!("mjolnir-random-items-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let level = fixtures.join("level.json");
        let level = level.to_str().unwrap();
        let update = std::env::var_os("MJOLNIR_UPDATE_FIXTURES").is_some();
        let mut stale = Vec::new();
        for mode in ["slayer", "ctf", "warfare"] {
            write(&["--mode", mode, "--vehicle-label-pool"], &dir.join(format!("{mode}.mglo")));
            write(
                &["--mode", mode, "--vehicle-label-pool", "--random-items", level],
                &dir.join(format!("{mode}_filled.mglo")),
            );
            for name in [
                format!("{mode}.mglo"),
                format!("{mode}.layout.json"),
                format!("{mode}_filled.mglo"),
            ] {
                let made = std::fs::read(dir.join(&name)).unwrap();
                // A checkout may change a text file's line ends.
                let same = |kept: &Vec<u8>| match name.ends_with(".json") {
                    true => {
                        serde_json::from_slice::<serde_json::Value>(kept).ok()
                            == serde_json::from_slice(&made).ok()
                    }
                    false => *kept == made,
                };
                if std::fs::read(fixtures.join(&name)).ok().is_some_and(|k| same(&k)) {
                    continue;
                }
                if update {
                    std::fs::write(fixtures.join(&name), &made).unwrap();
                } else {
                    stale.push(name);
                }
            }
        }
        std::fs::remove_dir_all(&dir).ok();
        assert!(
            stale.is_empty(),
            "{stale:?} under tools/tests/fixtures/random_items differ from what `megalo write` makes; \
             write them again with MJOLNIR_UPDATE_FIXTURES=1"
        );
    }

    /// Every variant a release builds takes a map's pickups as the family
    /// the loader gives its game type (vehicle_sets.lua's MODE_FAMILY, with
    /// Slayer's for a game type it does not list), and so carries the pool.
    #[test]
    fn every_built_variant_has_the_loaders_family() {
        let lua = include_str!("../../../mods/MJOLNIRLevelLoader/Scripts/vehicle_sets.lua");
        let table = lua.split("local MODE_FAMILY = {").nth(1).unwrap();
        let table = table.split('}').next().unwrap();
        let loader: std::collections::HashMap<&str, &str> = table
            .split(',')
            .filter_map(|pair| pair.split_once('='))
            .map(|(k, v)| (k.trim(), v.trim().trim_matches('"')))
            .collect();
        assert_eq!(loader["team_koth"], "king");
        for &mode in Mode::value_variants() {
            let name = mode.to_possible_value().unwrap().get_name().replace('-', "_");
            let family = item_family(mode, Some("halo1"));
            if matches!(mode, Mode::Empty | Mode::Tick | Mode::TraitTest) {
                assert_eq!(family, None, "{name}");
                continue;
            }
            let wanted = loader.get(name.as_str()).copied().unwrap_or("slayer");
            assert_eq!(family, Some(wanted), "{name}");
        }
        assert_eq!(item_family(Mode::Juggernaut, Some("halo2")), Some("juggernaut"));
    }

    #[test]
    fn a_range_starts_at_its_lowest_version() {
        let floor = |range| range_floor(range).unwrap().to_string();
        assert_eq!(floor("^1.8.0"), "1.8.0");
        assert_eq!(floor("1.33.0"), "1.33.0");
        assert_eq!(floor(">=1.33.0, <2.0.0"), "1.33.0");
        assert_eq!(floor("~1.32"), "1.32.0");
        assert_eq!(floor(">1.32.4"), "1.32.4");
        assert_eq!(floor("<2.0.0"), "0.0.0");
        assert_eq!(floor("*"), "0.0.0");
        assert_eq!(floor("1.*"), "1.0.0");
        assert!(range_floor("the latest").is_err());
    }

    #[test]
    fn a_level_is_not_packed_for_a_runtime_older_than_its_random_items() {
        let table: serde_json::Value = serde_json::from_str(OBJECT_TYPES).unwrap();
        let rows = table["object_types"].as_array().unwrap();
        // The entries a runtime release added say which, and the ones every
        // released runtime has (the game's, the flags, the health pack) do not.
        let first_new = rows.iter().position(|r| r["runtime"].is_string()).unwrap();
        assert!(rows[first_new..].iter().all(|r| r["runtime"].is_string()));
        let needs = rows[first_new]["runtime"].as_str().unwrap();
        let needs = semver::Version::parse(needs).unwrap();
        let older = format!("^{}.{}.0", needs.major, needs.minor - 1);
        let level = |a: usize, b: usize| {
            serde_json::json!({"random_items": [
                {"slot": 0, "order": 1, "collection": "item collections/old", "items": [{"object_type": 4}, {"object_type": 6}]},
                {"slot": 1, "order": 2, "collection": "item collections/new", "items": [{"object_type": a}, {"object_type": b}]},
            ]})
        };
        // Weapons the game's list has always had: any runtime.
        assert_eq!(random_item_runtime_problems(&level(3, 5), "^1.0.0").unwrap(), Vec::<String>::new());
        assert!(random_item_runtime_problems(&serde_json::json!({}), "^1.0.0").unwrap().is_empty());
        // An added entry: refused for a range that admits an older runtime,
        // naming the group, the type and the runtime.
        let problems = random_item_runtime_problems(&level(first_new, 4), &older).unwrap();
        assert_eq!(problems.len(), 1);
        for part in [
            "random_items group 2 (item collections/new)".to_string(),
            format!("{} (object type {first_new})", rows[first_new]["name"].as_str().unwrap()),
            format!("needs CE runtime {needs} or later"),
            format!("range {older} admits {}.{}.0", needs.major, needs.minor - 1),
        ] {
            assert!(problems[0].contains(&part), "{} lacks {part}", problems[0]);
        }
        assert!(random_item_runtime_problems(&level(first_new, rows.len() - 1), "^1.0.0").unwrap().len() == 2);
        // And packed for one that starts at it.
        for range in [format!("^{needs}"), format!(">={needs}"), needs.to_string()] {
            assert!(random_item_runtime_problems(&level(first_new, rows.len() - 1), &range).unwrap().is_empty());
        }
        // An entry the list does not have at all.
        let problems = random_item_runtime_problems(&level(rows.len(), 4), &format!("^{needs}")).unwrap();
        assert!(problems[0].contains("is not in the multiplayer object type list"));
    }

    #[test]
    fn a_levels_groups_for_a_family() {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tools/tests/fixtures/random_items/level.json");
        let slots = |mode| -> Vec<(usize, i16)> {
            random_item_groups(&fixtures, mode, 60)
                .unwrap()
                .iter()
                .map(|g| (g.slot, g.order))
                .collect()
        };
        // Slayer's and CTF's own groups share slot 1; a spot's spawn order
        // tells them apart.
        assert_eq!(slots(Mode::Slayer), vec![(0, 1), (1, 3), (7, 4)]);
        assert_eq!(slots(Mode::Warfare), slots(Mode::Slayer));
        assert_eq!(slots(Mode::Ctf), vec![(0, 1), (1, 2)]);
        assert_eq!(slots(Mode::NeutralFlag), slots(Mode::Ctf));
        assert_eq!(slots(Mode::NeutralBomb), slots(Mode::Ctf));
        assert_eq!(slots(Mode::Empty), vec![]);
    }
}
