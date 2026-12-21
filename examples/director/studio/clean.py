"""UE 5.5 commandlet. Strip editor authorship from a *staged copy* of Signal Studio."""

import os
from pathlib import Path

import unreal as u


def run():
    project = Path(
        u.Paths.convert_relative_path_to_full(u.Paths.project_dir())
    ).resolve()
    if (
        u.SystemLibrary.get_game_name() != "SignalStudio"
        or project != Path(os.environ["SIGNAL_CLEAN_COPY"]).resolve()
    ):
        raise RuntimeError("Run on the staged Signal Studio copy only")
    assets = u.EditorAssetLibrary
    root = "/Game/MJOLNIR/Director/Signal/"
    for suffix in ("", "_B"):
        for title in ("Arrival", "Standby", "Departure"):
            seq = assets.load_asset(root + "LS_" + title + suffix)
            if not isinstance(seq, u.LevelSequence):
                raise TypeError("Missing sequence " + title + suffix)
            seq.remove_meta_data_by_class(u.MovieSceneMetaData)
            if seq.find_meta_data_by_class(u.MovieSceneMetaData) is not None:
                raise RuntimeError("Sequence metadata removal failed")
            if not assets.save_loaded_asset(seq, False):
                raise RuntimeError("Could not save " + seq.get_name())
            u.log("SIGNAL author removed from " + seq.get_name())
    # The sample is an empty class. Remove the unused event placeholders
    # supplied by the editor from this copy of the class.
    relay = assets.load_asset(root + "BP_Relay")
    u.BlueprintEditorLibrary.remove_unused_nodes(relay)
    u.BlueprintEditorLibrary.compile_blueprint(relay)
    if not assets.save_loaded_asset(relay, False):
        raise RuntimeError("Could not save BP_Relay")
    u.log("SIGNAL clean editor assets saved")


run()
