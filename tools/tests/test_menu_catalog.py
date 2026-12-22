"""Compare real MJ_Event bindings with the keyboard/gamepad focus catalog.

Run the screen builders against a recording substitute for the UE editor.
No Unreal install, cooked packages or game assets are needed.
"""
from pathlib import Path
import ast
import shutil
import subprocess
import unittest

GENERATOR = Path("unreal/MJOLNIRMaterials/Scripts/build_mjolnir_ui.py")
PAGES = {
    "lobby": ("build_lobby", "card", "report"),
    "mapselect": ("build_map_select",),
    "gametype": ("build_game_type_select",),
    "settings": ("build_game_settings",),
    "findgames": ("build_find_games",),
    "theater": ("build_theater_browser",),
    "postgame": ("build_post_game", "report"),
    "download": ("build_map_download",),
    "armory": ("build_armory", "name", "share", "confirm"),
}
CATALOGS = "mods/MJOLNIRLobby/Scripts/menu_actions.lua", "mods/MJOLNIRArmory/Scripts/pages.lua"
# Dragging the Spartan is mouse-only: a controller turns it with the triggers
# and zooms with the right stick (PAD in the Armory's pages.lua).
MOUSE_ONLY = {"armory": {"Grab"}}
# Clicking outside a dialog is intentionally mouse-only.
BACKDROPS = {"PlayerCardBackdrop", "ReportBackdrop", "SharePanelBackdrop", "ConfirmPanelBackdrop"}


class Stub:
    """Allow the editor's style and layout calls without rendering anything."""
    def __getattr__(self, _name):
        return self

    def __call__(self, *args, **kwargs):
        return self


class Layout(Stub):
    def __init__(self):
        self.widgets = {}
        self.events = {}

    def add_widget(self, bp, cls, name, parent):
        self.widgets[name] = cls, parent
        w = Stub()
        w.get_name = lambda: name
        return w

    def bind_event_to_function(self, bp, name, delegate, target, event):
        if target == "MJ_Event":
            self.events[name, delegate] = event
        return True

    def ancestors(self, key):
        while key:
            key = self.widgets[key][1]
            yield key


def builders():
    # Keep declarations and constants only. Never execute the editor's
    # import/build sequence or load the actual unreal module.
    tree = ast.parse(GENERATOR.read_text(encoding="utf8"))
    tree.body = [n for n in tree.body if isinstance(n, ast.FunctionDef)
                 or (isinstance(n, ast.Assign) and not isinstance(n.value, ast.Call))]
    ue = Stub()
    ue.Button, ue.EditableTextBox, ue.MultiLineEditableTextBox = object(), object(), object()
    ue.Slider, ue.TextBlock = object(), object()
    module = {"unreal": ue}
    exec(compile(tree, str(GENERATOR), "exec"), module)
    module["CHROME"].update(EyeOpen=Stub(), EyeShut=Stub())
    return module


def catalog():
    script = r"""
    for page, groups in pairs(dofile(CATALOG)) do
        for _, group in ipairs(groups) do
            for _, s in ipairs(group) do
                print(page, s.key, s.action or "", s.preview or "", s.leave or "", s.parent or "", s.scroll or "")
            end
        end
    end
    """
    rows = []
    for path in CATALOGS:
        result = subprocess.run([shutil.which("lua5.4") or "lua", "-"], input=script.replace("CATALOG", f'"{path}"'),
                                text=True, capture_output=True, check=True)
        rows += [row.split("\t") for row in result.stdout.splitlines()]
    return rows


class TestMenuCatalog(unittest.TestCase):
    def test_in_match_controls(self):
        module = builders()
        ue = module["unreal"]

        def draw(builder, *args):
            layout = module["ui"] = Layout()
            module[builder](*args)
            return layout

        def check_fields(layout, cls, *names):
            for name in names:
                self.assertIs(layout.widgets[name][0], cls, name)

        # The runtime keyboard and the mixer's inert focus target are
        # attached to the screen's root without modifying the UI package.
        chat = draw("build_chat")
        self.assertIn("Root", chat.widgets)
        self.assertEqual(chat.events, {
            ("ChatRulesAccept", "OnClicked"): "chat_accept",
            ("ChatRulesDecline", "OnClicked"): "chat_decline",
        })
        check_fields(chat, ue.EditableTextBox, "ChatInput")
        check_fields(chat, ue.TextBlock, "ChatHint", "ChatRulesKeys")
        mixer = draw("build_sound_mixer")
        self.assertIn("Root", mixer.widgets)
        self.assertEqual(mixer.events, {(key, "OnClicked"): key.lower() for key in ("Prev", "Next", "Reset", "Done")})
        self.assertEqual({name for name, (cls, _) in mixer.widgets.items() if cls is ue.Slider},
                         {f"Row{i}Slider" for i in range(12)})
        check_fields(mixer, ue.TextBlock, "Hint", "PageLine", *(f"Row{i}Value" for i in range(12)))
        check_fields(draw("build_scoreboard"), ue.TextBlock, "BoardHint")

        theater = draw("build_theater_hud")
        self.assertEqual([label for _, label in module["THEATER_CONTROLS"]],
                         ["PREV BOOKMARK", "NEXT BOOKMARK", "SPEED", "PAUSE", "CAMERA", "SHARE", "HIDE HUD"])
        check_fields(theater, ue.TextBlock, "Control3Act", *(f"Control{i}Key" for i in range(7)))
        forge = draw("build_forge_hud", {"Mark": Stub(), "Reticle": Stub()})
        for group, size in (("Target", 3), ("Control", 6), ("PaletteHint", 2)):
            for i in range(size):
                check_fields(forge, ue.TextBlock, f"{group}{i}Key", f"{group}{i}Act")

    def test_bindings(self):
        module, entries = builders(), catalog()
        ue = module["unreal"]
        count = 0
        for page, (builder, *dialogs) in PAGES.items():
            with self.subTest(page=page):
                layout = module["ui"] = Layout()
                args = ({},) if page in {"gametype", "postgame", "armory"} else ()
                module[builder](*args)
                # Each keyboard/controller pair is rewritten in place as
                # the active device changes. Older packages may omit one.
                for i in range(6 if page == "armory" else 3 if page in {"lobby", "theater"} else 2):
                    for prefix in ("HintKey", "HintAct"):
                        self.assertIs(layout.widgets[f"{prefix}{i}"][0], ue.TextBlock)
                seen = set()
                for kind, key, action, preview, leave, parent, scroll in entries:
                    if kind != page and kind not in dialogs:
                        continue
                    self.assertNotIn(key, seen)
                    seen.add(key)
                    self.assertIn(key, layout.widgets)
                    if action:
                        self.assertIs(layout.widgets[key][0], ue.Button, key)
                        self.assertEqual(layout.events.get((key, "OnClicked")), action, key)
                    else:
                        self.assertIn(layout.widgets[key][0], (ue.EditableTextBox, ue.MultiLineEditableTextBox), key)
                    for target in (parent, scroll):
                        if target:
                            self.assertIn(target, layout.ancestors(key), key)
                    for event in (preview, leave):
                        if event:
                            self.assertIn(event, layout.events.values(), key)
                interactive = {k for k, (cls, _) in layout.widgets.items()
                               if cls in (ue.Button, ue.EditableTextBox, ue.MultiLineEditableTextBox)}
                self.assertEqual(seen, interactive - BACKDROPS - MOUSE_ONLY.get(page, set()))
                count += len(seen)
        print(f"Menu catalog matches {count} controls across {len(PAGES)} screens")


if __name__ == "__main__":
    unittest.main()
