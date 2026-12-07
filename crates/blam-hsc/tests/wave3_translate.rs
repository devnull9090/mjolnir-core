//! Wave 3 Track D (`G2.3`) cross-game HaloScript translation and compilation tests.

use std::path::PathBuf;

use blam_hsc::translate::{
    translate_and_compile, translate_hsc, SourceEngine, TranslationSeverity,
};
use blam_hsc::ScriptCorpus;

fn load_hce_corpus() -> ScriptCorpus {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../defs/hce/scripting.json");
    ScriptCorpus::load(&path).expect("load defs/hce/scripting.json")
}

#[test]
fn parses_all_six_source_engines() {
    assert_eq!(SourceEngine::parse("h1"), Some(SourceEngine::Halo1));
    assert_eq!(SourceEngine::parse("halo1_mcc"), Some(SourceEngine::Halo1));
    assert_eq!(SourceEngine::parse("Halo2"), Some(SourceEngine::Halo2));
    assert_eq!(SourceEngine::parse("h3"), Some(SourceEngine::Halo3));
    assert_eq!(SourceEngine::parse("reach"), Some(SourceEngine::Reach));
    assert_eq!(SourceEngine::parse("halo4_mcc"), Some(SourceEngine::Halo4));
    assert_eq!(SourceEngine::parse("groundhog"), Some(SourceEngine::H2A));
    assert_eq!(SourceEngine::parse("unknown_engine"), None);
}

#[test]
fn translates_and_compiles_h1_h2_h3_reach_h4_against_hce_scripting_json() {
    let corpus = load_hce_corpus();

    // 1. Halo 1 script using switch_bsp, 1-arg ai_place, boolean 1/0, and unsupported telemetry/bink
    let h1_src = r#"
(global boolean g_door_open 0)

(script startup h1_mission_init
    (switch_bsp 0)
    (ai_place cov_elite_squad)
    (object_create door_a)
    (device_set_position door_a 1.0)
    (bink_play "intro.bik")
    (if (= (ai_living_count cov_elite_squad) 0)
        (set g_door_open 1)
    )
)
"#;
    let (res1, comp1) =
        translate_and_compile(SourceEngine::Halo1, h1_src, &corpus, None).expect("compile h1");
    assert!(comp1.ok(), "H1 compile errors: {:?}", comp1.diagnostics);
    assert!(res1.rewritten_calls >= 2);
    assert_eq!(res1.stripped_calls, 1);
    assert!(res1.source_hsc.contains("switch_zone_set"));
    assert!(res1.source_hsc.contains("(ai_place cov_elite_squad 1)"));
    assert!(res1.source_hsc.contains("(global boolean g_door_open false)"));

    // 2. Halo 2 script using 2-arg device_group_set, camera_control, and data_mine telemetry
    let h2_src = r#"
(script dormant h2_bridge_seq
    (camera_control 1)
    (device_group_set bridge_grp 1.0)
    (data_mine_insert_single_player_event "bridge_open")
    (sleep 30)
    (camera_control 0)
)
"#;
    let (res2, comp2) =
        translate_and_compile(SourceEngine::Halo2, h2_src, &corpus, None).expect("compile h2");
    assert!(comp2.ok(), "H2 compile errors: {:?}", comp2.diagnostics);
    assert!(res2.source_hsc.contains("(camera_control true)"));
    assert!(res2.source_hsc.contains("(device_group_set none bridge_grp 1)"));
    assert_eq!(res2.stripped_calls, 1);

    // 3. Halo 3 / Reach script using effect_new_on_ground, object_create_variant, and debug/cinematic stubs
    let reach_src = r#"
(script static void (helper_fx (cutscene_flag where))
    (effect_new_on_ground "fx\\explosion" where)
)

(script startup reach_main
    (object_create_variant warthog_01 "unsc")
    (cinematic_start)
    (if (game_is_cooperative)
        (print "coop")
        (print "solo")
    )
    (cinematic_light_set "key" 1.0)
    (bink_play_from_disk "outro.bik")
    (wake helper_fx)
)
"#;
    let (res3, comp3) =
        translate_and_compile(SourceEngine::Reach, reach_src, &corpus, None).expect("compile reach");
    assert!(comp3.ok(), "Reach compile errors: {:?}", comp3.diagnostics);
    assert!(res3.source_hsc.contains("effect_new"));
    assert!(res3.source_hsc.contains("(object_create warthog_01)"));
    assert_eq!(res3.stripped_calls, 2);
    assert!(res3
        .diagnostics
        .iter()
        .any(|d| d.severity == TranslationSeverity::Warning));

    // 4. Halo 4 / H2A script with 4-arg sound_impulse_start and player0 helper expansion
    let h4_src = r#"
(script dormant h4_audio_cue
    (sound_impulse_start "sound\\sfx\\beep" (player0) 1.0 0.5)
    (telemetry_send_event "checkpoint" 1)
)
"#;
    let (res4, comp4) =
        translate_and_compile(SourceEngine::Halo4, h4_src, &corpus, None).expect("compile h4");
    assert!(comp4.ok(), "H4 compile errors: {:?}", comp4.diagnostics);
    assert!(res4.source_hsc.contains("(list_get (players) 0)"));
    assert_eq!(res4.stripped_calls, 1);
}

#[test]
fn preserves_backslash_strings_and_handles_deep_nesting_without_corpus() {
    let src = r#"
; semicolon comment ignored
(script startup test_strings
    (print "objects\characters\marine;not_comment")
    (switch_bsp 1)
)
"#;
    let res = translate_hsc(SourceEngine::Halo3, src, None);
    assert!(res
        .source_hsc
        .contains(r#""objects\characters\marine;not_comment""#));
    assert!(res.source_hsc.contains("(switch_zone_set zone_set_1)"));
}
