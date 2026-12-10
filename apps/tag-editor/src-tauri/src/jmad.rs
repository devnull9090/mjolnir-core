//! `blam-jmad` animation graph decoding and live frame posing for `ModelViewer`.

use crate::catalog::Catalog;
use crate::geometry;
use crate::viewport::{rebuild_model_pose, rest_node_worlds, ViewportManager, ViewportSession};
use crate::{patched_bytes, pending_for, tag_by_ref, with_catalog, AppState};
use blam_jmad::{Clip, Graph, Pose, Skeleton};
use blam_viewport::{Mat4, Quat, Vec3};
use serde::Serialize;
use tauri::State;

#[derive(Serialize, Clone)]
pub struct AnimationClipInfo {
    pub index: usize,
    pub name: String,
    pub frames: usize,
    pub nodes: usize,
    pub fps: f32,
    /// `1` = base (FK), `2` = overlay, `3` = replacement.
    pub kind: u8,
}

#[derive(Serialize, Clone)]
pub struct ModelAnimationsView {
    pub jmad_index: usize,
    pub jmad_path: String,
    pub node_count: usize,
    pub clips: Vec<AnimationClipInfo>,
}

pub struct LoadedAnimation {
    pub clip_index: usize,
    pub name: String,
    pub frames: usize,
    /// Precomputed world matrices per frame: `frame_worlds[frame][node]`.
    pub frame_worlds: Vec<Vec<Mat4>>,
    /// Reference/default world matrices computed from `graph.defaults()` in the exact same basis.
    pub default_worlds: Vec<Mat4>,
}

/// Resolve the `model_animation_graph` catalog index reachable from an object,
/// model (`hlmt`), skeleton/collision model, or directly from a `jmad` tag.
pub fn resolve_jmad_tag(c: &Catalog, tag_index: usize) -> Option<usize> {
    let entry = c.entry(tag_index)?;
    if entry.group == "model_animation_graph" {
        return Some(tag_index);
    }
    let hlmt_index = if entry.group == "model" {
        Some(tag_index)
    } else if crate::OBJECT_GROUPS.contains(&entry.group.as_str()) {
        let bytes = c.read_tag(tag_index).ok()?;
        let hlmt_path = geometry::object_model_ref(&bytes)?;
        tag_by_ref(c, "model", &hlmt_path)
    } else {
        None
    };

    let find_jmad_in_bytes = |bytes: &[u8]| -> Option<usize> {
        let refs = blam_tag::refs::tgrf_refs(bytes, |cc| cc == "jmad" || cc == "antr");
        for (_grp, path) in refs {
            if let Some(ji) = tag_by_ref(c, "model_animation_graph", &path) {
                return Some(ji);
            }
        }
        None
    };

    if let Some(hi) = hlmt_index {
        if let Ok(tag_bytes) = c.read_tag(hi) {
            if let Some(ji) = find_jmad_in_bytes(&tag_bytes) {
                return Some(ji);
            }
        }
    }
    if let Ok(obj_bytes) = c.read_tag(tag_index) {
        if let Some(ji) = find_jmad_in_bytes(&obj_bytes) {
            return Some(ji);
        }
    }

    // Fallback: sibling `model_animation_graph` at the same folder/stem.
    let short = entry.short.as_str();
    if let Some(ji) = tag_by_ref(c, "model_animation_graph", short) {
        return Some(ji);
    }
    let dir = short.rsplit_once('/').map(|(d, _)| d).unwrap_or(short);
    c.tags.iter().position(|t| {
        t.group == "model_animation_graph"
            && (t.short.eq_ignore_ascii_case(short)
                || t.short.to_ascii_lowercase().starts_with(&format!("{}/", dir.to_ascii_lowercase())))
    })
}

pub fn list_graph_animations(file: &[u8], jmad_index: usize, jmad_path: String) -> Result<ModelAnimationsView, String> {
    let graph = Graph::read(file).map_err(|e| e.to_string())?;
    let mut clips = Vec::new();
    for (i, anim) in graph.animations.iter().enumerate() {
        let Some(data) = anim.data else { continue };
        let Some(member) = graph.member(&data) else { continue };
        if member.frames <= 0 {
            continue;
        }
        clips.push(AnimationClipInfo {
            index: i,
            name: anim.name.clone(),
            frames: member.frames as usize,
            nodes: member.nodes as usize,
            fps: 30.0,
            kind: data.kind,
        });
    }
    Ok(ModelAnimationsView {
        jmad_index,
        jmad_path,
        node_count: graph.nodes.len(),
        clips,
    })
}

pub fn load_animation_into_session(
    session: &mut ViewportSession,
    jmad_bytes: &[u8],
    clip_index: usize,
) -> Result<AnimationClipInfo, String> {
    let graph = Graph::read(jmad_bytes).map_err(|e| e.to_string())?;
    let anim = graph
        .animations
        .get(clip_index)
        .ok_or("animation index out of range")?;
    let data = anim
        .data
        .ok_or_else(|| format!("{} delegates to another graph", anim.name))?;
    if data.kind == 2 {
        return Err(format!(
            "{} is an overlay animation (kind 2) rather than a full-body FK clip",
            anim.name
        ));
    }
    let member = graph
        .member(&data)
        .ok_or_else(|| format!("{} has no resource member", anim.name))?;
    let clip = Clip::read(member).map_err(|e| e.to_string())?;

    let parents = graph.parents();
    // `graph.defaults()` (additional_node_data) stores object-space rest poses, whereas
    // clip channels are parent-relative. Convert `defaults` into both object-space `Mat4`s
    // and parent-relative `Pose` fallbacks for absent channels.
    let raw_defaults = graph.defaults();
    let default_obj_mats: Vec<Mat4> = raw_defaults
        .iter()
        .map(|p| {
            Mat4::from_scale_rotation_translation(
                Vec3::new(p.scale, p.scale, p.scale),
                Quat::from_xyzw(p.rotation),
                Vec3::from_array(p.translation),
            )
        })
        .collect();
    let local_defaults: Vec<Pose> = raw_defaults
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let local_m = match parents.get(i).copied().flatten() {
                Some(pi) if pi < default_obj_mats.len() => default_obj_mats[pi]
                    .inverse()
                    .unwrap_or(Mat4::IDENTITY)
                    .mul(default_obj_mats[i]),
                _ => default_obj_mats[i],
            };
            let t = local_m.translation();
            let col0 = Vec3::new(local_m.cols[0][0], local_m.cols[0][1], local_m.cols[0][2]);
            let col1 = Vec3::new(local_m.cols[1][0], local_m.cols[1][1], local_m.cols[1][2]);
            let col2 = Vec3::new(local_m.cols[2][0], local_m.cols[2][1], local_m.cols[2][2]);
            let sx = col0.length().max(1e-5);
            let q = Quat::from_basis(col0.normalized(), col1.normalized(), col2.normalized());
            Pose {
                rotation: [q.x, q.y, q.z, q.w],
                translation: t.to_array(),
                scale: if d.scale.is_finite() && d.scale > 1e-4 { sx } else { 1.0 },
            }
        })
        .collect();
    let skel = Skeleton {
        parents: &parents,
        defaults: &local_defaults,
    };

    let norm = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    let name_to_jmad: std::collections::HashMap<String, usize> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (norm(&n.name), i))
        .collect();

    // Map each `geo.node` to the corresponding `jmad` node by exact name, normalized name,
    // or closest 3D rest position (< 0.04 wu) — never by blind array index when names differ.
    let geo_to_jmad: Vec<Option<usize>> = if let Some(geo) = &session.model_geo {
        let geo_rest = rest_node_worlds(&geo.nodes);
        geo.nodes
            .iter()
            .enumerate()
            .map(|(gi, gn)| {
                let n1 = gn.name.to_ascii_lowercase();
                if let Some(&ji) = graph.nodes.iter().position(|jn| jn.name.eq_ignore_ascii_case(&n1)).as_ref() {
                    return Some(ji);
                }
                let n2 = norm(&gn.name);
                if let Some(&ji) = name_to_jmad.get(&n2) {
                    return Some(ji);
                }
                let strip_b = n2.strip_prefix('b').unwrap_or(&n2);
                if let Some(&ji) = name_to_jmad.get(strip_b) {
                    return Some(ji);
                }
                let gp = geo_rest[gi].translation();
                let mut best: Option<(usize, f32)> = None;
                for (ji, dm) in default_obj_mats.iter().enumerate() {
                    let d = (dm.translation() - gp).length();
                    if d < 0.04 && best.as_ref().map_or(true, |b| d < b.1) {
                        best = Some((ji, d));
                    }
                }
                best.map(|b| b.0)
            })
            .collect()
    } else {
        Vec::new()
    };

    let map_mats = |jmad_mats: &[Mat4]| -> Vec<Mat4> {
        if let Some(geo) = &session.model_geo {
            let rest = rest_node_worlds(&geo.nodes);
            geo.nodes
                .iter()
                .enumerate()
                .map(|(gi, _)| match geo_to_jmad.get(gi).copied().flatten() {
                    Some(ji) => jmad_mats[ji],
                    None => rest[gi],
                })
                .collect()
        } else {
            jmad_mats.to_vec()
        }
    };

    let map_poses = |poses: &[Pose]| -> Vec<Mat4> {
        let jmad_mats: Vec<Mat4> = poses
            .iter()
            .map(|p| {
                Mat4::from_scale_rotation_translation(
                    Vec3::new(p.scale, p.scale, p.scale),
                    Quat::from_xyzw(p.rotation),
                    Vec3::from_array(p.translation),
                )
            })
            .collect();
        map_mats(&jmad_mats)
    };

    let default_worlds = map_mats(&default_obj_mats);

    let mut frame_worlds = Vec::with_capacity(clip.frames.max(1));
    let frames_total = clip.frames.max(1);
    for f in 0..frames_total {
        let mut local = Vec::with_capacity(graph.nodes.len());
        for (ni, def) in local_defaults.iter().enumerate() {
            let track = clip.nodes.get(ni).unwrap_or(&blam_jmad::Track::ABSENT);
            local.push(Pose {
                rotation: track.rotation.at(f, def.rotation),
                translation: track.translation.at(f, def.translation),
                scale: track.scale.at(f, def.scale),
            });
        }
        frame_worlds.push(map_poses(&skel.object_poses(&local)));
    }

    // If opened directly from a `model_animation_graph` tag with no skeleton_model, synthesize nodes for drawing.
    if session.model_geo.is_none() {
        let nodes = graph
            .nodes
            .iter()
            .map(|n| geometry::SkeletonNode {
                name: n.name.clone(),
                parent: n.parent.map_or(-1, |p| p as i32),
                translation: n.default.translation,
                rotation: n.default.rotation,
            })
            .collect();
        session.model_geo = Some(geometry::ModelGeometry {
            collision: None,
            skeleton: Some("jmad skeleton".into()),
            meshes: Vec::new(),
            nodes,
            marker_groups: Vec::new(),
        });
    }

    let info = AnimationClipInfo {
        index: clip_index,
        name: anim.name.clone(),
        frames: frames_total,
        nodes: graph.nodes.len(),
        fps: 30.0,
        kind: data.kind,
    };

    session.skel_node_rest = default_worlds.clone();
    if let Some(w0) = frame_worlds.first() {
        rebuild_model_pose(session, w0);
        session.vp.frame_scene();
    }

    session.anim = Some(LoadedAnimation {
        clip_index,
        name: anim.name.clone(),
        frames: frames_total,
        frame_worlds,
        default_worlds,
    });

    Ok(info)
}

pub fn set_animation_frame_in_session(
    session: &mut ViewportSession,
    frame: usize,
) -> Result<usize, String> {
    let (idx, worlds) = {
        let anim = session
            .anim
            .as_ref()
            .ok_or("no animation loaded in viewport")?;
        let idx = frame % anim.frames.max(1);
        (idx, anim.frame_worlds[idx].clone())
    };
    rebuild_model_pose(session, &worlds);
    Ok(idx)
}

#[tauri::command]
pub fn model_animations(
    index: usize,
    state: State<'_, AppState>,
) -> Result<Option<ModelAnimationsView>, String> {
    let (jmad_idx, jmad_path, key) = with_catalog(&state, |c| {
        let Some(ji) = resolve_jmad_tag(c, index) else {
            return Ok((None, String::new(), (String::new(), String::new())));
        };
        let e = c.entry(ji).ok_or("jmad index out of range")?;
        Ok((Some(ji), e.short.clone(), (e.group.clone(), e.short.clone())))
    })?;
    let Some(ji) = jmad_idx else {
        return Ok(None);
    };
    let pending = pending_for(&state, &key)?;
    with_catalog(&state, |c| {
        let bytes = patched_bytes(c, ji, &pending)?;
        Ok(Some(list_graph_animations(&bytes, ji, jmad_path)?))
    })
}

#[tauri::command]
pub fn viewport_load_animation(
    viewport_id: String,
    jmad_index: usize,
    clip_index: usize,
    state: State<'_, AppState>,
    viewports: State<'_, ViewportManager>,
) -> Result<AnimationClipInfo, String> {
    let key = with_catalog(&state, |c| {
        let e = c.entry(jmad_index).ok_or("jmad index out of range")?;
        Ok((e.group.clone(), e.short.clone()))
    })?;
    let pending = pending_for(&state, &key)?;
    with_catalog(&state, |c| {
        let bytes = patched_bytes(c, jmad_index, &pending)?;
        viewports.with_session(&viewport_id, |s| {
            load_animation_into_session(s, &bytes, clip_index)
        })
    })
}

#[tauri::command]
pub fn viewport_set_animation_frame(
    viewport_id: String,
    frame: usize,
    viewports: State<'_, ViewportManager>,
) -> Result<usize, String> {
    viewports.with_session(&viewport_id, |s| set_animation_frame_in_session(s, frame))
}
