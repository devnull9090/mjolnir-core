use blam_sbsp::ce::{Edge, Plane, Surface, Vertex, Collision};
use blam_sbsp::pathfinding::{
    build_or_import_pathfinding, import_original_pathfinding, ImportedFiringPosition, ImportedHint,
    ImportedHintKind, ImportedLink, ImportedPathfinding, ImportedSector, HINT_INTERSECTION,
    INDEX_LIMIT, LINK_INTERSECTION, SECTOR_FLOOR,
};
use blam_sbsp::zonesets::{
    bsp_mask_from_indices, indices_from_bsp_mask, BspSeamVolume, BspSlot, ZoneSetEntry,
    ZoneSetGraph, CM_PER_WU,
};

fn sample_zone_graph() -> ZoneSetGraph {
    let mut graph = ZoneSetGraph {
        bsps: vec![
            BspSlot {
                index: 0,
                tag_path: "levels\\b40\\b40_a".into(),
                bounds_min: Some([-50.0, -20.0, -10.0]),
                bounds_max: Some([12.0, 20.0, 25.0]),
                world_mesh: Some("/Game/Maps/B40/B40_0".into()),
                collision_bin: Some("collision_0.bin".into()),
            },
            BspSlot {
                index: 1,
                tag_path: "levels\\b40\\b40_b".into(),
                bounds_min: Some([8.0, -20.0, -10.0]),
                bounds_max: Some([60.0, 20.0, 25.0]),
                world_mesh: Some("/Game/Maps/B40/B40_1".into()),
                collision_bin: Some("collision_1.bin".into()),
            },
            BspSlot {
                index: 2,
                tag_path: "levels\\b40\\b40_c".into(),
                bounds_min: Some([55.0, -20.0, -10.0]),
                bounds_max: Some([120.0, 20.0, 25.0]),
                world_mesh: Some("/Game/Maps/B40/B40_2".into()),
                collision_bin: Some("collision_2.bin".into()),
            },
        ],
        zone_sets: vec![
            ZoneSetEntry {
                index: 0,
                name: "zone_a".into(),
                bsp_mask: 0,
                bsp_indices: vec![0, 1],
                design_mask: 0x1,
            },
            ZoneSetEntry {
                index: 1,
                name: "zone_b".into(),
                bsp_mask: bsp_mask_from_indices(&[1, 2]),
                bsp_indices: vec![],
                design_mask: 0x2,
            },
        ],
        seams: vec![
            BspSeamVolume {
                index: 0,
                name: "seam_a_to_b".into(),
                from_zone: 0,
                to_zone: 1,
                bsp_a: 0,
                bsp_b: 2,
                bounds_min: [9.0, -4.0, 0.0],
                bounds_max: [11.0, 4.0, 4.0],
                hysteresis_wu: 1.5,
            },
            BspSeamVolume {
                index: 1,
                name: "seam_b_to_a".into(),
                from_zone: 1,
                to_zone: 0,
                bsp_a: 2,
                bsp_b: 0,
                bounds_min: [6.0, -4.0, 0.0],
                bounds_max: [8.0, 4.0, 4.0],
                hysteresis_wu: 1.5,
            },
        ],
        initial_zone_set: 0,
    };
    graph.normalize_masks();
    graph
}

#[test]
fn bitmask_helpers_and_normalize_are_deterministic() {
    assert_eq!(bsp_mask_from_indices(&[]), 0);
    assert_eq!(bsp_mask_from_indices(&[2, 0, 2, 5, 99]), 0b100101);
    assert_eq!(indices_from_bsp_mask(0b100101), vec![0, 2, 5]);
    assert_eq!(bsp_mask_from_indices(&[63]), 1u64 << 63);
    assert_eq!(indices_from_bsp_mask(1u64 << 63), vec![63]);

    let graph = sample_zone_graph();
    assert_eq!(graph.zone_sets[0].bsp_mask, 0b11);
    assert_eq!(graph.zone_sets[1].bsp_indices, vec![1, 2]);
    assert_eq!(graph.active_bsps_for_zone(0), vec![0, 1]);
    assert_eq!(graph.active_bsps_for_zone(1), vec![1, 2]);
    assert!(graph.active_bsps_for_zone(99).is_empty());
    graph.validate().expect("valid sample zone graph");
}

#[test]
fn seam_transitions_respect_hysteresis_and_bidirectional_travel() {
    let graph = sample_zone_graph();

    // Outside seams -> no transition.
    assert_eq!(graph.evaluate_transition(0, [0.0, 0.0, 1.0]), None);
    // Inside hysteresis margin of seam_a_to_b [7.5..12.5] but outside core [9..11] -> no transition.
    assert_eq!(graph.evaluate_transition(0, [8.2, 0.0, 1.0]), None);

    // Step into seam_a_to_b core [9..11] -> transitions 0 -> 1, loads BSP 2, unloads BSP 0.
    let tr = graph
        .evaluate_transition(0, [10.0, 0.0, 1.0])
        .expect("0 -> 1 transition");
    assert_eq!(tr.from_zone, 0);
    assert_eq!(tr.to_zone, 1);
    assert_eq!(tr.seam_name, "seam_a_to_b");
    assert_eq!(tr.load_bsps, vec![2]);
    assert_eq!(tr.unload_bsps, vec![0]);

    // Now in zone 1: jitter back inside seam_a_to_b hysteresis [7.5..12.5] (even at 7.8 inside seam_b_to_a core!)
    // must keep zone 1 active because seam_a_to_b hysteresis suppresses bounce-back to 0.
    assert_eq!(graph.evaluate_transition(1, [10.0, 0.0, 1.0]), None);
    assert_eq!(graph.evaluate_transition(1, [7.8, 0.0, 1.0]), None);

    // Move clear of seam_a_to_b hysteresis (< 7.5) into seam_b_to_a core [6..8] -> transitions 1 -> 0.
    let back = graph
        .evaluate_transition(1, [7.0, 0.0, 1.0])
        .expect("1 -> 0 transition");
    assert_eq!(back.from_zone, 1);
    assert_eq!(back.to_zone, 0);
    assert_eq!(back.seam_name, "seam_b_to_a");
    assert_eq!(back.load_bsps, vec![0]);
    assert_eq!(back.unload_bsps, vec![2]);

    // Non-finite inputs are ignored safely.
    assert_eq!(graph.evaluate_transition(0, [f32::NAN, 0.0, 1.0]), None);
    assert_eq!(graph.evaluate_transition(0, [10.0, f32::INFINITY, 1.0]), None);
}

#[test]
fn runtime_spec_exports_ue_cm_y_reflected_bounds() {
    let graph = sample_zone_graph();
    let origin = [2.0, -3.0, 1.0];
    let spec = graph.to_runtime_spec(origin);

    assert_eq!(spec["units"], "ue_cm");
    assert!((spec["cm_per_wu"].as_f64().unwrap() - CM_PER_WU as f64).abs() < 1e-4);
    assert_eq!(spec["initial_zone_set"], 0);
    assert_eq!(spec["active_bsps"], serde_json::json!([0, 1]));

    let seam0 = &spec["seams"][0];
    let smin_y = seam0["bounds_min"][1].as_f64().unwrap();
    let smax_y = seam0["bounds_max"][1].as_f64().unwrap();
    assert!(smin_y < smax_y, "Y-reflected bounds must keep min < max");
    // Original seam bounds_min x=9, max x=11 relative to origin x=2 -> [7*304.8, 9*304.8]
    assert!((seam0["bounds_min"][0].as_f64().unwrap() - 7.0 * CM_PER_WU as f64).abs() < 1e-2);
    assert!((seam0["bounds_max"][0].as_f64().unwrap() - 9.0 * CM_PER_WU as f64).abs() < 1e-2);
    // Original seam y in [-4, 4] relative to origin y=-3 -> -(4 - -3) = -7 .. -(-4 - -3) = +1
    assert!((smin_y - (-7.0 * CM_PER_WU as f64)).abs() < 1e-2);
    assert!((smax_y - (1.0 * CM_PER_WU as f64)).abs() < 1e-2);
    assert!((seam0["hysteresis_cm"].as_f64().unwrap() - 1.5 * CM_PER_WU as f64).abs() < 1e-2);
}

#[test]
fn zone_graph_validate_rejects_malformed_inputs() {
    // 1. Empty zone_sets
    let mut g = sample_zone_graph();
    g.zone_sets.clear();
    assert!(g.validate().is_err());

    // 2. Empty zone set entry
    let mut g = sample_zone_graph();
    g.zone_sets[0].bsp_mask = 0;
    g.zone_sets[0].bsp_indices.clear();
    assert!(g.validate().is_err());

    // 3. Out-of-range BSP index
    let mut g = sample_zone_graph();
    g.zone_sets[0].bsp_indices.push(9);
    g.zone_sets[0].bsp_mask = 0;
    assert!(g.validate().is_err());

    // 4. Out-of-range initial_zone_set
    let mut g = sample_zone_graph();
    g.initial_zone_set = 42;
    assert!(g.validate().is_err());

    // 5. Non-finite BSP bounds
    let mut g = sample_zone_graph();
    g.bsps[0].bounds_min = Some([f32::NAN, 0.0, 0.0]);
    assert!(g.validate().is_err());

    // 6. Inverted seam bounds
    let mut g = sample_zone_graph();
    g.seams[0].bounds_min[0] = 20.0;
    assert!(g.validate().is_err());

    // 7. Negative hysteresis
    let mut g = sample_zone_graph();
    g.seams[0].hysteresis_wu = -0.5;
    assert!(g.validate().is_err());

    // 8. Out-of-range seam zone
    let mut g = sample_zone_graph();
    g.seams[0].to_zone = 7;
    assert!(g.validate().is_err());
}

fn sample_shell() -> Collision {
    let v = |x: f32, y: f32| Vertex {
        point: [x, y, 0.0],
        first_edge: -1,
    };
    let e = |start, end, forward, reverse, left, right| Edge {
        start,
        end,
        forward,
        reverse,
        left,
        right,
    };
    let s = |first_edge| Surface {
        plane: 0,
        first_edge,
        flags: 0,
        breakable: -1,
        material: 0,
    };
    Collision {
        planes: vec![Plane {
            n: [0.0, 0.0, 1.0],
            d: 0.0,
        }],
        surfaces: vec![s(0), s(3)],
        edges: vec![
            e(0, 1, 1, -1, 0, -1),
            e(1, 2, 2, -1, 0, -1),
            e(2, 0, 0, 3, 0, 1),
            e(2, 3, 4, -1, 1, -1),
            e(3, 0, 2, -1, 1, -1),
        ],
        vertices: vec![v(0.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(0.0, 1.0)],
        ..Default::default()
    }
}

fn sample_imported_pathfinding() -> ImportedPathfinding {
    // Two disconnected quads joined by an intersection link (links 3 & 7 -> joining link 8),
    // plus Jump, Climb, Flight, and Vehicle hints.
    ImportedPathfinding {
        vertices: vec![
            [0.0, 0.0, 0.0], // 0
            [1.0, 0.0, 0.0], // 1
            [1.0, 1.0, 0.0], // 2
            [0.0, 1.0, 0.0], // 3
            [1.0, 0.0, 0.0], // 4 (coincident seam)
            [2.0, 0.0, 0.0], // 5
            [2.0, 1.0, 0.0], // 6
            [1.0, 1.0, 0.0], // 7
        ],
        sectors: vec![
            ImportedSector {
                flags: SECTOR_FLOOR,
                ring: vec![
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    [1.0, 1.0, 0.0],
                    [0.0, 1.0, 0.0],
                ],
                hint_indices: vec![4], // Flight hint on sector 0
                surface_index: Some(0),
            },
            ImportedSector {
                flags: SECTOR_FLOOR,
                ring: vec![
                    [1.0, 0.0, 0.0],
                    [2.0, 0.0, 0.0],
                    [2.0, 1.0, 0.0],
                    [1.0, 1.0, 0.0],
                ],
                hint_indices: vec![3, 4], // Climb + shared Flight hint on sector 1
                surface_index: Some(1),
            },
        ],
        links: vec![
            // Sector 0 ring: 0->1->2->3->0 (links 0, 1, 2, 3)
            ImportedLink {
                v1: 0,
                v2: 1,
                flags: 0x80,
                left: 0,
                right: -1,
                hint_index: Some(2), // Jump hint
                is_vehicle: false,
            },
            ImportedLink {
                v1: 1,
                v2: 2,
                flags: LINK_INTERSECTION,
                left: 0,
                right: -1,
                hint_index: Some(0), // Intersection -> link 8
                is_vehicle: false,
            },
            ImportedLink {
                v1: 2,
                v2: 3,
                flags: 0x80,
                left: 0,
                right: -1,
                hint_index: None,
                is_vehicle: false,
            },
            ImportedLink {
                v1: 3,
                v2: 0,
                flags: 0x80,
                left: 0,
                right: -1,
                hint_index: None,
                is_vehicle: false,
            },
            // Sector 1 ring: 4->5->6->7->4 (links 4, 5, 6, 7)
            ImportedLink {
                v1: 4,
                v2: 5,
                flags: 0x80,
                left: 1,
                right: -1,
                hint_index: None,
                is_vehicle: false,
            },
            ImportedLink {
                v1: 5,
                v2: 6,
                flags: 0x80,
                left: 1,
                right: -1,
                hint_index: Some(5), // Vehicle hint
                is_vehicle: true,
            },
            ImportedLink {
                v1: 6,
                v2: 7,
                flags: 0x80,
                left: 1,
                right: -1,
                hint_index: None,
                is_vehicle: false,
            },
            ImportedLink {
                v1: 7,
                v2: 4,
                flags: LINK_INTERSECTION,
                left: 1,
                right: -1,
                hint_index: Some(1), // Intersection -> link 8
                is_vehicle: false,
            },
            // Joining link 8 (runs along link 1: 1->2, left=0, right=1)
            ImportedLink {
                v1: 1,
                v2: 2,
                flags: 0,
                left: 0,
                right: 1,
                hint_index: None,
                is_vehicle: false,
            },
        ],
        hints: vec![
            ImportedHint {
                kind: ImportedHintKind::Intersection,
                data: [8, 0, 0, 0],
                points: vec![],
            },
            ImportedHint {
                kind: ImportedHintKind::Intersection,
                data: [8, 0, 0, 0],
                points: vec![],
            },
            ImportedHint {
                kind: ImportedHintKind::Jump,
                data: [0, 1, 2, 0],
                points: vec![[0.5, 0.0, 0.0], [0.5, -1.0, 0.5]],
            },
            ImportedHint {
                kind: ImportedHintKind::Climb,
                data: [1, 0, 0, 0],
                points: vec![[1.5, 0.0, 0.0], [1.5, 0.0, 1.5]],
            },
            ImportedHint {
                kind: ImportedHintKind::Flight,
                data: [2, 0, 0, 0],
                points: vec![[1.0, 0.5, 4.0]],
            },
            ImportedHint {
                kind: ImportedHintKind::Vehicle,
                data: [3, 0, 0, 0],
                points: vec![[2.0, 0.5, 0.0]],
            },
        ],
        firing_positions: vec![ImportedFiringPosition {
            point: [0.5, 0.5, 0.0],
            normal: [0.0, 0.0, 1.0],
            area_index: Some(0),
            cluster_index: Some(0),
        }],
    }
}

#[test]
fn import_original_pathfinding_validates_and_preserves_hints() {
    let shell = sample_shell();
    let orig = sample_imported_pathfinding();

    let (pf, used_import) = build_or_import_pathfinding(&shell, Some(&orig)).expect("import ok");
    assert!(used_import);
    pf.check_limits().expect("limits");
    pf.check_rings().expect("rings");
    pf.check_hints().expect("hints");

    assert_eq!(pf.sectors.len(), 2);
    assert_eq!(pf.links.len(), 9);
    assert_eq!(pf.refs, vec![0, 1]);
    assert_eq!(pf.surface_sector, vec![Some(0), Some(1)]);
    assert_eq!(pf.component[0], pf.component[1]);
    assert_eq!(
        pf.hints.iter().filter(|h| h.kind == HINT_INTERSECTION).count(),
        2
    );
    assert!(pf.hints.iter().any(|h| h.kind == ImportedHintKind::Jump.hint_type_id()));
    assert!(pf.hints.iter().any(|h| h.kind == ImportedHintKind::Climb.hint_type_id()));
    assert!(pf.hints.iter().any(|h| h.kind == ImportedHintKind::Flight.hint_type_id()));
    assert!(pf.hints.iter().any(|h| h.kind == ImportedHintKind::Vehicle.hint_type_id()));

    // Verify hint type IDs cover all 7 variants cleanly.
    assert_eq!(ImportedHintKind::Intersection.hint_type_id(), 0);
    assert_eq!(ImportedHintKind::Jump.hint_type_id(), 1);
    assert_eq!(ImportedHintKind::Climb.hint_type_id(), 2);
    assert_eq!(ImportedHintKind::Well.hint_type_id(), 3);
    assert_eq!(ImportedHintKind::Flight.hint_type_id(), 4);
    assert_eq!(ImportedHintKind::Vehicle.hint_type_id(), 5);
    assert_eq!(ImportedHintKind::Hoist.hint_type_id(), 6);
}

#[test]
fn import_original_pathfinding_rejects_invalid_bounds_and_indices() {
    let shell = sample_shell();

    // Empty sectors
    let empty = ImportedPathfinding::default();
    assert!(import_original_pathfinding(&empty, &shell).is_err());

    // Fallback when None or empty
    let (pf_none, used_none) = build_or_import_pathfinding(&shell, None).expect("fallback none");
    assert!(!used_none);
    assert_eq!(pf_none.sectors.len(), 2);
    let (_, used_empty) =
        build_or_import_pathfinding(&shell, Some(&empty)).expect("fallback empty");
    assert!(!used_empty);

    // Non-finite vertex
    let mut bad = sample_imported_pathfinding();
    bad.vertices[0][0] = f32::NAN;
    assert!(import_original_pathfinding(&bad, &shell).is_err());

    // Out-of-range vertex index
    let mut bad = sample_imported_pathfinding();
    bad.links[0].v2 = 99;
    assert!(import_original_pathfinding(&bad, &shell).is_err());

    // Out-of-range surface index
    let mut bad = sample_imported_pathfinding();
    bad.sectors[0].surface_index = Some(42);
    assert!(import_original_pathfinding(&bad, &shell).is_err());

    // Out-of-range sector index
    let mut bad = sample_imported_pathfinding();
    bad.links[0].left = 5;
    assert!(import_original_pathfinding(&bad, &shell).is_err());

    // Open ring (drop link 3)
    let mut bad = sample_imported_pathfinding();
    bad.links[0].v1 = 1;
    bad.links[0].v2 = 1; // degenerate
    assert!(import_original_pathfinding(&bad, &shell).is_err());

    // Exceed INDEX_LIMIT vertices
    let mut bad = sample_imported_pathfinding();
    bad.vertices = vec![[0.0, 0.0, 0.0]; INDEX_LIMIT + 1];
    assert!(import_original_pathfinding(&bad, &shell).is_err());
}
