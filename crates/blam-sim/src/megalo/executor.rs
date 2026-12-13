//! Executable clean-room Megalo scripting VM (`MegaloVm`) modeling CU4's
//! trigger execution modes, variable scopes, conditions, actions (including
//! MCC/HCE CU4 extensions `99..=106`), and incident emission (`docs/engine_megalo.md`).

use std::collections::HashMap;

use crate::megalo::{MegaloEntryPoint, TriggerExecutionMode};
use crate::sandbox::properties::BoundaryShapeType;

/// Comparison operator used by Megalo numeric conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MegaloCompareOp {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

impl MegaloCompareOp {
    pub const fn eval(self, lhs: i32, rhs: i32) -> bool {
        match self {
            Self::Equal => lhs == rhs,
            Self::NotEqual => lhs != rhs,
            Self::Less => lhs < rhs,
            Self::LessOrEqual => lhs <= rhs,
            Self::Greater => lhs > rhs,
            Self::GreaterOrEqual => lhs >= rhs,
        }
    }
}

/// Scoped reference to a numeric variable in Megalo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MegaloNumRef {
    Constant(i32),
    Global(usize),
    CurrentPlayer(usize),
    CurrentObject(usize),
    CurrentTeam(usize),
    CurrentPlayerScore,
    CurrentTeamScore,
}

/// Scoped reference to a countdown timer in Megalo (stored in seconds as `f32`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MegaloTimerRef {
    Global(usize),
    CurrentPlayer(usize),
    CurrentObject(usize),
    CurrentTeam(usize),
}

/// Clean-room Megalo trigger condition.
#[derive(Debug, Clone, PartialEq)]
pub enum MegaloCondition {
    CompareNumeric {
        lhs: MegaloNumRef,
        op: MegaloCompareOp,
        rhs: MegaloNumRef,
    },
    PlayerIsAlive,
    PlayerHasTeam(i8),
    ObjectHasLabel(i16),
    /// Tests whether current player's biped is inside the current object's Forge shape boundary.
    CurrentPlayerInCurrentObjectBoundary,
    TimerIsZero(MegaloTimerRef),
    Not(Box<MegaloCondition>),
}

/// Clean-room Megalo trigger action (covering core actions + MCC/HCE extensions `99..=106`).
#[derive(Debug, Clone, PartialEq)]
pub enum MegaloAction {
    SetNumeric {
        dst: MegaloNumRef,
        value: MegaloNumRef,
    },
    AddNumeric {
        dst: MegaloNumRef,
        delta: MegaloNumRef,
    },
    SubNumeric {
        dst: MegaloNumRef,
        delta: MegaloNumRef,
    },
    ModifyPlayerScore(MegaloNumRef),
    ModifyTeamScore(MegaloNumRef),
    ResetTimer {
        timer: MegaloTimerRef,
        seconds: f32,
    },
    SetTimerRate {
        timer: MegaloTimerRef,
        rate_per_sec: f32,
    },
    SpawnObject {
        tag_handle: u32,
        position: [f32; 3],
        label: i16,
    },
    DeleteCurrentObject,
    KillCurrentObject,
    SendIncident {
        incident_id: u32,
        value: MegaloNumRef,
    },
    /// Action `99`: inline trigger invocation (recursion-depth guarded).
    RunInlineTrigger(usize),
    /// Action `100`: execute HaloScript command string via the live HaloScript VM.
    ExecuteHaloScript(String),
    /// Action `104`: CU4 `player_set_spawn_vehicle` (`player + 0x3f4`) — records
    /// the player's spawn-vehicle tag and spawns the vehicle in the clean-room world.
    SpawnVehicleForCurrentPlayer {
        vehicle_tag: u32,
    },
    /// Action `105`: CU4 `team_set_spawn_vehicle` — records the team's
    /// spawn-vehicle tag and spawns the vehicle in the clean-room world.
    SpawnVehicleForCurrentTeam {
        vehicle_tag: u32,
        position: [f32; 3],
    },
    /// Action `106`: hide or unhide the current object (`object.hidden`).
    SetCurrentObjectHidden(bool),
    /// Ends the current round cleanly.
    EndRound,
}

/// Lifecycle role of a [`MegaloTrigger`] in a Megalo script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MegaloTriggerRole {
    /// Top-level host trigger evaluated every simulation tick.
    MainTick,
    /// Inline child trigger invoked only by Action `99` (`RunInlineTrigger`).
    InlineSubroutine,
    /// Named CU4 script entry point dispatched via `0x404530`.
    EntryPoint(MegaloEntryPoint),
}

/// Executable Megalo trigger matching `TriggerExecutionMode` & `MegaloEntryPoint`.
#[derive(Debug, Clone, PartialEq)]
pub struct MegaloTrigger {
    pub role: MegaloTriggerRole,
    pub mode: TriggerExecutionMode,
    /// Required label filter when `mode == TriggerExecutionMode::ForEachObjectWithLabel`.
    pub label_filter: Option<i16>,
    pub conditions: Vec<MegaloCondition>,
    pub actions: Vec<MegaloAction>,
}

/// Snapshot of one player visible to [`MegaloWorldBridge`].
#[derive(Debug, Clone, Copy)]
pub struct MegaloPlayerSnapshot {
    pub player_handle: u32,
    pub unit_handle: u32,
    pub team: i8,
    pub alive: bool,
    pub position: [f32; 3],
}

/// Snapshot of one object visible to [`MegaloWorldBridge`].
#[derive(Debug, Clone, Copy)]
pub struct MegaloObjectSnapshot {
    pub object_handle: u32,
    pub position: [f32; 3],
    pub label: i16,
    pub shape_type: BoundaryShapeType,
    pub shape_width_or_radius: f32,
    pub shape_length: f32,
    pub shape_top: f32,
    pub shape_bottom: f32,
}

impl MegaloObjectSnapshot {
    /// Tests whether `point` lies inside this object's Forge boundary shape.
    pub fn contains_point(&self, point: [f32; 3]) -> bool {
        let dx = point[0] - self.position[0];
        let dy = point[1] - self.position[1];
        let dz = point[2] - self.position[2];
        match self.shape_type {
            BoundaryShapeType::None => false,
            BoundaryShapeType::Sphere => {
                let r = self.shape_width_or_radius;
                r >= 0.0 && dx * dx + dy * dy + dz * dz <= r * r
            }
            BoundaryShapeType::Cylinder => {
                let r = self.shape_width_or_radius;
                let bottom = self.shape_bottom.abs();
                r >= 0.0 && dx * dx + dy * dy <= r * r && dz >= -bottom && dz <= self.shape_top
            }
            BoundaryShapeType::Box => {
                let hw = self.shape_width_or_radius * 0.5;
                let hl = self.shape_length * 0.5;
                let bottom = self.shape_bottom.abs();
                hw >= 0.0
                    && hl >= 0.0
                    && dx.abs() <= hw
                    && dy.abs() <= hl
                    && dz >= -bottom
                    && dz <= self.shape_top
            }
        }
    }
}

/// World callback bridge allowing [`MegaloVm`] to query and mutate live simulation state.
pub trait MegaloWorldBridge {
    fn megalo_players(&self) -> Vec<MegaloPlayerSnapshot>;
    fn megalo_objects(&self) -> Vec<MegaloObjectSnapshot>;
    fn megalo_spawn_object(&mut self, tag_handle: u32, position: [f32; 3], label: i16) -> Option<u32>;
    fn megalo_delete_object(&mut self, object_handle: u32);
    fn megalo_kill_object(&mut self, object_handle: u32);
    fn megalo_set_object_hidden(&mut self, object_handle: u32, hidden: bool);
    fn megalo_spawn_vehicle(&mut self, vehicle_tag: u32, position: [f32; 3], team: i8) -> Option<u32>;
    fn megalo_send_incident(&mut self, incident_id: u32, player_handle: Option<u32>, value: i32);
    fn megalo_exec_haloscript(&mut self, command: &str);
}

#[derive(Debug, Clone, Copy, Default)]
struct MegaloTimer {
    remaining_secs: f32,
    rate_per_sec: f32,
}

#[derive(Debug, Clone, Copy, Default)]
struct ExecContext {
    player: Option<MegaloPlayerSnapshot>,
    object: Option<MegaloObjectSnapshot>,
    team: Option<i8>,
}

/// Clean-room executable Megalo scripting VM.
#[derive(Debug, Default)]
pub struct MegaloVm {
    pub triggers: Vec<MegaloTrigger>,
    pub global_nums: [i32; 16],
    global_timers: [MegaloTimer; 8],
    pub player_nums: HashMap<u32, [i32; 8]>,
    player_timers: HashMap<u32, [MegaloTimer; 4]>,
    pub player_scores: HashMap<u32, i32>,
    /// CU4 Action `104` (`player + 0x3f4`) spawn vehicle tag handle per player.
    pub player_spawn_vehicle: HashMap<u32, u32>,
    pub object_nums: HashMap<u32, [i32; 8]>,
    object_timers: HashMap<u32, [MegaloTimer; 4]>,
    pub team_nums: HashMap<i8, [i32; 8]>,
    team_timers: HashMap<i8, [MegaloTimer; 4]>,
    pub team_scores: HashMap<i8, i32>,
    /// CU4 Action `105` spawn vehicle tag handle per team.
    pub team_spawn_vehicle: HashMap<i8, u32>,
    pub round_over: bool,
    pub incidents_emitted: usize,
}

impl MegaloVm {
    pub fn add_trigger(&mut self, trigger: MegaloTrigger) -> usize {
        let idx = self.triggers.len();
        self.triggers.push(trigger);
        idx
    }

    /// Advances all active timers by `dt` seconds and executes triggers matching `role`.
    pub fn step_role(
        &mut self,
        role: MegaloTriggerRole,
        dt: f32,
        world: &mut impl MegaloWorldBridge,
    ) {
        if self.round_over {
            return;
        }
        if role == MegaloTriggerRole::MainTick {
            self.step_timers(dt);
        }
        let trigger_indices: Vec<usize> = self
            .triggers
            .iter()
            .enumerate()
            .filter_map(|(i, t)| (t.role == role).then_some(i))
            .collect();
        for idx in trigger_indices {
            if self.round_over {
                break;
            }
            self.run_trigger_index(idx, ExecContext::default(), world, 0);
        }
    }

    /// Convenience helper running one of CU4's 7 [`MegaloEntryPoint`] hooks.
    pub fn step_entry_point(
        &mut self,
        entry_point: MegaloEntryPoint,
        dt: f32,
        world: &mut impl MegaloWorldBridge,
    ) {
        self.step_role(MegaloTriggerRole::EntryPoint(entry_point), dt, world);
    }

    fn step_timers(&mut self, dt: f32) {
        for t in &mut self.global_timers {
            t.remaining_secs = (t.remaining_secs + t.rate_per_sec * dt).max(0.0);
        }
        for arr in self.player_timers.values_mut() {
            for t in arr {
                t.remaining_secs = (t.remaining_secs + t.rate_per_sec * dt).max(0.0);
            }
        }
        for arr in self.object_timers.values_mut() {
            for t in arr {
                t.remaining_secs = (t.remaining_secs + t.rate_per_sec * dt).max(0.0);
            }
        }
        for arr in self.team_timers.values_mut() {
            for t in arr {
                t.remaining_secs = (t.remaining_secs + t.rate_per_sec * dt).max(0.0);
            }
        }
    }

    fn run_trigger_index(
        &mut self,
        idx: usize,
        base_ctx: ExecContext,
        world: &mut impl MegaloWorldBridge,
        depth: usize,
    ) {
        if self.round_over || depth > 16 || idx >= self.triggers.len() {
            return;
        }
        let trigger = self.triggers[idx].clone();
        match trigger.mode {
            TriggerExecutionMode::Normal => {
                self.eval_and_exec(&trigger, base_ctx, world, depth);
            }
            TriggerExecutionMode::ForEachPlayer | TriggerExecutionMode::ForEachPlayerRandomly => {
                let players = world.megalo_players();
                for p in players {
                    if self.round_over {
                        break;
                    }
                    let ctx = ExecContext {
                        player: Some(p),
                        team: Some(p.team),
                        ..base_ctx
                    };
                    self.eval_and_exec(&trigger, ctx, world, depth);
                }
            }
            TriggerExecutionMode::ForEachObject => {
                let objects = world.megalo_objects();
                for o in objects {
                    if self.round_over {
                        break;
                    }
                    let ctx = ExecContext {
                        object: Some(o),
                        ..base_ctx
                    };
                    self.eval_and_exec(&trigger, ctx, world, depth);
                }
            }
            TriggerExecutionMode::ForEachObjectWithLabel => {
                let objects = world.megalo_objects();
                for o in objects {
                    if self.round_over {
                        break;
                    }
                    if trigger.label_filter.is_some_and(|lbl| o.label != lbl) {
                        continue;
                    }
                    let ctx = ExecContext {
                        object: Some(o),
                        ..base_ctx
                    };
                    self.eval_and_exec(&trigger, ctx, world, depth);
                }
            }
            TriggerExecutionMode::ForEachTeam => {
                // 0..=7 player teams + 8 Neutral (docs/engine_megalo.md)
                for team in 0..=8i8 {
                    if self.round_over {
                        break;
                    }
                    let ctx = ExecContext {
                        team: Some(team),
                        ..base_ctx
                    };
                    self.eval_and_exec(&trigger, ctx, world, depth);
                }
            }
        }
    }

    fn eval_and_exec(
        &mut self,
        trigger: &MegaloTrigger,
        ctx: ExecContext,
        world: &mut impl MegaloWorldBridge,
        depth: usize,
    ) {
        if self.round_over || !trigger.conditions.iter().all(|c| self.eval_condition(c, ctx)) {
            return;
        }
        for action in &trigger.actions {
            self.exec_action(action, ctx, world, depth);
            if self.round_over {
                break;
            }
        }
    }

    fn read_num(&self, r: MegaloNumRef, ctx: ExecContext) -> i32 {
        match r {
            MegaloNumRef::Constant(v) => v,
            MegaloNumRef::Global(i) => self.global_nums.get(i).copied().unwrap_or(0),
            MegaloNumRef::CurrentPlayer(i) => ctx
                .player
                .and_then(|p| self.player_nums.get(&p.player_handle))
                .and_then(|arr| arr.get(i).copied())
                .unwrap_or(0),
            MegaloNumRef::CurrentObject(i) => ctx
                .object
                .and_then(|o| self.object_nums.get(&o.object_handle))
                .and_then(|arr| arr.get(i).copied())
                .unwrap_or(0),
            MegaloNumRef::CurrentTeam(i) => ctx
                .team
                .and_then(|t| self.team_nums.get(&t))
                .and_then(|arr| arr.get(i).copied())
                .unwrap_or(0),
            MegaloNumRef::CurrentPlayerScore => ctx
                .player
                .and_then(|p| self.player_scores.get(&p.player_handle).copied())
                .unwrap_or(0),
            MegaloNumRef::CurrentTeamScore => ctx
                .team
                .and_then(|t| self.team_scores.get(&t).copied())
                .unwrap_or(0),
        }
    }

    fn write_num(&mut self, dst: MegaloNumRef, val: i32, ctx: ExecContext) {
        match dst {
            MegaloNumRef::Constant(_) => {}
            MegaloNumRef::Global(i) => {
                if let Some(slot) = self.global_nums.get_mut(i) {
                    *slot = val;
                }
            }
            MegaloNumRef::CurrentPlayer(i) => {
                if let Some(p) = ctx.player {
                    let arr = self.player_nums.entry(p.player_handle).or_default();
                    if let Some(slot) = arr.get_mut(i) {
                        *slot = val;
                    }
                }
            }
            MegaloNumRef::CurrentObject(i) => {
                if let Some(o) = ctx.object {
                    let arr = self.object_nums.entry(o.object_handle).or_default();
                    if let Some(slot) = arr.get_mut(i) {
                        *slot = val;
                    }
                }
            }
            MegaloNumRef::CurrentTeam(i) => {
                if let Some(t) = ctx.team {
                    let arr = self.team_nums.entry(t).or_default();
                    if let Some(slot) = arr.get_mut(i) {
                        *slot = val;
                    }
                }
            }
            MegaloNumRef::CurrentPlayerScore => {
                if let Some(p) = ctx.player {
                    self.player_scores.insert(p.player_handle, val);
                }
            }
            MegaloNumRef::CurrentTeamScore => {
                if let Some(t) = ctx.team {
                    self.team_scores.insert(t, val);
                }
            }
        }
    }

    fn timer_remaining(&self, r: MegaloTimerRef, ctx: ExecContext) -> f32 {
        match r {
            MegaloTimerRef::Global(i) => self.global_timers.get(i).map(|t| t.remaining_secs).unwrap_or(0.0),
            MegaloTimerRef::CurrentPlayer(i) => ctx
                .player
                .and_then(|p| self.player_timers.get(&p.player_handle))
                .and_then(|arr| arr.get(i))
                .map(|t| t.remaining_secs)
                .unwrap_or(0.0),
            MegaloTimerRef::CurrentObject(i) => ctx
                .object
                .and_then(|o| self.object_timers.get(&o.object_handle))
                .and_then(|arr| arr.get(i))
                .map(|t| t.remaining_secs)
                .unwrap_or(0.0),
            MegaloTimerRef::CurrentTeam(i) => ctx
                .team
                .and_then(|t| self.team_timers.get(&t))
                .and_then(|arr| arr.get(i))
                .map(|t| t.remaining_secs)
                .unwrap_or(0.0),
        }
    }

    fn timer_mut(&mut self, r: MegaloTimerRef, ctx: ExecContext) -> Option<&mut MegaloTimer> {
        match r {
            MegaloTimerRef::Global(i) => self.global_timers.get_mut(i),
            MegaloTimerRef::CurrentPlayer(i) => {
                let p = ctx.player?;
                self.player_timers.entry(p.player_handle).or_default().get_mut(i)
            }
            MegaloTimerRef::CurrentObject(i) => {
                let o = ctx.object?;
                self.object_timers.entry(o.object_handle).or_default().get_mut(i)
            }
            MegaloTimerRef::CurrentTeam(i) => {
                let t = ctx.team?;
                self.team_timers.entry(t).or_default().get_mut(i)
            }
        }
    }

    fn eval_condition(&self, cond: &MegaloCondition, ctx: ExecContext) -> bool {
        match cond {
            MegaloCondition::CompareNumeric { lhs, op, rhs } => {
                op.eval(self.read_num(*lhs, ctx), self.read_num(*rhs, ctx))
            }
            MegaloCondition::PlayerIsAlive => ctx.player.is_some_and(|p| p.alive),
            MegaloCondition::PlayerHasTeam(t) => ctx.player.is_some_and(|p| p.team == *t),
            MegaloCondition::ObjectHasLabel(lbl) => ctx.object.is_some_and(|o| o.label == *lbl),
            MegaloCondition::CurrentPlayerInCurrentObjectBoundary => {
                match (ctx.player, ctx.object) {
                    (Some(p), Some(o)) => p.alive && o.contains_point(p.position),
                    _ => false,
                }
            }
            MegaloCondition::TimerIsZero(t) => self.timer_remaining(*t, ctx) <= 0.0,
            MegaloCondition::Not(inner) => !self.eval_condition(inner, ctx),
        }
    }

    fn exec_action(
        &mut self,
        action: &MegaloAction,
        ctx: ExecContext,
        world: &mut impl MegaloWorldBridge,
        depth: usize,
    ) {
        match action {
            MegaloAction::SetNumeric { dst, value } => {
                let v = self.read_num(*value, ctx);
                self.write_num(*dst, v, ctx);
            }
            MegaloAction::AddNumeric { dst, delta } => {
                let cur = self.read_num(*dst, ctx);
                let d = self.read_num(*delta, ctx);
                self.write_num(*dst, cur.saturating_add(d), ctx);
            }
            MegaloAction::SubNumeric { dst, delta } => {
                let cur = self.read_num(*dst, ctx);
                let d = self.read_num(*delta, ctx);
                self.write_num(*dst, cur.saturating_sub(d), ctx);
            }
            MegaloAction::ModifyPlayerScore(delta) => {
                if let Some(p) = ctx.player {
                    let d = self.read_num(*delta, ctx);
                    let entry = self.player_scores.entry(p.player_handle).or_insert(0);
                    *entry = entry.saturating_add(d);
                }
            }
            MegaloAction::ModifyTeamScore(delta) => {
                if let Some(t) = ctx.team {
                    let d = self.read_num(*delta, ctx);
                    let entry = self.team_scores.entry(t).or_insert(0);
                    *entry = entry.saturating_add(d);
                }
            }
            MegaloAction::ResetTimer { timer, seconds } => {
                if let Some(t) = self.timer_mut(*timer, ctx) {
                    t.remaining_secs = seconds.max(0.0);
                }
            }
            MegaloAction::SetTimerRate {
                timer,
                rate_per_sec,
            } => {
                if let Some(t) = self.timer_mut(*timer, ctx) {
                    t.rate_per_sec = *rate_per_sec;
                }
            }
            MegaloAction::SpawnObject {
                tag_handle,
                position,
                label,
            } => {
                let _ = world.megalo_spawn_object(*tag_handle, *position, *label);
            }
            MegaloAction::DeleteCurrentObject => {
                if let Some(o) = ctx.object {
                    world.megalo_delete_object(o.object_handle);
                }
            }
            MegaloAction::KillCurrentObject => {
                if let Some(o) = ctx.object {
                    world.megalo_kill_object(o.object_handle);
                }
            }
            MegaloAction::SendIncident { incident_id, value } => {
                let v = self.read_num(*value, ctx);
                self.incidents_emitted += 1;
                world.megalo_send_incident(
                    *incident_id,
                    ctx.player.map(|p| p.player_handle),
                    v,
                );
            }
            MegaloAction::RunInlineTrigger(idx) => {
                self.run_trigger_index(*idx, ctx, world, depth + 1);
            }
            MegaloAction::ExecuteHaloScript(cmd) => {
                world.megalo_exec_haloscript(cmd);
            }
            MegaloAction::SpawnVehicleForCurrentPlayer { vehicle_tag } => {
                if let Some(p) = ctx.player {
                    self.player_spawn_vehicle.insert(p.player_handle, *vehicle_tag);
                    let _ = world.megalo_spawn_vehicle(*vehicle_tag, p.position, p.team);
                }
            }
            MegaloAction::SpawnVehicleForCurrentTeam {
                vehicle_tag,
                position,
            } => {
                if let Some(t) = ctx.team {
                    self.team_spawn_vehicle.insert(t, *vehicle_tag);
                    let _ = world.megalo_spawn_vehicle(*vehicle_tag, *position, t);
                }
            }
            MegaloAction::SetCurrentObjectHidden(hidden) => {
                if let Some(o) = ctx.object {
                    world.megalo_set_object_hidden(o.object_handle, *hidden);
                }
            }
            MegaloAction::EndRound => {
                self.round_over = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct MockWorld {
        players: Vec<MegaloPlayerSnapshot>,
        objects: Vec<MegaloObjectSnapshot>,
        hidden: Vec<(u32, bool)>,
        vehicles: Vec<(u32, [f32; 3], i8)>,
        hs_cmds: Vec<String>,
        incidents: Vec<(u32, Option<u32>, i32)>,
    }

    impl MegaloWorldBridge for MockWorld {
        fn megalo_players(&self) -> Vec<MegaloPlayerSnapshot> {
            self.players.clone()
        }
        fn megalo_objects(&self) -> Vec<MegaloObjectSnapshot> {
            self.objects.clone()
        }
        fn megalo_spawn_object(&mut self, _: u32, _: [f32; 3], _: i16) -> Option<u32> {
            Some(999)
        }
        fn megalo_delete_object(&mut self, _: u32) {}
        fn megalo_kill_object(&mut self, _: u32) {}
        fn megalo_set_object_hidden(&mut self, h: u32, hidden: bool) {
            self.hidden.push((h, hidden));
        }
        fn megalo_spawn_vehicle(&mut self, tag: u32, pos: [f32; 3], team: i8) -> Option<u32> {
            self.vehicles.push((tag, pos, team));
            Some(777)
        }
        fn megalo_send_incident(&mut self, id: u32, p: Option<u32>, val: i32) {
            self.incidents.push((id, p, val));
        }
        fn megalo_exec_haloscript(&mut self, cmd: &str) {
            self.hs_cmds.push(cmd.to_string());
        }
    }

    #[test]
    fn megalo_koth_boundary_scoring_inline_trigger_and_cu4_extensions() {
        let mut vm = MegaloVm::default();
        let mut world = MockWorld {
            players: vec![MegaloPlayerSnapshot {
                player_handle: 1,
                unit_handle: 10,
                team: 0,
                alive: true,
                position: [2.0, 0.0, 1.0],
            }],
            objects: vec![MegaloObjectSnapshot {
                object_handle: 50,
                position: [0.0, 0.0, 0.0],
                label: 3, // koth_hill
                shape_type: BoundaryShapeType::Cylinder,
                shape_width_or_radius: 5.0,
                shape_length: 0.0,
                shape_top: 4.0,
                shape_bottom: 1.0,
            }],
            ..Default::default()
        };

        // Trigger 0 (inline child): for each player inside current hill object, +1 score & spawn vehicle
        let child_idx = vm.add_trigger(MegaloTrigger {
            role: MegaloTriggerRole::InlineSubroutine,
            mode: TriggerExecutionMode::ForEachPlayer,
            label_filter: None,
            conditions: vec![MegaloCondition::CurrentPlayerInCurrentObjectBoundary],
            actions: vec![
                MegaloAction::ModifyPlayerScore(MegaloNumRef::Constant(1)),
                MegaloAction::ModifyTeamScore(MegaloNumRef::Constant(1)),
                MegaloAction::SendIncident {
                    incident_id: 0x10,
                    value: MegaloNumRef::CurrentPlayerScore,
                },
                MegaloAction::SpawnVehicleForCurrentPlayer {
                    vehicle_tag: 0x0000_0400,
                },
                MegaloAction::ExecuteHaloScript("physics_set_gravity 0.5".into()),
                MegaloAction::SetCurrentObjectHidden(true),
            ],
        });

        // Trigger 1 (main tick): iterate objects with label 3 -> run inline trigger 0
        vm.add_trigger(MegaloTrigger {
            role: MegaloTriggerRole::MainTick,
            mode: TriggerExecutionMode::ForEachObjectWithLabel,
            label_filter: Some(3),
            conditions: vec![],
            actions: vec![MegaloAction::RunInlineTrigger(child_idx)],
        });

        vm.step_role(MegaloTriggerRole::MainTick, 1.0 / 60.0, &mut world);
        assert_eq!(vm.player_scores.get(&1), Some(&1));
        assert_eq!(vm.team_scores.get(&0), Some(&1));
        assert_eq!(world.vehicles.len(), 1);
        assert_eq!(world.hidden, vec![(50, true)]);
        assert_eq!(world.hs_cmds, vec!["physics_set_gravity 0.5"]);
        assert_eq!(world.incidents, vec![(0x10, Some(1), 1)]);
    }

    #[test]
    fn megalo_multi_round_gametype_scenarios() {
        // Exercises multi-round Slayer, CTF, Oddball, Infection, and Territories trigger flows.
        let mut world = MockWorld {
            players: vec![
                MegaloPlayerSnapshot {
                    player_handle: 1,
                    unit_handle: 101,
                    team: 0,
                    alive: true,
                    position: [0.0, 0.0, 0.0],
                },
                MegaloPlayerSnapshot {
                    player_handle: 2,
                    unit_handle: 102,
                    team: 1,
                    alive: true,
                    position: [12.0, 0.0, 0.0],
                },
            ],
            objects: vec![
                MegaloObjectSnapshot {
                    object_handle: 201,
                    position: [0.0, 0.0, 0.0],
                    label: 1, // flag / territory / oddball zone
                    shape_type: BoundaryShapeType::Cylinder,
                    shape_width_or_radius: 4.0,
                    shape_length: 0.0,
                    shape_top: 4.0,
                    shape_bottom: 1.0,
                },
                MegaloObjectSnapshot {
                    object_handle: 202,
                    position: [12.0, 0.0, 0.0],
                    label: 2, // second territory
                    shape_type: BoundaryShapeType::Cylinder,
                    shape_width_or_radius: 4.0,
                    shape_length: 0.0,
                    shape_top: 4.0,
                    shape_bottom: 1.0,
                },
            ],
            ..Default::default()
        };

        // 1. Slayer + Infection: round-over score reset & team swap
        let mut slayer = MegaloVm::default();
        slayer.add_trigger(MegaloTrigger {
            role: MegaloTriggerRole::MainTick,
            mode: TriggerExecutionMode::ForEachPlayer,
            label_filter: None,
            conditions: vec![MegaloCondition::PlayerHasTeam(0)],
            actions: vec![
                MegaloAction::ModifyPlayerScore(MegaloNumRef::Constant(2)),
                MegaloAction::ModifyTeamScore(MegaloNumRef::Constant(2)),
            ],
        });
        for _ in 0..3 {
            slayer.step_role(MegaloTriggerRole::MainTick, 0.5, &mut world);
        }
        assert_eq!(slayer.team_scores.get(&0), Some(&6));
        // Infection / Round 2 transition resets round scores & switches zombie team
        world.players[0].team = 1;
        slayer.player_scores.clear();
        slayer.team_scores.clear();
        slayer.step_role(MegaloTriggerRole::MainTick, 0.5, &mut world);
        assert_eq!(slayer.team_scores.get(&1), None);

        // 2. CTF / Oddball / Territories: per-label boundary capture & carrier scoring
        world.players[0].team = 0;
        let mut obj_vm = MegaloVm::default();
        let cap_inline = obj_vm.add_trigger(MegaloTrigger {
            role: MegaloTriggerRole::InlineSubroutine,
            mode: TriggerExecutionMode::ForEachPlayer,
            label_filter: None,
            conditions: vec![MegaloCondition::CurrentPlayerInCurrentObjectBoundary],
            actions: vec![
                MegaloAction::ModifyTeamScore(MegaloNumRef::Constant(1)),
                MegaloAction::AddNumeric {
                    dst: MegaloNumRef::Global(0),
                    delta: MegaloNumRef::Constant(1),
                },
            ],
        });
        obj_vm.add_trigger(MegaloTrigger {
            role: MegaloTriggerRole::MainTick,
            mode: TriggerExecutionMode::ForEachObjectWithLabel,
            label_filter: Some(1),
            conditions: vec![],
            actions: vec![MegaloAction::RunInlineTrigger(cap_inline)],
        });
        obj_vm.add_trigger(MegaloTrigger {
            role: MegaloTriggerRole::MainTick,
            mode: TriggerExecutionMode::ForEachObjectWithLabel,
            label_filter: Some(2),
            conditions: vec![],
            actions: vec![MegaloAction::RunInlineTrigger(cap_inline)],
        });
        obj_vm.step_role(MegaloTriggerRole::MainTick, 1.0, &mut world);
        assert_eq!(obj_vm.global_nums[0], 2);
        assert_eq!(obj_vm.team_scores.get(&0), Some(&1));
        assert_eq!(obj_vm.team_scores.get(&1), Some(&1));
    }
}
