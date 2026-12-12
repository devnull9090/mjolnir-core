//! Live Simulation "God View": reads active objects, players, and TLS data
//! arrays from the running `HaloCampaignEvolved.exe` process via `blam-live`.

use crate::live::Live;
use crate::viewport::ViewportManager;
use crate::{with_catalog, AppState};
use blam_live::gamestate::GameState;
use blam_live::tagtable::{self, TagTable};
use blam_live::world;
use blam_live::Process;
use blam_viewport::{LiveEntityDesc, Vec3};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use tauri::State;

#[derive(Serialize, Clone)]
pub struct LivePlayerView {
    pub index: u32,
    pub handle: u32,
    pub unit_handle: Option<u32>,
    pub team: i8,
    pub position: Option<[f32; 3]>,
    pub forward: Option<[f32; 3]>,
    pub up: Option<[f32; 3]>,
    pub health: Option<f32>,
}

#[derive(Serialize, Clone)]
pub struct LiveObjectView {
    pub index: u32,
    pub handle: u32,
    pub kind: String,
    pub tag_path: String,
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub velocity: [f32; 3],
    pub scale: f32,
    pub health: Option<f32>,
    pub parent: Option<u32>,
    pub is_player: bool,
}

#[derive(Serialize, Clone)]
pub struct DataArraySummary {
    pub name: String,
    pub used: u32,
    pub maximum: u32,
    pub element_size: u32,
    pub valid: bool,
}

#[derive(Serialize, Clone)]
pub struct LiveWorldSnapshot {
    pub running: bool,
    pub pid: Option<u32>,
    pub in_mission: bool,
    pub error: Option<String>,
    pub players: Vec<LivePlayerView>,
    pub objects: Vec<LiveObjectView>,
    pub arrays: Vec<DataArraySummary>,
}

#[derive(Serialize, Clone)]
pub struct LiveViewportSync {
    pub running: bool,
    pub in_mission: bool,
    pub entity_count: usize,
    pub player_count: usize,
    pub player_position: Option<[f32; 3]>,
    pub player_forward: Option<[f32; 3]>,
    pub error: Option<String>,
}

fn read_live_world_inner(
    live: &Live,
    state: Option<&State<'_, AppState>>,
    include_arrays: bool,
) -> LiveWorldSnapshot {
    let process = match Process::attach() {
        Ok(p) => p,
        Err(e) => {
            return LiveWorldSnapshot {
                running: false,
                pid: None,
                in_mission: false,
                error: Some(e.to_string()),
                players: Vec::new(),
                objects: Vec::new(),
                arrays: Vec::new(),
            };
        }
    };
    let pid = process.pid;

    let gs = match GameState::attach(&process) {
        Ok(g) => g,
        Err(e) => {
            return LiveWorldSnapshot {
                running: true,
                pid: Some(pid),
                in_mission: false,
                error: Some(e.to_string()),
                players: Vec::new(),
                objects: Vec::new(),
                arrays: Vec::new(),
            };
        }
    };

    let arrays = if include_arrays {
        let mut out: Vec<DataArraySummary> = gs
            .arrays
            .iter()
            .map(|(_, a)| DataArraySummary {
                name: a.name.clone(),
                used: a.used,
                maximum: a.maximum,
                element_size: a.element_size,
                valid: a.valid,
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    } else {
        Vec::new()
    };

    let objs = match world::objects(&process, &gs) {
        Ok(o) => o,
        Err(e) => {
            return LiveWorldSnapshot {
                running: true,
                pid: Some(pid),
                in_mission: false,
                error: Some(e.to_string()),
                players: Vec::new(),
                objects: Vec::new(),
                arrays,
            };
        }
    };

    let pls = world::players(&process, &gs).unwrap_or_default();

    // Resolve tag handles -> tag paths when tag table is available.
    let mut tag_names: HashMap<u32, String> = HashMap::new();
    if let Ok(attached) = tagtable::attach(&process) {
        if let Ok(table) = TagTable::open(&process, attached.base, attached.profile) {
            if let Ok(entries) = table.walk(&process) {
                for e in entries {
                    tag_names.insert(e.handle(), e.name);
                }
            }
        }
    } else if let Some(st) = state {
        // Fallback: check live table cached on Live if any.
        let _ = (live, st);
    }

    let player_units: HashSet<u32> = pls.iter().filter_map(|p| p.unit).collect();
    let by_handle: HashMap<u32, &world::LiveObject> =
        objs.iter().map(|o| (o.handle, o)).collect();

    let players: Vec<LivePlayerView> = pls
        .iter()
        .map(|p| {
            let unit = p.unit.and_then(|uh| by_handle.get(&uh).copied());
            LivePlayerView {
                index: p.index,
                handle: p.handle,
                unit_handle: p.unit,
                team: p.team,
                position: unit.map(|u| u.position),
                forward: unit.map(|u| u.forward),
                up: unit.map(|u| u.up),
                health: unit.and_then(|u| u.health()),
            }
        })
        .collect();

    let objects: Vec<LiveObjectView> = objs
        .iter()
        .map(|o| {
            let tag_path = tag_names
                .get(&o.tag)
                .cloned()
                .unwrap_or_else(|| format!("tag:{:#x}", o.tag));
            LiveObjectView {
                index: o.index,
                handle: o.handle,
                kind: o.kind.name(),
                tag_path,
                position: o.position,
                forward: o.forward,
                up: o.up,
                velocity: o.velocity,
                scale: o.scale,
                health: o.health(),
                parent: o.parent,
                is_player: player_units.contains(&o.handle),
            }
        })
        .collect();

    LiveWorldSnapshot {
        running: true,
        pid: Some(pid),
        in_mission: true,
        error: None,
        players,
        objects,
        arrays,
    }
}

#[tauri::command]
pub fn live_world_snapshot(
    include_arrays: bool,
    live: State<'_, Live>,
    state: State<'_, AppState>,
) -> LiveWorldSnapshot {
    read_live_world_inner(&live, Some(&state), include_arrays)
}

#[tauri::command]
pub fn live_push_to_viewport(
    viewport_id: String,
    live: State<'_, Live>,
    state: State<'_, AppState>,
    viewports: State<'_, ViewportManager>,
) -> Result<LiveViewportSync, String> {
    let snap = read_live_world_inner(&live, Some(&state), false);
    if !snap.running || !snap.in_mission {
        let _ = viewports.with_session(&viewport_id, |s| {
            s.vp.scene.live_entities.clear();
            Ok(())
        });
        return Ok(LiveViewportSync {
            running: snap.running,
            in_mission: snap.in_mission,
            entity_count: 0,
            player_count: 0,
            player_position: None,
            player_forward: None,
            error: snap.error,
        });
    }

    let entities: Vec<LiveEntityDesc> = snap
        .objects
        .iter()
        .filter(|o| o.parent.is_none())
        .enumerate()
        .map(|(i, o)| LiveEntityDesc {
            index: i,
            kind: o.kind.clone(),
            label: o.tag_path.clone(),
            position: o.position,
            forward: o.forward,
            up: o.up,
            velocity: o.velocity,
            scale: o.scale,
            health: o.health,
            shield: None,
            is_player: o.is_player,
        })
        .collect();

    let count = entities.len();
    viewports.with_session(&viewport_id, |s| {
        s.vp.scene.live_entities = entities;
        Ok(())
    })?;

    let first_player = snap.players.iter().find(|p| p.position.is_some());
    Ok(LiveViewportSync {
        running: true,
        in_mission: true,
        entity_count: count,
        player_count: snap.players.len(),
        player_position: first_player.and_then(|p| p.position),
        player_forward: first_player.and_then(|p| p.forward),
        error: None,
    })
}

#[tauri::command]
pub fn live_sync_camera(
    viewport_id: String,
    player_index: usize,
    live: State<'_, Live>,
    state: State<'_, AppState>,
    viewports: State<'_, ViewportManager>,
) -> Result<[f32; 3], String> {
    let snap = read_live_world_inner(&live, Some(&state), false);
    let _ = with_catalog(&state, |_| Ok(()));
    let player = snap
        .players
        .get(player_index)
        .or_else(|| snap.players.first())
        .ok_or("no active player in mission")?;
    let pos = player.position.ok_or("player has no spawned biped")?;
    let fwd = player.forward.unwrap_or([1.0, 0.0, 0.0]);
    let eye = Vec3::new(pos[0], pos[1], pos[2] + 0.62);
    viewports.with_session(&viewport_id, |s| {
        s.vp.camera.look_from(eye, Vec3::from_array(fwd));
        Ok(eye.to_array())
    })
}

#[tauri::command]
pub fn live_player_pose(
    player_index: usize,
    live: State<'_, Live>,
    state: State<'_, AppState>,
) -> Result<LivePlayerView, String> {
    let snap = read_live_world_inner(&live, Some(&state), false);
    if !snap.running || !snap.in_mission {
        return Err(snap.error.unwrap_or_else(|| "no mission running".into()));
    }
    snap.players
        .get(player_index)
        .or_else(|| snap.players.first())
        .cloned()
        .ok_or_else(|| "no player found".into())
}

#[tauri::command]
pub fn live_teleport_player(
    player_index: Option<usize>,
    position: [f32; 3],
) -> Result<String, String> {
    world::validate_position(position).map_err(|e| e.to_string())?;
    let process = Process::attach().map_err(|e| e.to_string())?;
    let gs = GameState::attach(&process).map_err(|e| e.to_string())?;
    let pls = world::players(&process, &gs).map_err(|e| e.to_string())?;
    let objs = world::objects(&process, &gs).map_err(|e| e.to_string())?;
    let p_idx = player_index.unwrap_or(0);
    let player = pls
        .get(p_idx)
        .or_else(|| pls.first())
        .ok_or("no active player in mission")?;
    let unit_handle = player.unit.ok_or("player has no spawned biped")?;
    let unit = objs
        .iter()
        .find(|o| o.handle == unit_handle)
        .ok_or("player unit object datum not found")?;
    world::set_object_position(&process, unit.datum, position, true).map_err(|e| e.to_string())?;
    Ok(format!(
        "Teleported player {} to ({:.2}, {:.2}, {:.2})",
        player.index, position[0], position[1], position[2]
    ))
}

#[tauri::command]
pub fn live_move_object(object_handle: u32, position: [f32; 3]) -> Result<String, String> {
    world::validate_position(position).map_err(|e| e.to_string())?;
    let process = Process::attach().map_err(|e| e.to_string())?;
    let gs = GameState::attach(&process).map_err(|e| e.to_string())?;
    let objs = world::objects(&process, &gs).map_err(|e| e.to_string())?;
    let obj = objs
        .iter()
        .find(|o| o.handle == object_handle)
        .ok_or_else(|| format!("live object {object_handle:#x} not found"))?;
    world::set_object_position(&process, obj.datum, position, true).map_err(|e| e.to_string())?;
    Ok(format!(
        "Moved object {object_handle:#x} to ({:.2}, {:.2}, {:.2})",
        position[0], position[1], position[2]
    ))
}
