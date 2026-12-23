//! Pickups drawn at random by weight, as Megalo script any variant can carry.
//!
//! Halo 1 and Halo 2 place a pickup from an item collection: a list of items
//! with weights, of which the engine draws one by weight each time the spot
//! spawns (Blood Gulch's `shield-invisibility` is active camouflage 50, over
//! shield 50). A fixed placement can only ever be one of them, so the map
//! places a spot instead, an object labelled [`SPOT_LABEL`] whose spawn order
//! is its group's number ([`Group::order`], 1 on), and every tick, for each
//! spot:
//!
//! - an item it made that is gone (a powerup is used up), or farther than
//!   [`RandomItems::reach_feet`] from the spot (carried off, or knocked or
//!   slid away), starts the group's countdown;
//! - the countdown ticks down;
//! - with the countdown run out, an earlier item that still exists is
//!   deleted if nobody has it: no player carries it (Get Carrier) and no
//!   player's biped is within [`RandomItems::held_feet`] of it, which also
//!   spares a weapon on a player's back should Get Carrier not report one.
//!   Otherwise it is only forgotten. So an item that slid down a slope is
//!   replaced, not joined, and one a player has is never taken away;
//! - then it draws a number below the group's total weight, takes the item
//!   whose share of the range holds it, and creates one. The first appears
//!   as the match starts.
//!
//! Each spot also draws a number every tick and throws it away, so the later draws
//! depend on how long the match has run. The draws at the first tick do
//! not: they are the host's generator's first numbers.
//!
//! The variants are shared by every map, and the groups are a map's own. So a
//! variant carries [`SLOTS`] group slots of [`ITEMS`] items each, whose
//! numbers are 16-bit constants at fixed places in the stream ([`layout`]):
//! all zero as written, which leaves a slot idle, and filled in from the
//! level file when a match starts (MJOLNIRLevelLoader, random_items.lua) or
//! here ([`RandomItems::groups`]). A slot's numbers include the group number
//! its spots carry, so a map may have more groups than slots as long as no
//! game type plays with more than [`SLOTS`] of them: groups no game type
//! shares take the same slot, and only the one written in draws. One label
//! serves every slot, so the pool costs the variant one object filter of the
//! simulation's sixteen.
//!
//! An item is created by its index in `multiplayer_object_type_list`, and a
//! created object's type is a constant of the script: the draw leaves the
//! wanted index in a number, and one subroutine per type the pool can make
//! ([`RandomItems::object_types`]) creates it.
//!
//! A variant also declares the object types it uses, as a bitset of fixed
//! width (2048 bits, one per list entry), and the simulation drops the whole
//! script of a variant that declares an entry the installed list lacks. So
//! the pool declares nothing by itself: only the types of the groups written
//! in are declared, here or by the loader, which sets their bits
//! ([`type_bits`]) in the same pass as the slots' numbers. A variant with
//! idle slots declares what it did without the pool.

use crate::script::{compare, constant, eq, obj, set, Builder, Item};
use crate::variant::{
    object, player, Action, Compare, Number, Object, Op, Player, TriggerKind, Var, Variant,
    ATTR_NORMAL,
};
use crate::Error;

/// The label a random item spot carries (a placement's `megalo label`).
pub const SPOT_LABEL: &str = "random_item";
/// Group slots in a variant: the groups one game type can play with.
pub const SLOTS: usize = 8;
/// The highest group number: a placement's spawn order is a signed byte, and
/// 0 is an idle slot's, which no spot carries.
pub const MAX_ORDER: i16 = 100;
/// Items a group can hold.
pub const ITEMS: usize = 4;
/// Bits in each of a slot's numbers (a Megalo number constant).
pub const FIELD_BITS: u32 = 16;
/// The respawn number of a group whose item never comes back.
pub const NEVER: i16 = -2;

// On a spot: object.number[0] is its state, object.object[0] its item
// (and numbers 1 and 2 the working numbers, where no global ones are left).
const STATE: u8 = 0;
const LINK: u8 = 0;
// The state: 0 draws now, a positive number counts ticks down to 0, and
const WAITING: i16 = -1; // the item went: the slot's respawn time is due;
const OUT: i16 = -3; // the item is out on the spot.

/// One item of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// Its index in `multiplayer_object_type_list`.
    pub object_type: u16,
    /// Its share of the draw: a whole number, at least 1.
    pub weight: u16,
}

/// The items one spot draws from, and how long a taken one stays away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The slot it fills, 0..[`SLOTS`].
    pub slot: usize,
    /// Its number, 1..=[`MAX_ORDER`]: its spots' spawn order.
    pub order: i16,
    /// One to [`ITEMS`] items.
    pub items: Vec<Entry>,
    /// Ticks before a taken item is replaced; `None` never replaces it.
    pub respawn_ticks: Option<i16>,
}

/// A slot's numbers as the script holds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Slot {
    /// The spawn order of the group's spots; 0 in an idle slot. The script
    /// names it twice (the respawn time, and the draw).
    pub order: [i16; 2],
    /// Ticks before a taken item is replaced, or [`NEVER`].
    pub respawn: i16,
    /// The sum of the weights; 0 leaves the slot idle. The script names it
    /// twice (the check that the slot is filled, and the draw's cap).
    pub total: [i16; 2],
    /// The running sum of the weights after each item but the last; an item
    /// is drawn when the number is below its sum and not below the one
    /// before. Past the group's last item they are the total, which no draw
    /// reaches.
    pub thresholds: [i16; ITEMS - 1],
    /// Each item's object type; past the group's last item, the last one's.
    pub types: [i16; ITEMS],
}

impl Group {
    /// The slot's numbers for this group.
    pub fn numbers(&self) -> Result<Slot, Error> {
        let bad = |what: String| Err(Error::Unsupported(what));
        if self.items.is_empty() || self.items.len() > ITEMS {
            return bad(format!(
                "a random item group of {} item(s); a slot holds 1 to {ITEMS}",
                self.items.len()
            ));
        }
        let total: u32 = self.items.iter().map(|e| u32::from(e.weight)).sum();
        if self.items.iter().any(|e| e.weight == 0) || total > i16::MAX as u32 {
            return bad(format!(
                "random item weights must be 1 or more and sum to at most {} (they sum to {total})",
                i16::MAX
            ));
        }
        if let Some(e) = self.items.iter().find(|e| e.object_type > i16::MAX as u16) {
            return bad(format!(
                "object type {} is past a number's range",
                e.object_type
            ));
        }
        if self.order < 1 || self.order > MAX_ORDER {
            return bad(format!(
                "random item group number {}; a spot's spawn order is 1 to {MAX_ORDER}",
                self.order
            ));
        }
        let respawn = match self.respawn_ticks {
            None => NEVER,
            Some(t) if t >= 1 => t,
            Some(t) => return bad(format!("a respawn time of {t} tick(s); use None for never")),
        };
        let total = total as i16;
        let mut slot = Slot {
            order: [self.order; 2],
            respawn,
            total: [total; 2],
            thresholds: [total; ITEMS - 1],
            types: [self.items[self.items.len() - 1].object_type as i16; ITEMS],
        };
        let mut sum = 0i16;
        for (i, e) in self.items.iter().enumerate() {
            sum += e.weight as i16;
            if i < ITEMS - 1 {
                slot.thresholds[i] = sum;
            }
            slot.types[i] = e.object_type as i16;
        }
        Ok(slot)
    }
}

/// The pool a variant carries, and the groups written into it.
#[derive(Debug, Clone)]
pub struct RandomItems {
    /// Every object type a slot may name: the script can create these and no
    /// others. Only those the groups written in name are declared.
    pub object_types: Vec<u16>,
    /// How far from its spot an item may lie and still be the spot's, in
    /// feet (ten to a world unit; Get Distance measures origin to origin).
    pub reach_feet: i16,
    /// How near a player's biped an item that left its spot counts as that
    /// player's, in feet: it is then not deleted when the spot draws again.
    pub held_feet: i16,
    /// The groups filled in here; the other slots stay idle, for the loader
    /// to fill.
    pub groups: Vec<Group>,
}

/// Where a slot's numbers sit in the stream: the bit each 16-bit field
/// starts at, in [`Slot`]'s shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotLayout {
    pub order: [usize; 2],
    pub respawn: usize,
    pub total: [usize; 2],
    pub thresholds: [usize; ITEMS - 1],
    pub types: [usize; ITEMS],
}

impl RandomItems {
    fn slots(&self) -> Result<[Slot; SLOTS], Error> {
        let mut slots = [Slot::default(); SLOTS];
        let mut filled = [false; SLOTS];
        for g in &self.groups {
            if g.slot >= SLOTS || filled[g.slot] {
                return Err(Error::Unsupported(format!(
                    "random item slot {} is past the pool's {SLOTS} or filled twice",
                    g.slot
                )));
            }
            if self.groups.iter().filter(|o| o.order == g.order).count() > 1 {
                return Err(Error::Unsupported(format!(
                    "random item group number {} is used twice",
                    g.order
                )));
            }
            if let Some(e) = g
                .items
                .iter()
                .find(|e| !self.object_types.contains(&e.object_type))
            {
                return Err(Error::Unsupported(format!(
                    "random item slot {} names object type {}, which the pool cannot create",
                    g.slot, e.object_type
                )));
            }
            slots[g.slot] = g.numbers()?;
            filled[g.slot] = true;
        }
        Ok(slots)
    }
}

impl Variant {
    /// This variant with the random item pool added: a label, two global
    /// objects, a global player and two global numbers past the ones it
    /// declares (two of each spot's own numbers where it has no global ones
    /// left), the triggers, and the
    /// object types of the groups `r` fills in (none for an idle pool).
    pub fn with_random_items(self, r: &RandomItems) -> Result<Variant, Error> {
        let slots = r.slots()?;
        let mut v = with_slots(self, r, &slots)?;
        let mut declared = false;
        for e in r.groups.iter().flat_map(|g| &g.items) {
            if !v.object_types.contains(&e.object_type) {
                v.object_types.push(e.object_type);
                declared = true;
            }
        }
        if declared {
            // A bitset in the stream, which reads back in order.
            v.object_types.sort_unstable();
        }
        Ok(v)
    }
}

fn with_slots(v: Variant, r: &RandomItems, slots: &[Slot; SLOTS]) -> Result<Variant, Error> {
    let mut b = Builder::new(v);
    let spots = b.label(SPOT_LABEL);
    let vars = &mut b.v.vars;
    let (g_number, g_object, g_player) = (
        vars.global_numbers,
        vars.global_objects,
        vars.global_players,
    );
    if g_object + 2 > 16 || g_player + 1 > 8 {
        return Err(Error::Unsupported(
            "too few global variables left for random items".into(),
        ));
    }
    vars.global_objects += 2;
    vars.global_players += 1;
    vars.object_objects = vars.object_objects.max(LINK + 1);
    let spot = object::global(g_object);
    let fresh = object::global(g_object + 1);
    // Two working numbers: global ones, or, in a variant that has none to
    // spare (Warfare uses all twelve), two more of the spot's own.
    let (scratch, want_number) = if g_number + 2 <= 12 {
        vars.global_numbers += 2;
        vars.object_numbers = vars.object_numbers.max(STATE + 1);
        (
            Number::GlobalNumber(g_number),
            Number::GlobalNumber(g_number + 1),
        )
    } else {
        vars.object_numbers = vars.object_numbers.max(STATE + 3);
        let own = |index| Number::ObjectNumber {
            object: spot,
            index,
        };
        (own(STATE + 1), own(STATE + 2))
    };
    let want = Var::Number(want_number.clone());
    let carrier = Player(player::global(g_player));
    let state = Var::Number(Number::ObjectNumber {
        object: spot,
        index: STATE,
    });
    let item = Object::ObjectObject {
        object: spot,
        index: LINK,
    };
    let order = Var::Number(Number::SpawnSequence(spot));
    let none = obj(object::NONE);

    // The item is out and the spot no longer holds it: it was taken (a
    // powerup is used up, and the spot's reference to it then reads none).
    let lost = b.sub(
        TriggerKind::Do,
        vec![
            eq(state.clone(), constant(OUT)),
            eq(Var::Object(item), none.clone()),
            set(state.clone(), constant(WAITING)),
        ],
    );
    // Or it is carried, or was knocked or slid, away from the spot. The
    // spot keeps it until the next draw, which deletes one left lying.
    let strayed = b.sub(
        TriggerKind::Do,
        vec![
            eq(state.clone(), constant(OUT)),
            compare(Var::Object(item), none.clone(), Compare::NotEqual),
            Item::Do(Action::GetDistance {
                a: item,
                b: Object::Ref(spot),
                out: scratch.clone(),
            }),
            compare(
                Var::Number(scratch.clone()),
                constant(r.reach_feet),
                Compare::Greater,
            ),
            set(state.clone(), constant(WAITING)),
        ],
    );
    let tick_down = b.sub(
        TriggerKind::Do,
        vec![
            compare(state.clone(), constant(0), Compare::Greater),
            Item::Do(Action::ModifyVariable {
                a: state.clone(),
                b: constant(1),
                op: Op::Subtract,
            }),
        ],
    );

    // About to draw again with the earlier item still in the world. A
    // player near it may have it (in hand, or on the back): `scratch` is
    // set for one.
    let biped = Object::PlayerBiped(player::CURRENT);
    let near = b.sub(
        TriggerKind::EachPlayer,
        vec![
            compare(Var::Object(biped), none.clone(), Compare::NotEqual),
            Item::Do(Action::GetDistance {
                a: biped,
                b: item,
                out: want_number.clone(),
            }),
            compare(want.clone(), constant(r.held_feet), Compare::Less),
            set(Var::Number(scratch.clone()), constant(1)),
        ],
    );
    // Nobody carries it and nobody is near it: it lies where it slid or
    // was dropped, and goes before the next one is made.
    let clear = b.sub(
        TriggerKind::Do,
        vec![
            eq(state.clone(), constant(0)),
            compare(Var::Object(item), none.clone(), Compare::NotEqual),
            Item::Do(Action::GetCarrier {
                object: item,
                out: carrier,
            }),
            eq(Var::Player(carrier), Var::Player(Player(player::NONE))),
            set(Var::Number(scratch.clone()), constant(0)),
            Item::Do(Action::CallTrigger(near)),
            eq(Var::Number(scratch.clone()), constant(0)),
            Item::Do(Action::DeleteObject(item)),
        ],
    );
    // Deleted or not, the spot lets go of it.
    let forget = b.sub(
        TriggerKind::Do,
        vec![
            eq(state.clone(), constant(0)),
            compare(Var::Object(item), none.clone(), Compare::NotEqual),
            set(Var::Object(item), none.clone()),
        ],
    );

    let mut each = vec![
        set(obj(spot), obj(object::CURRENT)),
        // The host's random numbers come from one generator whose seed may
        // repeat from launch to launch (see warfare.rs), so each spot draws
        // a number every tick and throws it away: what it draws later
        // depends on how long the match has run. The draws at the first
        // tick are still the generator's first.
        Item::Do(Action::RandomNumber {
            cap: Number::Constant(1000),
            out: scratch.clone(),
        }),
        Item::Do(Action::CallTrigger(lost)),
        Item::Do(Action::CallTrigger(strayed)),
        Item::Do(Action::CallTrigger(tick_down)),
        Item::Do(Action::CallTrigger(clear)),
        Item::Do(Action::CallTrigger(forget)),
        // After `near`, which measures into it.
        set(want.clone(), constant(-1)),
    ];
    for s in slots.iter() {
        // The slot's respawn time, once its item has gone.
        let wait = b.sub(
            TriggerKind::Do,
            vec![
                eq(order.clone(), constant(s.order[0])),
                eq(state.clone(), constant(WAITING)),
                set(state.clone(), constant(s.respawn)),
            ],
        );
        // The draw. A trigger stops at its first failed condition, so each
        // threshold the number reaches moves the choice on to the next item.
        let mut draw = vec![
            eq(order.clone(), constant(s.order[1])),
            eq(state.clone(), constant(0)),
            set(Var::Number(scratch.clone()), constant(s.total[0])),
            compare(Var::Number(scratch.clone()), constant(0), Compare::Greater),
            Item::Do(Action::RandomNumber {
                cap: Number::Constant(s.total[1]),
                out: scratch.clone(),
            }),
            set(want.clone(), constant(s.types[0])),
        ];
        for i in 1..ITEMS {
            draw.push(compare(
                Var::Number(scratch.clone()),
                constant(s.thresholds[i - 1]),
                Compare::GreaterOrEqual,
            ));
            draw.push(set(want.clone(), constant(s.types[i])));
        }
        let draw = b.sub(TriggerKind::Do, draw);
        each.push(Item::Do(Action::CallTrigger(wait)));
        each.push(Item::Do(Action::CallTrigger(draw)));
    }
    for &t in &r.object_types {
        // Left to the simulation's garbage collection, as a placed pickup
        // that was dropped is, and to anyone to pick up.
        let make = b.sub(
            TriggerKind::Do,
            vec![
                eq(want.clone(), constant(t as i16)),
                Item::Do(Action::CreateObject {
                    object_type: Some(t),
                    out: Object::Ref(fresh),
                    at: Object::Ref(spot),
                    label: None,
                    flags: 0,
                    offset: [0, 0, 0],
                    name: None,
                }),
                set(Var::Object(item), obj(fresh)),
                set(state.clone(), constant(OUT)),
            ],
        );
        each.push(Item::Do(Action::CallTrigger(make)));
    }
    b.trigger(TriggerKind::EachObjectWithLabel(spots), ATTR_NORMAL, each);
    Ok(b.v)
}

/// Where each slot's numbers sit in the stream `base.with_random_items(r)`
/// writes, whatever groups `r` fills in: found by writing the stream with one
/// field's bits all set and taking the bits that differ.
pub fn layout(base: &Variant, r: &RandomItems) -> Result<Vec<SlotLayout>, Error> {
    let stream = |slots: &[Slot; SLOTS]| -> Result<Vec<u8>, Error> {
        with_slots(base.clone(), r, slots)?.write()
    };
    let idle = [Slot::default(); SLOTS];
    let zero = stream(&idle)?;
    let find = |mark: &dyn Fn(&mut Slot), j: usize| -> Result<usize, Error> {
        let mut slots = idle;
        mark(&mut slots[j]);
        let marked = stream(&slots)?;
        let bits: Vec<usize> = if marked.len() == zero.len() {
            (0..zero.len() * 8)
                .filter(|&i| ((zero[i / 8] ^ marked[i / 8]) >> (7 - i % 8)) & 1 == 1)
                .collect()
        } else {
            Vec::new()
        };
        if bits.len() != FIELD_BITS as usize || bits.windows(2).any(|w| w[1] != w[0] + 1) {
            return Err(Error::Unsupported(
                "a random item number is not one 16-bit field of the stream".into(),
            ));
        }
        Ok(bits[0])
    };
    let mut out = Vec::with_capacity(SLOTS);
    for j in 0..SLOTS {
        let mut l = SlotLayout {
            order: [0; 2],
            respawn: find(&|s| s.respawn = -1, j)?,
            total: [0; 2],
            thresholds: [0; ITEMS - 1],
            types: [0; ITEMS],
        };
        for i in 0..2 {
            l.order[i] = find(&|s| s.order[i] = -1, j)?;
            l.total[i] = find(&|s| s.total[i] = -1, j)?;
        }
        for i in 0..ITEMS - 1 {
            l.thresholds[i] = find(&|s| s.thresholds[i] = -1, j)?;
        }
        for i in 0..ITEMS {
            l.types[i] = find(&|s| s.types[i] = -1, j)?;
        }
        out.push(l);
    }
    Ok(out)
}

impl SlotLayout {
    /// The bit every field starts at.
    pub fn fields(&self) -> impl Iterator<Item = usize> + '_ {
        (self.order.iter())
            .chain([&self.respawn])
            .chain(&self.total)
            .chain(&self.thresholds)
            .chain(&self.types)
            .copied()
    }
}

/// The bits of the stream the slots' fields lie in: from the first field's
/// first bit to past the last one's last.
pub fn extent(slots: &[SlotLayout]) -> (usize, usize) {
    let fields = || slots.iter().flat_map(|s| s.fields());
    (
        fields().min().unwrap_or(0),
        fields().max().map_or(0, |b| b + FIELD_BITS as usize),
    )
}

/// The bit that declares each of the pool's object types in the stream
/// `base.with_random_items(r)` writes, in [`RandomItems::object_types`]'s
/// order: 0 leaves the type undeclared, 1 declares it. Found as the slots'
/// fields are.
pub fn type_bits(base: &Variant, r: &RandomItems) -> Result<Vec<usize>, Error> {
    let idle = with_slots(base.clone(), r, &[Slot::default(); SLOTS])?;
    let zero = idle.write()?;
    let mut out = Vec::with_capacity(r.object_types.len());
    for &t in &r.object_types {
        if idle.object_types.contains(&t) {
            return Err(Error::Unsupported(format!(
                "the variant itself declares object type {t}; the pool cannot share it"
            )));
        }
        let mut v = idle.clone();
        v.object_types.push(t);
        let marked = v.write()?;
        let bits: Vec<usize> = if marked.len() == zero.len() {
            (0..zero.len() * 8)
                .filter(|&i| ((zero[i / 8] ^ marked[i / 8]) >> (7 - i % 8)) & 1 == 1)
                .collect()
        } else {
            Vec::new()
        };
        if bits.len() != 1 {
            return Err(Error::Unsupported(format!(
                "declaring object type {t} is not one bit of the stream"
            )));
        }
        out.push(bits[0]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctf::Ctf;
    use crate::powerups::HealthPacks;
    use crate::variant::tests::check_ranges;
    use crate::variant::{ConditionKind, Trigger};

    const SHIELD: u16 = 21;
    const CAMO: u16 = 22;

    fn pool(groups: Vec<Group>) -> RandomItems {
        RandomItems {
            object_types: (0..18).chain([SHIELD, CAMO]).collect(),
            reach_feet: 10,
            held_feet: 10,
            groups,
        }
    }

    fn group(slot: usize, weights: &[(u16, u16)]) -> Group {
        Group {
            slot,
            order: slot as i16 + 1,
            items: weights
                .iter()
                .map(|&(object_type, weight)| Entry {
                    object_type,
                    weight,
                })
                .collect(),
            respawn_ticks: Some(1800),
        }
    }

    /// The type a slot's numbers give each number the draw can return, as
    /// the script walks them.
    fn drawn(s: &Slot) -> Vec<i16> {
        (0..s.total[1])
            .map(|n| {
                let mut want = s.types[0];
                for i in 1..ITEMS {
                    if n < s.thresholds[i - 1] {
                        break;
                    }
                    want = s.types[i];
                }
                want
            })
            .collect()
    }

    #[test]
    fn slayer_with_the_pool_reads_back_exactly() {
        let r = pool(vec![group(0, &[(CAMO, 1), (SHIELD, 1)])]);
        let v = Variant::slayer(25).with_random_items(&r).unwrap();
        check_ranges(&v);
        let bytes = v.write().unwrap();
        assert_eq!(Variant::read(&bytes).unwrap(), v);
        Variant::validate(&bytes).unwrap();
        assert_eq!(v.strings, vec![SPOT_LABEL.to_string()]);
        assert_eq!(v.filters.len(), 1, "one label serves every slot");
        assert_eq!(v.object_types, vec![SHIELD, CAMO], "only the group's types");
        let idle = Variant::slayer(25)
            .with_random_items(&pool(vec![]))
            .unwrap();
        assert!(
            idle.object_types.is_empty(),
            "an idle pool declares nothing"
        );
    }

    #[test]
    fn ctf_keeps_its_own_variables_and_labels_beside_health_packs() {
        let ctf = Variant::ctf(Ctf {
            flag_type: 18,
            blue_flag_type: Some(20),
            score_to_win: 3,
            reset_ticks: 900,
            assault: None,
            debug: false,
        });
        let packs = HealthPacks {
            object_type: 19,
            respawn_ticks: 900,
            reach_feet: 8,
        };
        let with_packs = ctf.clone().with_health_packs(packs).unwrap();
        let v = with_packs.clone().with_random_items(&pool(vec![])).unwrap();
        check_ranges(&v);
        assert_eq!(
            &v.strings[..with_packs.strings.len()],
            &with_packs.strings[..]
        );
        assert_eq!(v.vars.global_numbers, with_packs.vars.global_numbers + 2);
        assert_eq!(v.vars.global_objects, with_packs.vars.global_objects + 2);
        assert_eq!(v.vars.global_players, with_packs.vars.global_players + 1);
        assert_eq!(v.filters.len(), with_packs.filters.len() + 1);
        assert_eq!(v.object_types, with_packs.object_types);
        let bytes = v.write().unwrap();
        // The declared types read back in order (the stream holds a bitset).
        let mut read_back = v.clone();
        read_back.object_types.sort_unstable();
        assert_eq!(Variant::read(&bytes).unwrap(), read_back);
        Variant::validate(&bytes).unwrap();
    }

    #[test]
    fn even_weights_split_the_range_in_half() {
        // Blood Gulch's shield-invisibility: camouflage 50, over shield 50.
        let s = group(0, &[(CAMO, 1), (SHIELD, 1)]).numbers().unwrap();
        assert_eq!(s.total, [2, 2]);
        assert_eq!(drawn(&s), vec![CAMO as i16, SHIELD as i16]);
    }

    #[test]
    fn uneven_weights_cover_the_whole_range_in_their_ratio() {
        // Coagulation's powerups: overshield 90, active camouflage 70.
        let s = group(3, &[(SHIELD, 9), (CAMO, 7)]).numbers().unwrap();
        assert_eq!(s.total, [16, 16]);
        assert_eq!(s.thresholds, [9, 16, 16]);
        let picks = drawn(&s);
        assert_eq!(picks.len(), 16);
        assert_eq!(picks.iter().filter(|&&t| t == SHIELD as i16).count(), 9);
        assert_eq!(picks.iter().filter(|&&t| t == CAMO as i16).count(), 7);
    }

    #[test]
    fn a_full_slot_draws_every_item() {
        let s = group(0, &[(0, 1), (1, 2), (2, 3), (3, 4)])
            .numbers()
            .unwrap();
        let picks = drawn(&s);
        for (t, n) in [(0, 1), (1, 2), (2, 3), (3, 4)] {
            assert_eq!(picks.iter().filter(|&&p| p == t).count(), n);
        }
    }

    #[test]
    fn a_group_that_never_comes_back_and_the_bad_ones() {
        let mut g = group(0, &[(CAMO, 1)]);
        g.respawn_ticks = None;
        assert_eq!(g.numbers().unwrap().respawn, NEVER);
        g.respawn_ticks = Some(0);
        assert!(g.numbers().is_err());
        assert!(group(0, &[]).numbers().is_err());
        assert!(group(0, &[(0, 1); ITEMS + 1]).numbers().is_err());
        assert!(group(0, &[(0, 0), (1, 1)]).numbers().is_err());
        assert!(group(0, &[(0, 30000), (1, 30000)]).numbers().is_err());
        let slayer = || Variant::slayer(25);
        // A type the pool cannot create, a slot past the pool, a slot twice.
        let no_type = pool(vec![group(0, &[(19, 1)])]);
        assert!(slayer().with_random_items(&no_type).is_err());
        let past = pool(vec![group(SLOTS, &[(0, 1)])]);
        assert!(slayer().with_random_items(&past).is_err());
        let twice = pool(vec![group(1, &[(0, 1)]), group(1, &[(1, 1)])]);
        assert!(slayer().with_random_items(&twice).is_err());
        // A group number twice, and one no spawn order can be.
        let mut same = group(2, &[(1, 1)]);
        same.order = 2;
        let same = pool(vec![group(1, &[(0, 1)]), same]);
        assert!(slayer().with_random_items(&same).is_err());
        for order in [0, -1, MAX_ORDER + 1] {
            let mut g = group(0, &[(0, 1)]);
            g.order = order;
            assert!(g.numbers().is_err(), "{order}");
        }
    }

    #[test]
    fn the_layout_names_the_bits_the_groups_are_written_in() {
        let base = Variant::slayer(25).with_time_limit();
        let groups = vec![
            group(0, &[(CAMO, 1), (SHIELD, 1)]),
            group(5, &[(SHIELD, 9), (CAMO, 7), (4, 3)]),
        ];
        let written = |groups: Vec<Group>| {
            let v = base.clone().with_random_items(&pool(groups)).unwrap();
            v.write().unwrap()
        };
        let idle = written(vec![]);
        let filled = written(groups.clone());
        let at = layout(&base, &pool(vec![])).unwrap();
        assert_eq!(at, layout(&base, &pool(groups.clone())).unwrap());
        assert_eq!(at.len(), SLOTS);

        // Writing each group's numbers at the layout's bits, as the loader
        // does, makes the idle stream the filled one.
        let mut patched = idle.clone();
        // The groups' types are declared by their bits.
        let bits = type_bits(&base, &pool(vec![])).unwrap();
        let types = pool(vec![]).object_types;
        for e in groups.iter().flat_map(|g| &g.items) {
            let bit = bits[types.iter().position(|&t| t == e.object_type).unwrap()];
            patched[bit / 8] |= 0x80u8 >> (bit % 8);
        }
        let mut put = |bit: usize, value: i16| {
            for k in 0..FIELD_BITS as usize {
                let (byte, mask) = ((bit + k) / 8, 0x80u8 >> ((bit + k) % 8));
                if ((value as u16) >> (FIELD_BITS as usize - 1 - k)) & 1 == 1 {
                    patched[byte] |= mask;
                } else {
                    patched[byte] &= !mask;
                }
            }
        };
        for g in &groups {
            let (s, l) = (g.numbers().unwrap(), &at[g.slot]);
            put(l.respawn, s.respawn);
            for i in 0..2 {
                put(l.order[i], s.order[i]);
                put(l.total[i], s.total[i]);
            }
            for i in 0..ITEMS - 1 {
                put(l.thresholds[i], s.thresholds[i]);
            }
            for i in 0..ITEMS {
                put(l.types[i], s.types[i]);
            }
        }
        assert_ne!(idle, filled);
        assert_eq!(patched, filled);
    }

    // The emitted triggers run against a small world: what the script reads
    // (a spot's spawn order, distances, carriers, whether an object still
    // exists) and what it does (create, delete, draw).
    #[derive(Default, Clone)]
    struct Thing {
        exists: bool,
        at: i16,
        order: i16,
        object_type: Option<u16>,
        carrier: u8,
        numbers: [i16; 8],
        objects: [usize; 4],
    }

    #[derive(Default)]
    struct World {
        // Handle 0 is no object.
        things: Vec<Thing>,
        // Each player's biped, as a handle.
        bipeds: Vec<usize>,
        numbers: [i16; 12],
        objects: [usize; 16],
        players: [u8; 8],
        current_object: usize,
        current_player: u8,
        // The numbers Random Number returns, in turn; then 0.
        draws: std::collections::VecDeque<i16>,
        caps: Vec<i16>,
        deleted: Vec<usize>,
    }

    impl World {
        fn add(&mut self, t: Thing) -> usize {
            if self.things.is_empty() {
                self.things.push(Thing::default());
            }
            self.things.push(Thing { exists: true, ..t });
            self.things.len() - 1
        }

        fn handle(&self, r: u8) -> usize {
            let h = match r {
                object::NONE => 0,
                object::CURRENT => self.current_object,
                g => self.objects[(g - object::global(0)) as usize],
            };
            // A reference to an object that is gone reads none.
            if self.things[h].exists {
                h
            } else {
                0
            }
        }

        fn player(&self, r: u8) -> u8 {
            match r {
                player::NONE => 0,
                player::CURRENT => self.current_player,
                g => self.players[(g - player::global(0)) as usize],
            }
        }

        fn object(&self, o: &Object) -> usize {
            let h = match *o {
                Object::Ref(r) => self.handle(r),
                Object::ObjectObject { object, index } => {
                    self.things[self.handle(object)].objects[index as usize]
                }
                Object::PlayerBiped(p) => match self.player(p) {
                    0 => 0,
                    n => self.bipeds[n as usize - 1],
                },
                Object::PlayerObject { .. } => unimplemented!(),
            };
            if self.things[h].exists {
                h
            } else {
                0
            }
        }

        fn number(&self, n: &Number) -> i16 {
            match *n {
                Number::Constant(c) => c,
                Number::GlobalNumber(i) => self.numbers[i as usize],
                Number::ObjectNumber { object, index } => {
                    self.things[self.handle(object)].numbers[index as usize]
                }
                Number::SpawnSequence(o) => self.things[self.handle(o)].order,
                _ => unimplemented!(),
            }
        }

        fn put(&mut self, n: &Number, value: i16) {
            match *n {
                Number::GlobalNumber(i) => self.numbers[i as usize] = value,
                Number::ObjectNumber { object, index } => {
                    let h = self.handle(object);
                    assert_ne!(h, 0, "a number written on no object");
                    self.things[h].numbers[index as usize] = value;
                }
                _ => unimplemented!(),
            }
        }

        fn holds(&self, c: &ConditionKind) -> bool {
            let ConditionKind::Compare { a, b, op } = c else {
                unimplemented!()
            };
            let (a, b) = match (a, b) {
                (Var::Number(a), Var::Number(b)) => (self.number(a) as i64, self.number(b) as i64),
                (Var::Object(a), Var::Object(b)) => (self.object(a) as i64, self.object(b) as i64),
                (Var::Player(a), Var::Player(b)) => {
                    (self.player(a.0) as i64, self.player(b.0) as i64)
                }
                _ => unimplemented!(),
            };
            match op {
                Compare::Less => a < b,
                Compare::Greater => a > b,
                Compare::Equal => a == b,
                Compare::LessOrEqual => a <= b,
                Compare::GreaterOrEqual => a >= b,
                Compare::NotEqual => a != b,
            }
        }

        fn act(&mut self, v: &Variant, a: &Action) {
            match a {
                Action::ModifyVariable { a, b, op } => match (a, b) {
                    (Var::Number(a), Var::Number(b)) => {
                        let value = match op {
                            Op::Set => self.number(b),
                            Op::Subtract => self.number(a) - self.number(b),
                            Op::Add => self.number(a) + self.number(b),
                        };
                        self.put(a, value);
                    }
                    (Var::Object(a), Var::Object(b)) => {
                        let value = self.object(b);
                        match *a {
                            Object::Ref(r) => {
                                self.objects[(r - object::global(0)) as usize] = value
                            }
                            Object::ObjectObject { object, index } => {
                                let h = self.handle(object);
                                self.things[h].objects[index as usize] = value;
                            }
                            _ => unimplemented!(),
                        }
                    }
                    _ => unimplemented!(),
                },
                Action::CallTrigger(t) => self.run(v, *t as usize),
                Action::GetDistance { a, b, out } => {
                    let (a, b) = (self.object(a), self.object(b));
                    assert!(a != 0 && b != 0, "a distance to no object");
                    let d = (self.things[a].at - self.things[b].at).abs();
                    self.put(out, d);
                }
                Action::GetCarrier { object, out } => {
                    let h = self.object(object);
                    self.players[(out.0 - player::global(0)) as usize] = self.things[h].carrier;
                }
                Action::RandomNumber { cap, out } => {
                    let cap = self.number(cap);
                    self.caps.push(cap);
                    let n = self.draws.pop_front().unwrap_or(0);
                    assert!(n < cap.max(1));
                    self.put(out, n);
                }
                Action::CreateObject {
                    object_type,
                    out,
                    at,
                    ..
                } => {
                    let at = self.things[self.object(at)].at;
                    let h = self.add(Thing {
                        at,
                        object_type: *object_type,
                        ..Thing::default()
                    });
                    let Object::Ref(r) = *out else {
                        unimplemented!()
                    };
                    self.objects[(r - object::global(0)) as usize] = h;
                }
                Action::DeleteObject(o) => {
                    let h = self.object(o);
                    assert_ne!(h, 0, "no object to delete");
                    self.things[h].exists = false;
                    self.deleted.push(h);
                }
                _ => unimplemented!(),
            }
        }

        /// One pass of a trigger's conditions and actions: it stops at the
        /// first condition that fails.
        fn pass(&mut self, v: &Variant, t: &Trigger) {
            let conditions = &v.conditions
                [t.first_condition as usize..(t.first_condition + t.condition_count) as usize];
            for i in 0..=t.action_count {
                if conditions
                    .iter()
                    .any(|c| c.action_offset == i && self.holds(&c.kind) == c.negate)
                {
                    return;
                }
                if i < t.action_count {
                    self.act(v, &v.actions[(t.first_action + i) as usize].clone());
                }
            }
        }

        fn run(&mut self, v: &Variant, index: usize) {
            let t = v.triggers[index].clone();
            match t.kind {
                TriggerKind::Do => self.pass(v, &t),
                TriggerKind::EachPlayer => {
                    let was = self.current_player;
                    for p in 1..=self.bipeds.len() as u8 {
                        self.current_player = p;
                        self.pass(v, &t);
                    }
                    self.current_player = was;
                }
                TriggerKind::EachObjectWithLabel(_) => {
                    // The pool's label: every spot.
                    for h in 1..self.things.len() {
                        if self.things[h].exists && self.things[h].order > 0 {
                            self.current_object = h;
                            self.pass(v, &t);
                        }
                    }
                }
                TriggerKind::EachTeam => unimplemented!(),
            }
        }

        /// One tick of the pool's own triggers (those past `base`'s).
        fn tick(&mut self, v: &Variant, base: usize) {
            for i in base..v.triggers.len() {
                if v.triggers[i].attribute == ATTR_NORMAL {
                    self.run(v, i);
                }
            }
        }

        /// The item a spot holds, if it still exists.
        fn item(&self, spot: usize) -> usize {
            let h = self.things[spot].objects[LINK as usize];
            if self.things[h].exists {
                h
            } else {
                0
            }
        }

        fn items(&self) -> Vec<usize> {
            (1..self.things.len())
                .filter(|&h| self.things[h].exists && self.things[h].object_type.is_some())
                .collect()
        }
    }

    const RESPAWN: i16 = 5;

    /// Slayer with one group in slot 3 whose spots carry spawn order 7, a
    /// spot of it at 0, and one player far away.
    fn machine() -> (Variant, usize, World, usize) {
        machine_on(Variant::slayer(25))
    }

    fn warfare() -> Variant {
        Variant::warfare(crate::warfare::Warfare {
            score_to_win: 500,
            tick_rate: 60,
            minimum_players: 2,
            warmup_seconds: 20,
            insertion_seconds: 30,
            capture_seconds: 10,
            covenant_capture_seconds: 20,
            allow_mounted_capture: true,
            match_minutes: 20,
            covenant_hold_seconds: 60,
        })
        .unwrap()
    }

    fn machine_on(base: Variant) -> (Variant, usize, World, usize) {
        let first = base.triggers.len();
        let mut g = group(3, &[(CAMO, 1), (SHIELD, 3)]);
        g.order = 7;
        g.respawn_ticks = Some(RESPAWN);
        let v = base.with_random_items(&pool(vec![g])).unwrap();
        let mut w = World::default();
        let spot = w.add(Thing {
            order: 7,
            ..Thing::default()
        });
        let biped = w.add(Thing {
            at: 5000,
            ..Thing::default()
        });
        w.bipeds.push(biped);
        (v, first, w, spot)
    }

    #[test]
    fn a_variant_with_no_global_number_to_spare_uses_the_spots_own() {
        let base = warfare();
        assert_eq!(base.vars.global_numbers, 12);
        let v = base.clone().with_random_items(&pool(vec![])).unwrap();
        check_ranges(&v);
        assert_eq!(v.vars.global_numbers, 12);
        assert_eq!(v.vars.object_numbers, base.vars.object_numbers.max(3));
        Variant::validate(&v.write().unwrap()).unwrap();
        the_machine_draws_waits_and_draws_again(machine_on(base));
    }

    #[test]
    fn the_triggers_draw_wait_and_draw_again() {
        the_machine_draws_waits_and_draws_again(machine());
    }

    #[test]
    fn two_powerups_in_one_group_draw_independently_on_spawn_and_respawn() {
        // Coagulation's 70/90 group. Exhaust the draw range on the first
        // spot, then cross the threshold on respawn while the second spot
        // stays occupied. A short countdown keeps the interpreter test fast.
        let base = Variant::slayer(25);
        let first = base.triggers.len();
        let mut g = group(0, &[(CAMO, 7), (SHIELD, 9)]);
        g.respawn_ticks = Some(1);
        let v = base.with_random_items(&pool(vec![g])).unwrap();
        for roll in 0..16 {
            let mut w = World::default();
            let a = w.add(Thing {
                order: 1,
                ..Thing::default()
            });
            let b = w.add(Thing {
                order: 1,
                at: 100,
                ..Thing::default()
            });
            w.draws.extend([0, roll, 0, 15 - roll]);
            w.tick(&v, first);
            assert_eq!(w.caps, [1000, 16, 1000, 16]);
            let taken = w.item(a);
            let other = w.item(b);
            let expected = |n| Some(if n < 7 { CAMO } else { SHIELD });
            assert_eq!(w.things[taken].object_type, expected(roll));
            assert_eq!(w.things[other].object_type, expected(15 - roll));
            w.things[taken].exists = false;
            w.tick(&v, first);
            assert_eq!(w.item(a), 0);
            let next = if roll < 7 { 7 } else { 6 };
            w.draws.extend([0, next, 0]);
            w.tick(&v, first);
            assert_eq!(w.things[w.item(a)].object_type, expected(next));
            assert_eq!(w.item(b), other);
            assert_eq!(w.items().len(), 2);
        }
    }

    fn the_machine_draws_waits_and_draws_again(m: (Variant, usize, World, usize)) {
        let (v, first, mut w, spot) = m;
        // The first tick: the throwaway number, then the spot's draw; 0 is
        // the first item's share.
        w.draws.extend([999, 0]);
        w.tick(&v, first);
        assert_eq!(w.caps, vec![1000, 4], "the draw is below the total weight");
        let item = w.item(spot);
        assert_eq!(w.things[item].object_type, Some(CAMO));
        assert_eq!(w.things[spot].numbers[STATE as usize], OUT);
        // Out on the spot, nothing more is drawn for it.
        for _ in 0..10 {
            w.tick(&v, first);
        }
        assert_eq!(w.items(), vec![item]);
        // Taken (a powerup is used up): the respawn time, then a new draw;
        // 1, 2 and 3 are the second item's share.
        w.things[item].exists = false;
        w.tick(&v, first);
        assert_eq!(w.things[spot].numbers[STATE as usize], RESPAWN);
        for left in (1..RESPAWN).rev() {
            w.tick(&v, first);
            assert_eq!(w.things[spot].numbers[STATE as usize], left);
            assert!(w.items().is_empty());
        }
        w.draws.extend([0, 1]);
        w.tick(&v, first);
        let again = w.item(spot);
        assert_eq!(w.things[again].object_type, Some(SHIELD));
        assert_eq!(w.things[spot].numbers[STATE as usize], OUT);
        assert!(w.deleted.is_empty());
    }

    #[test]
    fn a_spot_of_a_group_no_slot_holds_stays_empty() {
        let (v, first, mut w, _) = machine();
        // Another group's spot, and one whose order is an idle slot's 0 + 1.
        let other = w.add(Thing {
            order: 8,
            at: 40,
            ..Thing::default()
        });
        let low = w.add(Thing {
            order: 1,
            at: 80,
            ..Thing::default()
        });
        for _ in 0..20 {
            w.tick(&v, first);
        }
        assert_eq!(w.items().len(), 1, "only the filled slot's spot draws");
        assert_eq!(w.item(other), 0);
        assert_eq!(w.item(low), 0);
    }

    #[test]
    fn an_item_that_slid_away_is_deleted_before_the_next() {
        let (v, first, mut w, spot) = machine();
        w.tick(&v, first);
        let item = w.item(spot);
        // Within reach it is still the spot's.
        w.things[item].at = 10;
        w.tick(&v, first);
        assert_eq!(w.things[spot].numbers[STATE as usize], OUT);
        // Past it, the countdown starts, and it lies there meanwhile.
        w.things[item].at = 300;
        for _ in 0..RESPAWN {
            w.tick(&v, first);
            assert_eq!(w.items(), vec![item]);
        }
        w.tick(&v, first);
        assert_eq!(w.deleted, vec![item]);
        let next = w.item(spot);
        assert_ne!(next, item);
        assert_eq!(w.items(), vec![next], "one item, not two");
        assert_eq!(w.things[next].at, 0);
    }

    #[test]
    fn an_item_a_player_has_is_left_alone() {
        // In hand: Get Carrier names the player.
        let (v, first, mut w, spot) = machine();
        w.tick(&v, first);
        let held = w.item(spot);
        w.things[held].at = 5000;
        w.things[held].carrier = 1;
        for _ in 0..=RESPAWN {
            w.tick(&v, first);
        }
        assert!(w.deleted.is_empty());
        assert!(w.things[held].exists);
        let next = w.item(spot);
        assert!(next != 0 && next != held, "the spot draws again");

        // No carrier reported, but beside a player's biped (a weapon on the
        // back, or one just dropped at a player's feet).
        let (v, first, mut w, spot) = machine();
        w.tick(&v, first);
        let stowed = w.item(spot);
        w.things[stowed].at = 5000 - 9;
        for _ in 0..=RESPAWN {
            w.tick(&v, first);
        }
        assert!(w.deleted.is_empty());
        assert_eq!(w.items().len(), 2);
        // The spot has let go of it: it is not deleted at a later draw
        // either, wherever it ends up.
        w.things[stowed].at = 2000;
        let next = w.item(spot);
        w.things[next].exists = false;
        for _ in 0..=RESPAWN + 1 {
            w.tick(&v, first);
        }
        assert!(w.deleted.is_empty());
        assert!(w.things[stowed].exists);
    }

    #[test]
    fn a_group_that_never_comes_back_draws_once() {
        let base = Variant::slayer(25);
        let first = base.triggers.len();
        let mut g = group(0, &[(CAMO, 1)]);
        g.respawn_ticks = None;
        let v = base.with_random_items(&pool(vec![g])).unwrap();
        let mut w = World::default();
        let spot = w.add(Thing {
            order: 1,
            ..Thing::default()
        });
        w.tick(&v, first);
        let item = w.item(spot);
        assert_ne!(item, 0);
        w.things[item].exists = false;
        for _ in 0..50 {
            w.tick(&v, first);
        }
        assert!(w.items().is_empty());
        assert_eq!(w.things[spot].numbers[STATE as usize], NEVER);
    }
}
