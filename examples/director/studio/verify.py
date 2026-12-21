"""UE 5.5 commandlet. Resolve Preview bindings and validate the fixed six-shot template."""

import unreal as u

root = "/Game/MJOLNIR/Director/Signal/"
assets = u.EditorAssetLibrary


def require(test, message):
    if not test:
        raise RuntimeError("Check Signal Studio. " + message)


def preview(level, scene, x):
    actors = u.get_editor_subsystem(u.EditorActorSubsystem)
    levels = u.get_editor_subsystem(u.LevelEditorSubsystem)
    require(
        levels.load_level("/Game/MJOLNIR/Director/" + level), "Cannot load " + level
    )
    players = [
        a for a in actors.get_all_level_actors() if isinstance(a, u.LevelSequenceActor)
    ]
    require(len(players) == 1, level + " needs one Level Sequence actor")
    actor = players[0]
    seq = actor.get_sequence()
    require(
        seq == assets.load_asset(root + "LS_" + scene), "Incorrect sequence in " + level
    )
    require(
        actor.get_editor_property("playback_settings").get_editor_property("auto_play"),
        "Turn on Auto Play in " + level,
    )
    data = actor.get_editor_property("binding_overrides").get_editor_property(
        "binding_data"
    )
    require(
        len(data) == 1 and data[0].get_editor_property("overrides_default"),
        "Missing Player override in " + level,
    )
    target = data[0].get_editor_property("object")
    require(
        target
        and target.get_actor_label() == "Player | Scale guide"
        and abs(target.get_actor_location().x - x) < 1,
        "Restore the scale guide in " + level,
    )
    stored = data[0].get_editor_property("object_binding_id")
    require(
        seq.resolve_binding_id(stored).get_name() == "Player",
        "Rebind Player in " + level,
    )
    u.log("STUDIO verified the Player override in " + level)


def check_scene(shot, length, suffix, mesh):
    name = "LS_" + shot + suffix
    seq = assets.load_asset(root + name)

    def check(test, detail):
        require(test, name + " / " + detail)

    check(isinstance(seq, u.LevelSequence), "Expected a Level Sequence")
    check(
        seq.find_meta_data_by_class(u.MovieSceneMetaData) is None,
        "Unexpected metadata in staged sequence",
    )
    film = shot != "Standby"
    rate = seq.get_display_rate()
    check(
        seq.get_playback_start() == 0
        and seq.get_playback_end() == length
        and rate.numerator == 30 * rate.denominator,
        f"Expected [0, {length}) at 30 fps",
    )
    cuts = [t for t in seq.get_tracks() if isinstance(t, u.MovieSceneCameraCutTrack)]
    waves = [t for t in seq.get_tracks() if isinstance(t, u.MovieSceneAudioTrack)]
    check(
        len(cuts) == len(waves) == int(film) and len(seq.get_tracks()) == 2 * int(film),
        "Expected one Camera Cuts and one Audio track in films and neither in Standby",
    )
    roles = {str(b.get_name()): b for b in seq.get_bindings()}
    check(
        len(roles) == len(seq.get_bindings())
        and "Relay" in roles
        and ("Player" in roles) == film,
        "Keep one Relay and one Player per film. Standby uses only Relay",
    )
    check(
        {str(b.get_name()) for b in seq.get_possessables()}
        == ({"Player"} if film else set()),
        "Player must be the only possessable in films",
    )
    check(
        isinstance(roles["Relay"].get_object_template(), u.SkeletalMeshActor),
        "Relay requires a skeletal mesh actor",
    )
    check(
        bool(
            roles["Relay"]
            .get_object_template()
            .skeletal_mesh_component.get_editor_property("skeletal_mesh_asset")
            == mesh
        ),
        "Relay mesh mismatch",
    )
    if film:
        check(not roles["Player"].get_tracks(), "Player must remain trackless")
        sections = waves[0].get_sections()
        check(
            len(sections) == 1
            and sections[0].get_start_frame() == 0
            and sections[0].get_end_frame() == length,
            "Keep a single full-length sound cue",
        )
        sound = sections[0].get_sound()
        check(
            sound == assets.load_asset(root + "S_" + shot)
            and abs(sound.get_editor_property("duration") - length / 30) < 0.02,
            "Wrong cue or duration",
        )
        sections = sorted(cuts[0].get_sections(), key=lambda c: c.get_start_frame())
        spans = [(s.get_start_frame(), s.get_end_frame()) for s in sections]
        check(
            spans == ([(0, 105), (105, 180)] if shot == "Arrival" else [(0, 150)]),
            "Restore the template camera cut boundaries",
        )
        for section in sections:
            camera = seq.resolve_binding_id(section.get_camera_binding_id())
            check(
                camera.is_valid()
                and isinstance(camera.get_object_template(), u.CameraActor),
                "Unresolved camera cut",
            )
            fov = camera.get_object_template().camera_component.get_editor_property(
                "field_of_view"
            )
            u.log(f"STUDIO {name} / {camera.get_name()} / {fov:.1f} deg")
    clip = assets.load_asset(root + "A_Relay" + ("B" if suffix else ""))
    check(
        clip
        and clip.get_editor_property("skeleton")
        == mesh.get_editor_property("skeleton"),
        "The take needs the Relay skeleton",
    )
    tracks = [
        t
        for t in roles["Relay"].get_tracks()
        if isinstance(t, u.MovieSceneSkeletalAnimationTrack)
    ]
    check(
        len(tracks) == 1 and len(tracks[0].get_sections()) == 1,
        "Relay requires one animation section",
    )
    section = tracks[0].get_sections()[0]
    check(
        (section.get_start_frame(), section.get_end_frame()) == (0, length),
        "Restore the animation section length",
    )
    params = section.get_editor_property("params")
    check(params.get_editor_property("animation") == clip, "Wrong animation clip")
    ticks = seq.get_tick_resolution()
    check(
        params.get_editor_property("start_frame_offset").value * ticks.denominator
        == {"Arrival": 0, "Standby": 6, "Departure": 8}[shot] * ticks.numerator,
        "Restore the source offset",
    )
    u.log("STUDIO verified " + name)


def verify():
    require(u.SystemLibrary.get_game_name() == "SignalStudio", "Expected SignalStudio")
    mesh = assets.load_asset(root + "Relay")
    require(
        mesh and len(mesh.get_editor_property("materials")) == 6,
        "Relay needs six material slots",
    )
    require(
        isinstance(assets.load_asset(root + "BP_Relay"), u.Blueprint),
        "Missing BP_Relay",
    )
    label = assets.load_asset(root + "PAL_Signal")
    require(
        label
        and label.get_editor_property("rules").get_editor_property("chunk_id") == 22051,
        "Restore chunk 22051 on PAL_Signal",
    )
    for suffix in ("", "_B"):
        for shot, frames in (("Arrival", 180), ("Standby", 60), ("Departure", 150)):
            check_scene(shot, frames, suffix, mesh)
    preview("Preview", "Arrival", -670)
    preview("Preview_Departure", "Departure", -177)
    u.log("STUDIO all six sequences and both stages passed")


verify()
