"""Compare the Lua static text binder with the real UMG widget builders."""

from collections import defaultdict
import runpy
import shutil
import subprocess
import sys
import unittest
from unittest.mock import patch

if __package__:
    from .test_menu_catalog import GENERATOR, Layout, PAGES, Stub, builders
else:
    from test_menu_catalog import GENERATOR, Layout, PAGES, Stub, builders


SCREENS = {page: spec[0] for page, spec in PAGES.items() if page != "armory"}
WARFARE = {"tactical": "build_pwr_tactical_map.py", "warfare": "build_pwr_warfare_zones.py"}
SCREENS.update(WARFARE)
SCREENS.update(chat="build_chat", feed="build_kill_feed", scoreboard="build_scoreboard", podium="build_podium")


class TextLayout(Layout):
    def __init__(self):
        super().__init__()
        self.labels = {}

    def add_widget(self, bp, cls, name, parent):
        w = super().add_widget(bp, cls, name, parent)

        def record(prop, value):
            if prop in {"text", "hint_text"}:
                self.labels[name] = prop, value

        w.set_editor_property = record
        w.set_text = lambda value: record("text", value)
        return w


def bindings():
    # Run WidgetText.bind with a sentinel as the original text. Every field
    # accepts the write, including those shared by multiple screens.
    lua = r"""
    local L = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
    L.language = "test"
    L.english = function() return function() return "before" end end
    FText = function(value) return value end
    local bind = dofile("mods/MJOLNIRCore/Scripts/WidgetText.lua")(L)
    for _, page in ipairs(arg) do
        local function field(_, name)
            local function send(prop)
                return function(_, value)
                    io.write(page, "\t", name, "\t", prop, "\t", value, "\0")
                end
            end
            return {
                IsValid = function() return true end,
                GetText = function() return { ToString = function() return "before" end } end,
                SetText = send("text"), SetHintText = send("hint_text"),
            }
        end
        bind(setmetatable({}, { __index = field }), page)
    end
    """
    result = subprocess.run([shutil.which("lua5.4") or "lua", "-", *SCREENS],
                            input=lua, encoding="utf8", capture_output=True, check=True)
    labels = defaultdict(dict)
    for row in result.stdout.rstrip("\0").split("\0"):
        page, field, prop, value = row.split("\t", 3)
        if field in labels[page]:
            raise AssertionError(f"{page}.{field} bound more than once")
        labels[page][field] = prop, value
    return labels


def draw(module, page, builder):
    layout = module["ui"] = TextLayout()
    if page in WARFARE:
        # These builders run at module scope. Unreal asset and editor calls
        # all resolve to the same recording stub, including texture imports.
        module["unreal"].MjolnirUIBuilderLibrary = layout
        with patch.dict(sys.modules, unreal=module["unreal"]):
            runpy.run_path(str(GENERATOR.with_name(builder)))
        return layout
    args = (defaultdict(Stub),) if page in {"gametype", "postgame", "feed", "podium"} else ()
    module[builder](*args)
    return layout


def runtime_fields(page, module):
    # Keep exceptions specific to the screen and widget. New alphabetic
    # labels need a binding or a runtime painter, even on an existing panel.
    fields = set()
    if page in PAGES:
        # navigation.lua writes keycaps and BuildLine writes the version.
        fields.update({"HintKey0", "HintKey1", "HintKey2", "Watermark"})
    if page == "lobby":
        fields.add("Status")  # Fallback visible only when Lua fails to start.
    elif page == "theater":
        # theater_browser.lua redraws these for the selected film and filters.
        fields.update({"CountLabel", "EmptyTitle", "EmptyBody", "DetailMode", "DetailTitle", "Status"})
        fields.update(f"FilmRow{i}Code" for i in range(module["THEATER_BROWSER_ROWS"]))
    elif page == "feed":
        fields.add("Watermark")
    elif page == "chat":
        fields.update({"ChatHint", "ChatRulesKeys"})  # Active input device.
    elif page == "podium":
        fields.update({"SkipKey", "ScoresKey", "BrandTitle"})  # Keycaps and MJOLNIR CORE.
    elif page == "tactical":
        # Live telemetry, compass, zoom, site markers and device controls.
        fields.update({"LiveStatus", "North", "RedScore", "BlueScore", "CloseHint", "Scale"})
        fields.update(f"Site{i}" for i in range(3))
        fields.update(f"GridCol{i}" for i in range(5))
        fields.update(f"LegendText{i}" for i in range(1, 5))  # Vehicle names.
    elif page == "warfare":
        fields.update(f"Zone{i}Letter" for i in range(3))  # A, B, C.
    return fields


class TestWidgetLocalization(unittest.TestCase):
    def test_widget_defaults(self):
        module, bound = builders(), bindings()
        ue = module["unreal"]
        ue.Text = str
        types = {"text": (ue.TextBlock,), "hint_text": (ue.EditableTextBox, ue.MultiLineEditableTextBox)}
        module["CHROME"] = defaultdict(Stub, module["CHROME"])
        for page, builder in SCREENS.items():
            with self.subTest(page=page):
                layout = draw(module, page, builder)
                # The binder compares cooked text against the English fallback
                # before painting it. A changed default can silently skip a field.
                for field, expected in bound[page].items():
                    self.assertEqual(layout.labels.get(field), expected, f"{page}.{field}")
                    self.assertIn(layout.widgets[field][0], types[expected[0]], f"{page}.{field}")
                dynamic = runtime_fields(page, module)
                missing = {name: text for name, (_, text) in layout.labels.items()
                           if name not in bound[page] and name not in dynamic and any(c.isalpha() for c in text)}
                self.assertFalse(missing, f"Unbound English on {page}: {missing}")
        print(f"Compared {sum(map(len, bound.values()))} localized fields on {len(SCREENS)} screens")


if __name__ == "__main__":
    unittest.main()
