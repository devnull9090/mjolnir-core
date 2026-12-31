"""Build MJOLNIR's own widgets: real Widget Blueprints the game loads from our
container, instead of buttons slipped into its shipped screens.

    powershell -File tools/ue/editor_cmd.ps1 -Script Scripts/build_mjolnir_ui.py

Writes, under /Game/MJOLNIR/UI:
  WBP_MJOLNIRHello   the first test: a message and an OK button.
                     SetMessage(Text) sets the message; clicking OK calls
                     MJ_Event("hello_clicked"), an empty function Lua hooks.
  WBP_MJOLNIRKillFeed    the multiplayer kill feed (rows with the game's weapon
                         silhouettes and our glyphs), medal callouts, the
                         respawn countdown and the match score bars
  Icons/T_MJHud_*        the HUD's glyphs (tools/ue/draw_hud_icons.py)
  WBP_MJOLNIRScoreboard  the multiplayer scoreboard
  WBP_MJOLNIRLobby       the host's lobby (MJOLNIRLobby): map, game type,
                         players, START GAME
  WBP_MJOLNIRMapSelect   map search, the map list, a map's details and its
                         game types as tiles
  WBP_MJOLNIRGameTypeSelect  the current map's supported modes, with icons,
                         descriptions and an explicit SELECT / BACK choice
  WBP_MJOLNIRFindGames   public games from the hub: filter chips, a sortable
                         server table, a game's details, JOIN, QUICK JOIN
  WBP_MJOLNIRPostGame    after a match: the final standings and the vote on
                         the next game (MJOLNIRLobby), and the panel that
                         reports a player (docs/player_identity.md)
  WBP_MJOLNIRMapDownload a map this PC does not have: its hub screenshot and
                         details, DOWNLOAD, and the download's progress
                         (docs/live_map_install.md)
  WBP_MJOLNIRChat        match chat: the lines above the kill feed and the
                         box you type in (MJOLNIRHud Scripts/chat.lua)
  WBP_MJOLNIRSoundMixer  the level's sounds with a slider each, over the
                         match (MJOLNIRLevelLoader Scripts/mixer.lua)
                     Both are layout only: MJOLNIRHud fills their text blocks
                     from Lua (`w.Line0:SetText(FText(...))`).
  WBP_MJOLNIRArmory      the Armory (mods/MJOLNIRArmory, docs/armory.md): the
                         player's Spartan, and the armor, helmets, weapon
                         skins and looks to dress it in
  WBP_MJOLNIRPodium      after a match, over the stage its best three stand on:
                         the brand, who won, three nameplates, the countdown
                         (MJOLNIRHud Scripts/podium.lua)
  PodiumUI/T_MJPodiumUI_*  its pictures (tools/ue/draw_podium_art.py)
  Brand/T_MJBrand_Logo   the MJOLNIR CORE emblem at the top right of every
                         menu screen (tools/ue/brand_logo.py)
  PAL_MJOLNIR_UI    the label that puts the folder in chunk 984
                     (pakchunk984-MJOLNIRUI).
  WBP_MJOLNIRForge  the Forge HUD (mods/MJOLNIRForge), in /Game/MJOLNIR/ForgeUI
                     with its glyphs; PAL_MJOLNIR_ForgeUI puts that folder in
                     chunk 980 (pakchunk980-MJOLNIRFORGEUI).

The widget tree and graph nodes come from the MjolnirUIBuilder editor plugin
(Python can create a Widget Blueprint but not edit either). Only stock UMG
classes are used: their property layouts match the game's fork, while
CommonUI's button and text classes, and every scene component, do not
(docs/custom_ui.md).
"""
import os
import struct
import zlib

import unreal

ROOT = "/Game/MJOLNIR/UI"
CHUNK = 984

ui = unreal.MjolnirUIBuilderLibrary
eal = unreal.EditorAssetLibrary
assets = unreal.AssetToolsHelpers.get_asset_tools()


def fail(why):
    unreal.log_error(f"MJOLNIR UI: {why}")
    raise RuntimeError(why)


def widget(bp, cls, name, parent=""):
    w = ui.add_widget(bp, cls, name, parent)
    if w is None:
        fail(f"could not add {name}")
    return w


def text_style(block, text, size, color=(1.0, 1.0, 1.0, 1.0), face="Regular"):
    block.set_editor_property("text", unreal.Text(text))
    font = block.get_editor_property("font")
    font.set_editor_property("size", size)
    font.set_editor_property("typeface_font_name", face)
    block.set_editor_property("font", font)
    block.set_editor_property("color_and_opacity", unreal.SlateColor(unreal.LinearColor(*color)))


def build_hello():
    name = "WBP_MJOLNIRHello"
    if eal.does_asset_exist(f"{ROOT}/{name}"):
        eal.delete_asset(f"{ROOT}/{name}")
    bp = ui.create_widget_blueprint(ROOT, name, None)
    if bp is None:
        fail(f"could not create {name}")

    widget(bp, unreal.CanvasPanel, "Root")
    panel = widget(bp, unreal.Border, "Panel", "Root")
    panel.set_editor_property("brush_color", unreal.LinearColor(0.0, 0.02, 0.05, 0.75))
    panel.set_editor_property("padding", unreal.Margin(24, 16, 24, 16))
    slot = panel.get_editor_property("slot")
    slot.set_anchors(unreal.Anchors(minimum=unreal.Vector2D(0.5, 0.15), maximum=unreal.Vector2D(0.5, 0.15)))
    slot.set_alignment(unreal.Vector2D(0.5, 0.0))
    slot.set_auto_size(True)

    widget(bp, unreal.VerticalBox, "Stack", "Panel")
    text_style(widget(bp, unreal.TextBlock, "Message", "Stack"), "MJOLNIR UI", 28, (0.55, 0.85, 1.0, 1.0))
    ok = widget(bp, unreal.Button, "Ok", "Stack")
    ok.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
    text_style(widget(bp, unreal.TextBlock, "OkLabel", "Ok"), "OK", 20, (0.05, 0.05, 0.05, 1.0))

    if not ui.compile_widget(bp):
        fail(f"{name} does not compile (widget tree)")
    if not ui.add_string_function(bp, "MJ_Event", "Name", ""):
        fail("MJ_Event")
    if not ui.add_string_function(bp, "SetMessage", "Text", "Message"):
        fail("SetMessage")
    if not ui.bind_event_to_function(bp, "Ok", "OnClicked", "MJ_Event", "hello_clicked"):
        fail("Ok.OnClicked")
    if not ui.compile_widget(bp):
        fail(f"{name} does not compile")
    eal.save_loaded_asset(bp)
    unreal.log(f"MJOLNIR UI: {ROOT}/{name} built")


def fresh_widget(name, parent=None, root=None):
    root = root or ROOT
    if eal.does_asset_exist(f"{root}/{name}"):
        eal.delete_asset(f"{root}/{name}")
    bp = ui.create_widget_blueprint(root, name, parent)
    if bp is None:
        fail(f"could not create {name}")
    return bp


def hud_root(bp):
    """A full-screen canvas the mouse passes through: HUD widgets never take
    clicks or focus from the game."""
    return screen_canvas(bp, interactive=False)


def screen_canvas(bp, interactive=True):
    """One design space, fitted to any viewport (including 4:3 and ultrawide).
    Pixel widths and anchored columns must scale together, not overlap at 720p.
    The game's animated frontend remains visible behind the composition."""
    viewport = widget(bp, unreal.CanvasPanel, "Viewport")
    viewport.set_visibility(unreal.SlateVisibility.SELF_HIT_TEST_INVISIBLE if interactive
                            else unreal.SlateVisibility.HIT_TEST_INVISIBLE)
    fit = widget(bp, unreal.ScaleBox, "Fit", "Viewport")
    stretch(fit)
    fit.set_stretch(unreal.Stretch.SCALE_TO_FIT)
    sized(bp, "Design", "Fit", width=2560, height=1440)
    return widget(bp, unreal.CanvasPanel, "Root", "Design")


def place(w, anchor, alignment, offset=(0.0, 0.0)):
    slot = w.get_editor_property("slot")
    slot.set_anchors(unreal.Anchors(minimum=unreal.Vector2D(*anchor), maximum=unreal.Vector2D(*anchor)))
    slot.set_alignment(unreal.Vector2D(*alignment))
    slot.set_position(unreal.Vector2D(*offset))
    slot.set_auto_size(True)


def shadowed(block):
    block.set_shadow_offset(unreal.Vector2D(2.5, 2.5))
    block.set_shadow_color_and_opacity(unreal.LinearColor(0.0, 0.0, 0.0, 0.85))


def watermark(bp, menu=False):
    """Keep the HUD centered. Menu controls own the left of the footer."""
    line = widget(bp, unreal.TextBlock, "Watermark", "Root")
    if menu:
        place(line, (0.94, 1.0), (1.0, 1.0), (0.0, -23.0))
    else:
        place(line, (0.5, 1.0), (0.5, 1.0), (0.0, -10.0))
    text_style(line, "MJOLNIR MULTIPLAYER", 14, (0.62, 0.74, 0.82, 0.65))
    line.set_editor_property("justification", unreal.TextJustify.CENTER)
    shadowed(line)
    line.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)


def finish(bp, name, root=None):
    if not ui.compile_widget(bp):
        fail(f"{name} does not compile")
    eal.save_loaded_asset(bp)
    unreal.log(f"MJOLNIR UI: {root or ROOT}/{name} built")


# The HUD's own glyphs (tools/ue/draw_hud_icons.py): white silhouettes the
# kill feed tints, imported as T_MJHud_<Name> under ICON_ROOT. The game's
# weapon silhouettes are not copied: MJOLNIRHud draws the game's own, through
# the game's icon material, at runtime.
ICON_ROOT = f"{ROOT}/Icons"


def import_hud_icons(art="HudIcons", root=ICON_ROOT, prefix="T_MJHud_", mips=False):
    src = os.path.join(unreal.Paths.convert_relative_path_to_full(unreal.Paths.project_dir()), "Art", art)
    names = sorted(os.path.splitext(f)[0] for f in os.listdir(src) if f.lower().endswith(".png"))
    tasks = []
    for n in names:
        task = unreal.AssetImportTask()
        task.set_editor_property("filename", os.path.join(src, n + ".png"))
        task.set_editor_property("destination_path", root)
        task.set_editor_property("destination_name", prefix + n)
        task.set_editor_property("replace_existing", True)
        task.set_editor_property("automated", True)
        task.set_editor_property("save", False)
        tasks.append(task)
    assets.import_asset_tasks(tasks)
    icons = {}
    for n in names:
        tex = eal.load_asset(f"{root}/{prefix}{n}.{prefix}{n}")
        if not tex:
            fail(f"icon {n} did not import")
        tex.set_editor_property("compression_settings", unreal.TextureCompressionSettings.TC_EDITOR_ICON)
        tex.set_editor_property("lod_group", unreal.TextureGroup.TEXTUREGROUP_UI)
        # The emblem and the rotating waypoint shrink well below their
        # source size at 720p. Prefilter their edges for small viewports.
        use_mips = mips or (art == "UIChrome" and n == "WaypointArrow")
        tex.set_editor_property("mip_gen_settings", unreal.TextureMipGenSettings.TMGS_SIMPLE_AVERAGE if use_mips
                                else unreal.TextureMipGenSettings.TMGS_NO_MIPMAPS)
        tex.set_editor_property("never_stream", True)
        tex.set_editor_property("srgb", True)
        eal.save_loaded_asset(tex)
        icons[n] = tex
    unreal.log(f"MJOLNIR UI: {len(icons)} icons under {root}")
    return icons


def rounded(border, radius, color, padding=0):
    """A Border drawn as a rounded box of `color`."""
    brush = border.get_editor_property("background")
    brush.set_editor_property("draw_as", unreal.SlateBrushDrawType.ROUNDED_BOX)
    brush.set_editor_property("resource_object", None)
    outline = brush.get_editor_property("outline_settings")
    outline.set_editor_property("corner_radii", unreal.Vector4(radius, radius, radius, radius))
    outline.set_editor_property("rounding_type", unreal.SlateBrushRoundingType.FIXED_RADIUS)
    outline.set_editor_property("width", 0.0)
    brush.set_editor_property("outline_settings", outline)
    border.set_editor_property("background", brush)
    border.set_editor_property("brush_color", unreal.LinearColor(*color))
    margin = unreal.Margin(*padding) if isinstance(padding, (tuple, list)) else unreal.Margin(padding, padding, padding, padding)
    border.set_editor_property("padding", margin)
    return border


def icon_box(bp, name, parent, width, height, collapsed=True):
    """An Image `<name>` in a SizeBox `<name>Box` of width x height. MJOLNIRHud
    sets the box's width to the picture's aspect for weapons."""
    box = sized(bp, name + "Box", parent, width=width, height=height)
    middle(box)
    widget(bp, unreal.Image, name, box.get_name())
    if collapsed:
        box.set_visibility(unreal.SlateVisibility.COLLAPSED)
    return box


def hidden_text(block):
    block.set_visibility(unreal.SlateVisibility.COLLAPSED)
    return block


# The kill feed: a pool of FEED_ROWS rows, newest at the bottom, at the left
# of the screen above the motion tracker. Every row sits at the same anchor;
# MJOLNIRHud stacks them with render translations and animates them in, up
# and out (Scripts/feed.lua), so a row never snaps when another leaves.
#
#   FeedEdge<i>        rounded Border: a gold rim when the line names you
#    FeedRow<i>        rounded Border: the row's dark fill
#     FeedAccent<i>    the coloured bar at the row's left edge
#     FeedGlyph<i>     an event's glyph (joined, left, a medal ...)
#     FeedLeadAvatar<i> the killer's hub avatar, round (hidden without one)
#     FeedLead<i>      the killer, or the player the line is about
#     FeedWeapon<i>    the weapon, the game's own silhouette, facing the victim
#     FeedMod<i>       headshot, splatter, stuck ...
#     FeedTailAvatar<i> the victim's hub avatar
#     FeedTail<i>      the victim, or what happened
#     FeedNote<i>      a quiet extra: a weapon with no picture, "x2" ...
#
# Also: Callout, the local player's medals in the middle of the screen
# (DOUBLE KILL); RespawnBox, the respawn countdown; MatchScore, the match's
# score as two bars filling toward the score to win, with the clock between.
FEED_ROWS = 7
FEED_ROW_HEIGHT = 40
SCORE_TRACK = (224, 22)  # tools/ue/draw_ui_chrome.py, including the glow
SCORE_INSET = 3  # MJOLNIRHud animates 218 units between the two ends.
SCORE_INK = (0.3636, 0.8412, 0.9288, 1.0)  # CU5 ammo and grenade counters
FEED_FILL = (0.012, 0.03, 0.045, 0.70)
FEED_AVATAR = 28


def round_image(image, size):
    """An Image drawn as a circle with a faint rim: a player's hub avatar,
    which Lua sets with SetBrushFromTexture (the draw type stays)."""
    brush = image.get_editor_property("brush")
    brush.set_editor_property("draw_as", unreal.SlateBrushDrawType.ROUNDED_BOX)
    outline = brush.get_editor_property("outline_settings")
    outline.set_editor_property("corner_radii", unreal.Vector4(size / 2, size / 2, size / 2, size / 2))
    outline.set_editor_property("rounding_type", unreal.SlateBrushRoundingType.HALF_HEIGHT_RADIUS)
    outline.set_editor_property("width", 1.5)
    outline.set_editor_property("color", unreal.SlateColor(unreal.LinearColor(1.0, 1.0, 1.0, 0.45)))
    brush.set_editor_property("outline_settings", outline)
    image.set_editor_property("brush", brush)


def feed_row(bp, i):
    edge = widget(bp, unreal.Border, f"FeedEdge{i}", "Root")
    rounded(edge, 8, (1.0, 0.80, 0.35, 0.0), padding=2)
    place(edge, (0.018, 0.79), (0.0, 1.0))
    edge.set_visibility(unreal.SlateVisibility.COLLAPSED)
    row = widget(bp, unreal.Border, f"FeedRow{i}", edge.get_name())
    rounded(row, 6, FEED_FILL)
    sized(bp, f"FeedRowSize{i}", row.get_name(), height=FEED_ROW_HEIGHT)
    widget(bp, unreal.HorizontalBox, f"FeedRowBox{i}", f"FeedRowSize{i}")
    accent = sized(bp, f"FeedAccentSize{i}", f"FeedRowBox{i}", width=4)
    accent.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
    rounded(widget(bp, unreal.Border, f"FeedAccent{i}", accent.get_name()), 2, (0.46, 0.79, 0.94, 1.0))
    cols = widget(bp, unreal.HorizontalBox, f"FeedCols{i}", f"FeedRowBox{i}")
    cols.get_editor_property("slot").set_padding(unreal.Margin(12, 0, 16, 0))
    cols.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_CENTER)
    glyph = icon_box(bp, f"FeedGlyph{i}", cols.get_name(), 26, 26)
    glyph.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 10, 0))
    face = icon_box(bp, f"FeedLeadAvatar{i}", cols.get_name(), FEED_AVATAR, FEED_AVATAR)
    face.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 8, 0))
    round_image(face.get_content(), FEED_AVATAR)
    lead = widget(bp, unreal.TextBlock, f"FeedLead{i}", cols.get_name())
    text_style(lead, "", 22, WHITE, "Bold")
    middle(lead)
    weapon = icon_box(bp, f"FeedWeapon{i}", cols.get_name(), 80, 28)
    weapon.get_editor_property("slot").set_padding(unreal.Margin(14, 0, 6, 0))
    mod = icon_box(bp, f"FeedMod{i}", cols.get_name(), 24, 24)
    mod.get_editor_property("slot").set_padding(unreal.Margin(2, 0, 4, 0))
    face = icon_box(bp, f"FeedTailAvatar{i}", cols.get_name(), FEED_AVATAR, FEED_AVATAR)
    face.get_editor_property("slot").set_padding(unreal.Margin(8, 0, 0, 0))
    round_image(face.get_content(), FEED_AVATAR)
    tail = widget(bp, unreal.TextBlock, f"FeedTail{i}", cols.get_name())
    text_style(tail, "", 22, WHITE, "Bold")
    middle(tail)
    tail.get_editor_property("slot").set_padding(unreal.Margin(8, 0, 0, 0))
    note = hidden_text(widget(bp, unreal.TextBlock, f"FeedNote{i}", cols.get_name()))
    text_style(note, "", 17, GREY)
    note.get_editor_property("slot").set_padding(unreal.Margin(10, 0, 0, 0))
    middle(note)


def score_shadow(block):
    """Keep each glyph readable over terrain without a panel across the visor."""
    block.set_shadow_offset(unreal.Vector2D(0.75, 0.75))
    block.set_shadow_color_and_opacity(unreal.LinearColor(0, 0, 0, 0.85))
    font = block.get_editor_property("font")
    outline = font.get_editor_property("outline_settings")
    outline.set_editor_property("outline_size", 1)
    outline.set_editor_property("outline_color", unreal.LinearColor(0.003, 0.012, 0.026, 0.80))
    font.set_editor_property("outline_settings", outline)
    block.set_editor_property("font", font)


def score_meter(bp, parent, side, color):
    """Clip a fixed-size, mirrored fill so the bevel and highlight never stretch."""
    left = side == "Left"
    prefix = f"Score{side}"
    width, height = SCORE_TRACK
    track = sized(bp, prefix + "Track", parent, width=width, height=height)
    frame = widget(bp, unreal.Overlay, prefix + "Frame", track.get_name())
    back = widget(bp, unreal.Image, prefix + "Back", frame.get_name())
    back.set_brush_from_texture(CHROME["ScoreRail"], False)
    lane = widget(bp, unreal.HorizontalBox, prefix + "Lane", frame.get_name())
    for child in (back, lane):
        overlay_slot(child, unreal.HorizontalAlignment.H_ALIGN_FILL, unreal.VerticalAlignment.V_ALIGN_FILL)
    lane.get_editor_property("slot").set_padding(unreal.Margin(SCORE_INSET, 0, SCORE_INSET, 0))
    if left:
        fill(widget(bp, unreal.Spacer, prefix + "Space", lane.get_name()), 1)
    bar = widget(bp, unreal.SizeBox, prefix + "Fill", lane.get_name())
    bar.set_width_override(0)
    bar.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
    bar.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
    if not left:
        fill(widget(bp, unreal.Spacer, prefix + "Space", lane.get_name()), 1)

    mask = widget(bp, unreal.CanvasPanel, prefix + "Mask", bar.get_name())
    accent = widget(bp, unreal.Border, prefix + "Accent", mask.get_name())
    accent.set_editor_property("background", image_brush(CHROME["ScoreEnergy"]))
    accent.set_editor_property("brush_color", unreal.LinearColor(*color))
    tip = widget(bp, unreal.Image, prefix + "Tip", mask.get_name())
    tip.set_brush_from_texture(CHROME["ScoreTip"], False)
    tip.set_render_opacity(0)
    inside = 1 if left else 0
    for child, edge, x, size in ((accent, inside, SCORE_INSET if left else -SCORE_INSET, SCORE_TRACK),
                                 (tip, 1 - inside, 0, (20, 14))):
        place(child, (edge, 0.5), (edge, 0.5), (x, 0))
        slot = child.get_editor_property("slot")
        slot.set_auto_size(False)
        slot.set_size(unreal.Vector2D(*size))
    if left:
        for child in (back, accent, tip):
            child.set_render_scale(unreal.Vector2D(-1, 1))

    # Lua places the divisions once for the current score limit.
    for i in range(1, 5):
        tick = sized(bp, prefix + f"Tick{i}", frame.get_name(), width=4, height=16)
        overlay_slot(tick, unreal.HorizontalAlignment.H_ALIGN_CENTER, unreal.VerticalAlignment.V_ALIGN_CENTER)
        image = widget(bp, unreal.Image, prefix + f"Mark{i}", tick.get_name())
        image.set_brush_from_texture(CHROME["ScoreTick"], False)
        tick.set_visibility(unreal.SlateVisibility.COLLAPSED)


def score_side(bp, side, color, label):
    """A fixed width per side keeps both scores still as the portrait loads.
    The two progress lines grow outwards from the target."""
    left = side == "Left"
    column = sized(bp, f"Score{side}Size", "ScoreRow", width=SCORE_TRACK[0])
    middle(column)
    stack = widget(bp, unreal.VerticalBox, f"Score{side}Stack", column.get_name())
    line = widget(bp, unreal.HorizontalBox, f"Score{side}Line", stack.get_name())
    for part in (("Label", "Value") if left else ("Value", "Label")):
        block = widget(bp, unreal.TextBlock, f"Score{side}{part}", line.get_name())
        middle(block)
        if part == "Label":
            fill(block, 1)
            text_style(block, label, 17, color, "Bold")
            block.get_editor_property("slot").set_padding(unreal.Margin(6 if left else 0, 0, 0 if left else 6, 0))
            block.set_editor_property("justification", unreal.TextJustify.LEFT if left else unreal.TextJustify.RIGHT)
            block.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        else:
            text_style(block, "0", 31, SCORE_INK, "Regular")
            pad = unreal.Margin(10, 0, 0, 0) if left else unreal.Margin(0, 0, 10, 0)
            block.get_editor_property("slot").set_padding(pad)
        score_shadow(block)
    if not left:
        portrait = icon_box(bp, "ScoreLeaderAvatar", line.get_name(), 36, 36)
        portrait.get_editor_property("slot").set_padding(unreal.Margin(10, 0, 0, 0))
        round_image(portrait.get_content(), 36)

    score_meter(bp, stack.get_name(), side, color)


def build_kill_feed(icons):
    name = "WBP_MJOLNIRKillFeed"
    bp = fresh_widget(name)
    hud_root(bp)

    # The glyphs, so they cook with the widget and are loaded with it; Lua
    # finds them by path (T_MJHud_<Name>) and never shows the palette.
    palette = widget(bp, unreal.HorizontalBox, "IconPalette", "Root")
    place(palette, (0.0, 0.0), (0.0, 0.0))
    palette.set_visibility(unreal.SlateVisibility.COLLAPSED)
    for n, tex in icons.items():
        image = widget(bp, unreal.Image, f"Icon{n}", palette.get_name())
        image.set_brush_from_texture(tex, False)

    for i in range(FEED_ROWS):
        feed_row(bp, i)

    callout = widget(bp, unreal.VerticalBox, "Callout", "Root")
    place(callout, (0.5, 0.25), (0.5, 0.5))
    callout.set_visibility(unreal.SlateVisibility.COLLAPSED)
    mark = icon_box(bp, "CalloutIcon", callout.get_name(), 64, 64, collapsed=False)
    mark.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
    title = widget(bp, unreal.TextBlock, "CalloutTitle", callout.get_name())
    text_style(title, "", 50, WHITE, "Bold")
    title.set_editor_property("justification", unreal.TextJustify.CENTER)
    shadowed(title)
    gap(title, top=6)
    sub = widget(bp, unreal.TextBlock, "CalloutSub", callout.get_name())
    text_style(sub, "", 21, (0.80, 0.90, 1.0, 1.0))
    sub.set_editor_property("justification", unreal.TextJustify.CENTER)
    shadowed(sub)

    respawn = widget(bp, unreal.VerticalBox, "RespawnBox", "Root")
    place(respawn, (0.5, 0.36), (0.5, 0.5))
    respawn.set_visibility(unreal.SlateVisibility.COLLAPSED)
    caption = widget(bp, unreal.TextBlock, "RespawnLabel", respawn.get_name())
    text_style(caption, "RESPAWN IN", 22, ACCENT, "Bold")
    caption.set_editor_property("justification", unreal.TextJustify.CENTER)
    shadowed(caption)
    count = widget(bp, unreal.TextBlock, "Respawn", respawn.get_name())
    text_style(count, "", 84, WHITE, "Bold")
    count.set_editor_property("justification", unreal.TextJustify.CENTER)
    shadowed(count)

    # Keep the default inset compatible with old HUD scripts.
    # ScoreStrip.setup detects ScoreLeftTip and lowers the taller meter.
    strip = rounded(widget(bp, unreal.Border, "MatchScore", "Root"),
                    0, (0, 0, 0, 0), (20, 6, 20, 10))
    place(strip, (0.5, 1.0), (0.5, 1.0), (0.0, -64.0))
    widget(bp, unreal.HorizontalBox, "ScoreRow", strip.get_name())
    score_side(bp, "Left", RED, "RED")
    mid = sized(bp, "ScoreMidSize", "ScoreRow", width=128)
    middle(mid)
    mid.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 0, 10))
    widget(bp, unreal.VerticalBox, "ScoreMid", mid.get_name())
    # The round clock (a time limit from the host's game settings); MJOLNIRHud
    # fills it and hides it when there is no limit.
    clock = widget(bp, unreal.TextBlock, "MatchClock", "ScoreMid")
    text_style(clock, "", 20, SCORE_INK, "Regular")
    clock.set_editor_property("justification", unreal.TextJustify.CENTER)
    clock.set_visibility(unreal.SlateVisibility.COLLAPSED)
    score_shadow(clock)
    target = widget(bp, unreal.HorizontalBox, "ScoreTargetLine", "ScoreMid")
    target.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
    caption = widget(bp, unreal.TextBlock, "ScoreTargetLabel", target.get_name())
    text_style(caption, "TO", 15, (0.24, 0.68, 0.80, 0.94), "Regular")
    caption.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 8, 0))
    value = widget(bp, unreal.TextBlock, "ScoreTarget", target.get_name())
    text_style(value, "0", 17, SCORE_INK, "Regular")
    for block in (caption, value):
        middle(block)
        score_shadow(block)
    score_side(bp, "Right", BLUE, "BLUE")
    watermark(bp)
    finish(bp, name)


# The scoreboard: a title, a subtitle (the score to win, or the team scores),
# a header and SCORE_ROWS player rows of name, score, kills, assists and deaths.
# MJOLNIRHud fills it, sorted, and hides the rows it does not use.
SCORE_ROWS = 19  # sixteen players and up to three team headings
SCORE_AVATAR = 36
COLUMNS = (("Name", "PLAYER", 5.0, unreal.TextJustify.LEFT),
           ("Score", "SCORE", 1.5, unreal.TextJustify.CENTER),
           ("Kills", "KILLS", 1.5, unreal.TextJustify.CENTER),
           ("Assists", "ASSISTS", 1.5, unreal.TextJustify.CENTER),
           ("Deaths", "DEATHS", 1.5, unreal.TextJustify.CENTER))


def columns(bp, parent, suffix, size, header, avatar=0, extra=()):
    # A separate marker preserves the player's name and makes the local row
    # identifiable even without colour vision.
    marker_size = sized(bp, f"MarkerSize{suffix}", parent, width=66)
    marker = widget(bp, unreal.TextBlock, f"Marker{suffix}", marker_size.get_name())
    text_style(marker, "", 16, GOLD)
    marker.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_CENTER)
    if avatar:
        # The player's hub (Discord) avatar, `Avatar<i>`, which Lua gives the
        # cached picture (docs/player_identity.md). Hidden, not collapsed, so
        # a row without one keeps its name in line with the rest; the header
        # keeps the same space empty.
        box = sized(bp, f"AvatarSize{suffix}", parent, width=avatar, height=avatar)
        box.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 14, 0))
        box.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_CENTER)
        if not header:
            image = widget(bp, unreal.Image, f"Avatar{suffix}", box.get_name())
            image.set_visibility(unreal.SlateVisibility.HIDDEN)
    for key, title, fill, justify in COLUMNS + tuple(extra):
        cell = widget(bp, unreal.TextBlock, f"{key}{suffix}", parent)
        text_style(cell, title if header else "", size,
                   (0.55, 0.85, 1.0, 1.0) if header else (1.0, 1.0, 1.0, 1.0))
        cell.set_editor_property("justification", justify)
        cell.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        if key == "Name":
            cell.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
        cell.get_editor_property("slot").set_size(unreal.SlateChildSize(fill, unreal.SlateSizeRule.FILL))


def build_scoreboard():
    name = "WBP_MJOLNIRScoreboard"
    bp = fresh_widget(name)
    hud_root(bp)
    frame = panel(bp, "Panel", "Root", alpha=0.94, padding=(36, 28, 36, 28))
    place(frame, (0.5, 0.49), (0.5, 0.5))
    sized(bp, "Size", "Panel", width=1540)
    widget(bp, unreal.VerticalBox, "Stack", "Size")
    top_rule(bp, "BoardTopRule", "Stack")
    kicker = widget(bp, unreal.TextBlock, "BoardLabel", "Stack")
    text_style(kicker, "MULTIPLAYER  /  MATCH STANDINGS", 18, ACCENT)
    gap(kicker, top=4, bottom=12)
    title = widget(bp, unreal.TextBlock, "Title", "Stack")
    text_style(title, "SLAYER", 44, WHITE)
    title.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.MIDDLE_ELLIPSIS)
    title.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
    subtitle = widget(bp, unreal.TextBlock, "Subtitle", "Stack")
    text_style(subtitle, "", 21, GREY)
    gap(subtitle, top=6, bottom=24)
    header = widget(bp, unreal.HorizontalBox, "Header", "Stack")
    header.get_editor_property("slot").set_padding(unreal.Margin(16, 0, 16, 10))
    columns(bp, "Header", "H", 18, True, avatar=SCORE_AVATAR)
    for i in range(SCORE_ROWS):
        row = widget(bp, unreal.Border, f"Row{i}", "Stack")
        row.set_editor_property("padding", unreal.Margin(0))
        row.set_visibility(unreal.SlateVisibility.COLLAPSED)
        widget(bp, unreal.HorizontalBox, f"RowLayout{i}", f"Row{i}")
        sized(bp, f"StripeSize{i}", f"RowLayout{i}", width=3)
        widget(bp, unreal.Border, f"Stripe{i}", f"StripeSize{i}")
        content = widget(bp, unreal.HorizontalBox, f"Cols{i}", f"RowLayout{i}")
        content.get_editor_property("slot").set_size(unreal.SlateChildSize(1, unreal.SlateSizeRule.FILL))
        content.get_editor_property("slot").set_padding(unreal.Margin(13, 5, 16, 5))
        columns(bp, f"Cols{i}", str(i), 26, False, avatar=SCORE_AVATAR)
    gap(rule(bp, "BoardBottomRule", "Stack", LINE), top=20, bottom=14)
    foot = widget(bp, unreal.HorizontalBox, "BoardFooter", "Stack")
    count = widget(bp, unreal.TextBlock, "PlayerCount", foot.get_name())
    text_style(count, "", 17, GREY)
    count.get_editor_property("slot").set_size(unreal.SlateChildSize(1, unreal.SlateSizeRule.FILL))
    text_style(widget(bp, unreal.TextBlock, "BoardHint", "BoardFooter"), "RELEASE TAB / VIEW TO RETURN", 17, GREY)
    finish(bp, name)


# --- Menu screens ------------------------------------------------------------
#
# Screens are CommonActivatableWidgets, pushed by MJOLNIRLobby onto the game's
# own menu stack (the UI layout's ContentStack): the stack hides the screen
# beneath, and Back (Escape, the gamepad's B) pops ours, as on any shipped
# screen. Every button's click calls MJ_Event(<event>), which Lua hooks;
# map buttons also call MJ_Event("hover:<i>") when hovered.

ACCENT = (0.46, 0.79, 0.94, 1.0)
WHITE = (0.88, 0.95, 1.0, 1.0)
GREY = (0.46, 0.61, 0.70, 1.0)
GOLD = (1.0, 0.80, 0.35, 1.0)
LINE = (0.24, 0.49, 0.63, 0.45)
RED = (1.0, 0.32, 0.28, 1.0)
BLUE = (0.3, 0.65, 1.0, 1.0)
MAP_BUTTONS = 80
GAME_TYPE_BUTTONS = 7     # the families in MJOLNIRLobby's modes.lua, Forge among them
GAME_TYPE_VARIANTS = 5    # room for the largest family (Race has 4)
ROSTER_ROWS = 16
ROSTER_AVATAR = 32
GAME_ROWS = 40


def stretch(w):
    slot = w.get_editor_property("slot")
    slot.set_anchors(unreal.Anchors(minimum=unreal.Vector2D(0, 0), maximum=unreal.Vector2D(1, 1)))
    slot.set_offsets(unreal.Margin(0, 0, 0, 0))


def sized(bp, name, parent, width=None, height=None):
    box = widget(bp, unreal.SizeBox, name, parent)
    if width:
        box.set_width_override(width)
    if height:
        box.set_height_override(height)
    return box


# UNSC glass chrome textures (tools/ue/draw_ui_chrome.py), imported as
# T_MJChrome_<Name> under /Game/MJOLNIR/UI/Chrome. Menu audio uses the game's
# own native HaloAudioUISound assets at runtime (mods/MJOLNIRLobby/Scripts/ui_polish.lua).
CHROME = {}


def box_brush(tex, margin=(0.16, 0.16, 0.16, 0.16), tint=(1.0, 1.0, 1.0, 1.0)):
    brush = unreal.SlateBrush()
    brush.set_editor_property("resource_object", tex)
    brush.set_editor_property("draw_as", unreal.SlateBrushDrawType.BOX)
    brush.set_editor_property("margin", unreal.Margin(*margin))
    brush.set_editor_property("tint_color", unreal.SlateColor(unreal.LinearColor(*tint)))
    return brush


def image_brush(tex, tint=(1.0, 1.0, 1.0, 1.0)):
    brush = unreal.SlateBrush()
    brush.set_editor_property("resource_object", tex)
    brush.set_editor_property("draw_as", unreal.SlateBrushDrawType.IMAGE)
    brush.set_editor_property("tint_color", unreal.SlateColor(unreal.LinearColor(*tint)))
    return brush


def panel(bp, name, parent, alpha=0.78, padding=(32, 28, 32, 28), glass=True, modal=False):
    border = widget(bp, unreal.Border, name, parent)
    key = "PanelModal" if (modal and CHROME.get("PanelModal")) else "PanelGlass"
    if glass and CHROME.get(key):
        border.set_editor_property("background", box_brush(CHROME[key], (0.14, 0.14, 0.14, 0.14)))
        border.set_editor_property("brush_color", unreal.LinearColor(1.0, 1.0, 1.0, 1.0 if modal else min(1.0, alpha + 0.14)))
    else:
        border.set_editor_property("brush_color", unreal.LinearColor(0.005, 0.018, 0.03, alpha))
    border.set_editor_property("padding", unreal.Margin(*padding))
    return border


def top_rule(bp, name, parent, color=ACCENT, height=2):
    """Keep legacy top-of-panel accent rule names in the tree, collapsed when
    PanelGlass already provides the luminous cyan top hairline & L-brackets."""
    box = rule(bp, name, parent, color, height)
    if CHROME.get("PanelGlass"):
        box.set_visibility(unreal.SlateVisibility.COLLAPSED)
    return box


def wrapped(block):
    block.set_editor_property("auto_wrap_text", True)


def gap(w, top=0, bottom=0):
    w.get_editor_property("slot").set_padding(unreal.Margin(0, top, 0, bottom))


def rule(bp, name, parent, color=LINE, height=1, fade=False):
    box = sized(bp, name, parent, height=height)
    line = widget(bp, unreal.Border, name + "Ink", name)
    if fade and CHROME.get("HeaderRuleFade"):
        line.set_editor_property("background", image_brush(CHROME["HeaderRuleFade"]))
        line.set_editor_property("brush_color", unreal.LinearColor(1.0, 1.0, 1.0, 1.0))
    else:
        line.set_editor_property("brush_color", unreal.LinearColor(*color))
    line.set_editor_property("padding", unreal.Margin(0))
    return box


def chrome_button_style(button, idle_key, hover_key, press_key, padding=(36, 16, 36, 16),
                        margin=(0.09, 0.22, 0.09, 0.22), disabled_key="BtnDisabled", disabled_tint=None):
    """Apply 9-slice Halo UNSC chrome button brushes. `disabled_key` is the
    texture a disabled button draws, tinted by `disabled_tint` when given: it
    must be one drawn as far in from its edges as the others, or the button
    changes size as it is disabled."""
    style = button.get_editor_property("widget_style")
    for state, key in (("normal", idle_key), ("hovered", hover_key), ("pressed", press_key)):
        tex = CHROME.get(key)
        if tex:
            style.set_editor_property(state, box_brush(tex, margin))
    tex = CHROME.get(disabled_key)
    if tex:
        style.set_editor_property("disabled", box_brush(tex, margin, tint=disabled_tint or (1.0, 1.0, 1.0, 1.0)))
    style.set_editor_property("normal_padding", unreal.Margin(*padding))
    style.set_editor_property("pressed_padding",
                              unreal.Margin(padding[0], padding[1] + 1, padding[2], max(0, padding[3] - 1)))
    button.set_editor_property("widget_style", style)


def row_button_style(button, padding=(20, 10, 20, 10)):
    """Flush 9-slice UNSC cyan glass chrome for list rows, variant tiles, filter
    chips and compact steppers (no protruding pips, lights up cleanly under
    Lua's SetBackgroundColor selection multiplier)."""
    if CHROME.get("RowCyanIdle"):
        # Disabled, a row is its own idle panel dimmed: BtnDisabled is drawn
        # 7 in from the sides, a row 2, so a disabled step (the plus at the
        # most players) stood 5 short of the buttons around it.
        chrome_button_style(button, "RowCyanIdle", "RowCyanHover", "RowCyanPress",
                            padding=padding, margin=(0.06, 0.16, 0.06, 0.16),
                            disabled_key="RowCyanIdle", disabled_tint=(0.55, 0.6, 0.65, 0.5))
        return
    flat_style(button, (0.025, 0.06, 0.09, 0.42), (0.12, 0.32, 0.43, 0.8),
               (0.20, 0.48, 0.60, 0.95), padding=padding)


def button_style(button, primary=False, padding=(36, 16, 36, 16)):
    if CHROME.get("BtnCyanIdle"):
        if primary:
            chrome_button_style(button, "BtnGoldIdle", "BtnGoldHover", "BtnGoldPress", padding=padding)
        else:
            chrome_button_style(button, "BtnCyanIdle", "BtnCyanHover", "BtnCyanPress", padding=padding)
        return
    style = button.get_editor_property("widget_style")
    for state, rgba in (("normal", (0.025, 0.06, 0.09, 0.28)), ("hovered", (0.12, 0.32, 0.43, 0.8)),
                        ("pressed", (0.20, 0.48, 0.60, 0.95)), ("disabled", (0.03, 0.04, 0.05, 0.35))):
        brush = style.get_editor_property(state)
        brush.set_editor_property("resource_object", None)
        brush.set_editor_property("draw_as", unreal.SlateBrushDrawType.IMAGE)
        brush.set_editor_property("tint_color", unreal.SlateColor(unreal.LinearColor(*rgba)))
        style.set_editor_property(state, brush)
    style.set_editor_property("normal_padding", unreal.Margin(*padding))
    style.set_editor_property("pressed_padding", unreal.Margin(padding[0], padding[1] + 1, padding[2], max(0, padding[3] - 1)))
    button.set_editor_property("widget_style", style)


def menu_button(bp, name, label, parent, size=30, events=None, align="left", padding=(36, 16, 36, 16),
                suffix="Label"):
    """A button with a text label (`<name>Label`, or another `suffix`), styled with
    Halo UNSC glass and twin focus pips (Spartan gold for primary actions)."""
    primary = name in ("Start", "Select", "Join", "Download", "ReportSend", "PlayFilm",
                       "Equip", "ApplyLook", "NameOk", "SharePost", "ConfirmYes")
    button = widget(bp, unreal.Button, name, parent)
    button_style(button, primary=primary, padding=padding)
    block = widget(bp, unreal.TextBlock, f"{name}{suffix}", name)
    text_style(block, label, size, GOLD if primary else WHITE)
    h_align = (unreal.HorizontalAlignment.H_ALIGN_CENTER if align == "center"
               else unreal.HorizontalAlignment.H_ALIGN_LEFT)
    block.get_editor_property("slot").set_horizontal_alignment(h_align)
    if events is not None:
        events += [(name, "OnHovered", f"btn_hover:{name}"), (name, "OnUnhovered", f"btn_unhover:{name}")]
    return button


def medallion(bp, name, parent, padding=16):
    """A circular Halo concentric cyan tech medallion backing a mode icon or countdown clock."""
    border = widget(bp, unreal.Border, name, parent)
    if CHROME.get("MedallionRing"):
        border.set_editor_property("background", image_brush(CHROME["MedallionRing"]))
        border.set_editor_property("brush_color", unreal.LinearColor(1.0, 1.0, 1.0, 1.0))
        margin = unreal.Margin(*padding) if isinstance(padding, (tuple, list)) else unreal.Margin(padding, padding, padding, padding)
        border.set_editor_property("padding", margin)
    else:
        rounded(border, 85, (0.06, 0.16, 0.22, 0.60), padding=padding)
    return border


def bind_events(bp, events):
    """events: (widget name, delegate, MJ_Event argument)."""
    for name, delegate, argument in events:
        if not ui.bind_event_to_function(bp, name, delegate, "MJ_Event", argument):
            fail(f"{name}.{delegate}")


# The MJOLNIR CORE emblem (tools/ue/brand_logo.py), imported before the
# screens are built: T_MJBrand_<Name> under /Game/MJOLNIR/UI/Brand.
BRAND = {}
BRAND_LOGO = 190   # the emblem's side at the top right of every menu screen
DISCORD = (0.345, 0.396, 0.949)   # Discord's own blurple, for its button


def screen_header(bp, title, subtitle, discord=False, shade=True, line=840):
    """The screen's title at the top left, and at the top right `Brand`:
    the MJOLNIR CORE emblem (`Logo`, in the button `LogoButton`, whose click
    is MJ_Event("logo"): finish_screen binds it), with `discord` the lobby's
    JOIN THE DISCORD button (`Discord`, collapsed until MJOLNIRLobby shows
    it and writes its link in `DiscordLink`; its click is
    MJ_Event("discord")) beside it. The emblem's button is HitTestInvisible
    until MJOLNIRLobby makes it clickable, so an older one, which opens
    nothing, shows no button. Every right-hand panel starts below 0.25,
    under the emblem. `shade` darkens the whole screen behind the panels; the
    Armory, whose own picture is there, goes without. `line` is the width of
    the rule under the title."""
    if shade:
        dark = widget(bp, unreal.Border, "Shade", "Root")
        dark.set_editor_property("brush_color", unreal.LinearColor(0.0, 0.008, 0.02, 0.40))
        stretch(dark)
    head = widget(bp, unreal.VerticalBox, "Header", "Root")
    place(head, (0.06, 0.07), (0.0, 0.0))
    text_style(widget(bp, unreal.TextBlock, "Subtitle", "Header"), subtitle + "  /  MJOLNIR", 20, ACCENT)
    heading = widget(bp, unreal.TextBlock, "Title", "Header")
    text_style(heading, title, 72, WHITE)
    gap(heading, top=10, bottom=18)
    sized(bp, "HeaderRuleWidth", "Header", width=line)
    rule(bp, "HeaderRule", "HeaderRuleWidth", ACCENT, 10, fade=True)
    brand = widget(bp, unreal.HorizontalBox, "Brand", "Root")
    place(brand, (0.94, 0.045), (1.0, 0.0))
    if discord:
        button = widget(bp, unreal.Button, "Discord", brand.get_name())
        if CHROME.get("BtnDiscordIdle"):
            chrome_button_style(button, "BtnDiscordIdle", "BtnDiscordHover", "BtnDiscordPress",
                                padding=(26, 13, 28, 13), margin=(0.06, 0.16, 0.06, 0.16))
        else:
            flat_style(button, (*DISCORD, 0.30), (*DISCORD, 0.65), (*DISCORD, 0.9), padding=(26, 14, 28, 14))
        button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 28, 0))
        middle(button)
        button.set_visibility(unreal.SlateVisibility.COLLAPSED)
        words = widget(bp, unreal.VerticalBox, "DiscordWords", button.get_name())
        text_style(widget(bp, unreal.TextBlock, "DiscordLabel", words.get_name()), "JOIN THE DISCORD", 22, WHITE)
        link = widget(bp, unreal.TextBlock, "DiscordLink", words.get_name())
        text_style(link, "", 16, (0.78, 0.81, 1.0, 1.0))
        gap(link, top=4)
    # A round glow behind the emblem while the mouse is on it.
    button = widget(bp, unreal.Button, "LogoButton", brand.get_name())
    rounded_style(button, BRAND_LOGO / 2 + 8, (0, 0, 0, 0), (*ACCENT[:3], 0.16), (*ACCENT[:3], 0.3),
                  padding=(8, 8, 8, 8))
    middle(button)
    button.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)
    logo = sized(bp, "LogoSize", button.get_name(), width=BRAND_LOGO, height=BRAND_LOGO)
    unpadded(logo)
    image = widget(bp, unreal.Image, "Logo", logo.get_name())
    if BRAND.get("Logo"):
        image.set_brush_from_texture(BRAND["Logo"], False)
    image.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)


def footer(bp, hints=(), width=2250, height=None):
    """The status line, `width` wide and cut off at `height` if given, and the
    bar of key hints under it. A hint with no key starts collapsed: a spare
    one for Lua to fill."""
    foot = sized(bp, "FooterSize", "Root", width=width, height=height)
    place(foot, (0.06, 0.884), (0, 0))
    widget(bp, unreal.VerticalBox, "Footer", "FooterSize")
    gap(rule(bp, "FooterRule", "Footer"), bottom=12)
    status = widget(bp, unreal.TextBlock, "Status", "Footer")
    text_style(status, "", 20, (0.62, 0.76, 0.85, 1.0))
    wrapped(status)
    if height:
        fill(status, 1)
        cut_short(status)

    # Full-width native-style bottom hotkey bar matching Halo Campaign Evolved's main menu.
    bar_wrap = sized(bp, "FooterBarWrap", "Root", width=2560, height=66)
    place(bar_wrap, (0.0, 1.0), (0.0, 1.0), (0.0, 0.0))
    bar = widget(bp, unreal.Border, "FooterBar", bar_wrap.get_name())
    if CHROME.get("FooterBar"):
        bar.set_editor_property("background", box_brush(CHROME["FooterBar"], (0.05, 0.15, 0.05, 0.15)))
        bar.set_editor_property("brush_color", unreal.LinearColor(1.0, 1.0, 1.0, 1.0))
    else:
        bar.set_editor_property("brush_color", unreal.LinearColor(0.005, 0.018, 0.03, 0.85))
    bar.set_editor_property("padding", unreal.Margin(154, 0, 154, 0))
    row = widget(bp, unreal.HorizontalBox, "FooterBarRow", bar.get_name())
    row.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_CENTER)
    for idx, (key, action) in enumerate(hints):
        chip = widget(bp, unreal.HorizontalBox, f"Hint{idx}", row.get_name())
        chip.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 34, 0))
        middle(chip)
        if not key:
            chip.set_visibility(unreal.SlateVisibility.COLLAPSED)
        cap = widget(bp, unreal.Border, f"HintCap{idx}", chip.get_name())
        if CHROME.get("Keycap"):
            cap.set_editor_property("background", box_brush(CHROME["Keycap"], (0.20, 0.25, 0.20, 0.25)))
            cap.set_editor_property("brush_color", unreal.LinearColor(1.0, 1.0, 1.0, 1.0))
        else:
            rounded(cap, 4, (0.04, 0.11, 0.17, 0.85))
        cap.set_editor_property("padding", unreal.Margin(12, 4, 12, 4))
        middle(cap)
        ktxt = widget(bp, unreal.TextBlock, f"HintKey{idx}", cap.get_name())
        text_style(ktxt, key, 15, ACCENT, "Bold")
        act = widget(bp, unreal.TextBlock, f"HintAct{idx}", chip.get_name())
        text_style(act, action, 16, WHITE)
        act.get_editor_property("slot").set_padding(unreal.Margin(10, 0, 0, 0))
        middle(act)
    watermark(bp, menu=True)
    return status


def finish_screen(bp, name):
    # Every menu screen's emblem (screen_header) opens the hub's site.
    if not ui.bind_event_to_function(bp, "LogoButton", "OnClicked", "MJ_Event", "logo"):
        fail(f"{name}: LogoButton.OnClicked")
    if not ui.compile_widget(bp):
        fail(f"{name} does not compile")
    # Back pops the screen off the stack (CommonActivatableWidget's default
    # back action deactivates it).
    cdo = unreal.get_default_object(bp.generated_class())
    cdo.set_editor_property("is_back_handler", True)
    eal.save_loaded_asset(bp)
    unreal.log(f"MJOLNIR UI: {ROOT}/{name} built")


def max_players_row(bp, parent):
    """The host's MAX PLAYERS: - and + either side of the number, which also
    steps up when clicked (MJOLNIRLobby wraps it from 16 to the fewest). Lua
    sets MaxPlayersValue, enables the steps and shows the row to the host
    only. Returns the row's events."""
    row = widget(bp, unreal.HorizontalBox, "MaxPlayersRow", parent)
    # The menu's buttons draw their panel 7 in from the sides and 4 from the
    # top and bottom (the room their focus pips take); a row button draws 2
    # in all round. The row gives up the difference, so its minus and plus
    # end where the buttons above and below it do, the same gap apart.
    row.get_editor_property("slot").set_padding(unreal.Margin(5, 2, 5, 8))
    for key, text in (("MaxPlayersDown", "-"), ("MaxPlayers", None), ("MaxPlayersUp", "+")):
        button = widget(bp, unreal.Button, key, "MaxPlayersRow")
        row_button_style(button, padding=(20, 14, 20, 14) if text is None else (22, 14, 22, 14))
        if text is None:
            fill(button, 1)
            button.get_editor_property("slot").set_padding(unreal.Margin(6, 0, 6, 0))
            inner = widget(bp, unreal.HorizontalBox, "MaxPlayersInner", key)
            caption = widget(bp, unreal.TextBlock, "MaxPlayersCaption", "MaxPlayersInner")
            text_style(caption, "MAX PLAYERS", 19, ACCENT)
            middle(caption)
            value = widget(bp, unreal.TextBlock, "MaxPlayersValue", "MaxPlayersInner")
            text_style(value, "16", 24, WHITE)
            value.get_editor_property("slot").set_padding(unreal.Margin(14, 0, 0, 0))
            middle(value)
        else:
            lbl = widget(bp, unreal.TextBlock, key + "Label", key)
            text_style(lbl, text, 24, WHITE)
            lbl.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
    return [("MaxPlayersDown", "OnClicked", "maxdown"), ("MaxPlayers", "OnClicked", "maxplayers"),
            ("MaxPlayersUp", "OnClicked", "maxup")]


SHARE_DOTS = 8   # a join code's characters (MJOLNIRLobby share.lua's MASK_DOTS)


def eye_icons(bp, key, parent, size):
    """The two eye glyphs of a field that hides what it holds, one over the
    other in a `size` square: `<key>EyeOpen` (shown: press to show) and
    `<key>EyeShut` (struck through, collapsed until Lua swaps them)."""
    if not (CHROME.get("EyeOpen") and CHROME.get("EyeShut")):
        fail("the eye glyphs are not imported (tools/ue/draw_ui_chrome.py)")
    box = sized(bp, key + "EyeSize", parent, width=size, height=size)
    stack = widget(bp, unreal.Overlay, key + "Eyes", box.get_name())
    for name, tex, shown in ((key + "EyeOpen", "EyeOpen", True), (key + "EyeShut", "EyeShut", False)):
        image = widget(bp, unreal.Image, name, stack.get_name())
        image.set_brush_from_texture(CHROME[tex], False)
        image.set_color_and_opacity(unreal.LinearColor(*WHITE))
        slot = image.get_editor_property("slot")
        slot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
        image.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE if shown
                             else unreal.SlateVisibility.COLLAPSED)
    return box


def share_row(bp, parent):
    """The game's share link or join code, under PRIVATE / PUBLIC GAME
    (MJOLNIRLobby share.lua). The row is collapsed until Lua shows it, so a
    Lobby from before it never draws a button that does nothing.

    `Share` copies the link (MJ_Event("share_copy")) and holds
    `ShareCaption` (SHARE LINK, or JOIN CODE for a private game),
    `ShareValue` (a private game's code, only while its host shows it; Lua
    hides the caption then, since both do not fit the menu's width),
    `ShareMask` (eight dots in its place: people stream their lobbies) and
    `ShareAction` at the right (COPY, COPIED, GET CODE). `ShareShow` is the
    eye (MJ_Event("share_show")), for a private game. Sized and padded as
    the MAX PLAYERS row under it. Returns the row's events.

    Widths, measured in game with the fonts MJOLNIRLobby sets
    (ui_polish.lua): the menu leaves a row 460, the eye and its gap take
    78, and the button's own padding and edge 48, so a private row has 334
    for JOIN CODE (144), the gap (10), the dots (82) and COPIED (about 88).
    A code on show is 182 wide: it cannot sit beside the caption."""
    row = widget(bp, unreal.HorizontalBox, "ShareRow", parent)
    row.get_editor_property("slot").set_padding(unreal.Margin(5, 2, 5, 8))
    row.set_visibility(unreal.SlateVisibility.COLLAPSED)
    button = widget(bp, unreal.Button, "Share", "ShareRow")
    row_button_style(button, padding=(20, 14, 20, 14))
    fill(button, 1)
    inner = widget(bp, unreal.HorizontalBox, "ShareInner", "Share")
    inner.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
    caption = widget(bp, unreal.TextBlock, "ShareCaption", "ShareInner")
    text_style(caption, "SHARE LINK", 19, ACCENT)
    # The gap after it is the caption's own, so the code starts at the
    # caption's place when Lua hides the caption to show it.
    caption.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 10, 0))
    middle(caption)
    value = widget(bp, unreal.TextBlock, "ShareValue", "ShareInner")
    text_style(value, "", 24, WHITE)
    middle(value)
    value.set_visibility(unreal.SlateVisibility.COLLAPSED)
    # The hidden code: two groups of four dots, as the code is read.
    mask = widget(bp, unreal.HorizontalBox, "ShareMask", "ShareInner")
    middle(mask)
    mask.set_visibility(unreal.SlateVisibility.COLLAPSED)
    for i in range(SHARE_DOTS):
        box = sized(bp, f"ShareDot{i}Size", "ShareMask", width=7, height=7)
        last = i == SHARE_DOTS - 1
        box.get_editor_property("slot").set_padding(
            unreal.Margin(0, 0, 0 if last else (8 if i == SHARE_DOTS // 2 - 1 else 3), 0))
        middle(box)
        rounded(widget(bp, unreal.Border, f"ShareDot{i}", box.get_name()), 3.5, (0.62, 0.76, 0.85, 0.9))
    # The action takes the rest of the row and sits at its right edge.
    action = widget(bp, unreal.TextBlock, "ShareAction", "ShareInner")
    text_style(action, "COPY", 16, GREY)
    action.set_editor_property("justification", unreal.TextJustify.RIGHT)
    fill(action, 1)
    middle(action)
    # The row holds a line of the value's size whether or not one is shown,
    # so it is as tall as MAX PLAYERS with a code hidden, shown or absent.
    # An empty block has no width and a line's height.
    strut = widget(bp, unreal.TextBlock, "ShareStrut", "ShareInner")
    text_style(strut, "", 24, WHITE)
    strut.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)
    middle(strut)
    # As wide as the MAX PLAYERS row's plus under it (71.7 with its font):
    # the glyph's 30, the button's edge of 8, and this padding.
    eye = widget(bp, unreal.Button, "ShareShow", "ShareRow")
    row_button_style(eye, padding=(16.85, 0, 16.85, 0))
    eye.get_editor_property("slot").set_padding(unreal.Margin(6, 0, 0, 0))
    eye.set_visibility(unreal.SlateVisibility.COLLAPSED)
    middle(eye_icons(bp, "Share", "ShareShow", 30))
    return [("Share", "OnClicked", "share_copy"), ("ShareShow", "OnClicked", "share_show")]


LOBBY_TILE = (404, 227)   # the lobby's map and game type pictures: 16:9, two across the card
RULE_ROWS = 5             # lines of the lobby card's game settings, two settings a line


def lobby_tile(bp, key, parent, padding):
    """One of the lobby card's two tiles: a translucent glass Button `key`
    holding the VerticalBox `<key>Stack`."""
    button = widget(bp, unreal.Button, key, parent)
    if CHROME.get("PanelSubtle") and CHROME.get("RowCyanHover"):
        chrome_button_style(button, "PanelSubtle", "RowCyanHover", "RowCyanPress",
                            padding=(0, 0, 0, 0), margin=(0.06, 0.08, 0.06, 0.08))
    else:
        flat_style(button, (0.02, 0.05, 0.075, 0.5), (0.10, 0.27, 0.36, 0.75), (0.16, 0.40, 0.52, 0.9))
    fill(button, 1)
    button.get_editor_property("slot").set_padding(unreal.Margin(*padding))
    stack = widget(bp, unreal.VerticalBox, key + "Stack", key)
    slot = stack.get_editor_property("slot")
    slot.set_padding(unreal.Margin(0, 0, 0, 0))
    slot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
    slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
    return button


def tile_words(bp, key, kicker_name, kicker, title_name, line_name, line_color):
    """A lobby tile's words under its picture: the kicker beside
    `<key>Change` (CHANGE, collapsed until Lua shows it to the host), the
    title, and a line under it."""
    words = widget(bp, unreal.VerticalBox, key + "Words", key + "Stack")
    words.get_editor_property("slot").set_padding(unreal.Margin(18, 14, 18, 16))
    head = widget(bp, unreal.HorizontalBox, key + "Head", words.get_name())
    label = widget(bp, unreal.TextBlock, kicker_name, head.get_name())
    text_style(label, kicker, 18, ACCENT)
    fill(label, 1)
    change = widget(bp, unreal.TextBlock, key + "Change", head.get_name())
    text_style(change, "CHANGE", 16, GREY)
    change.set_visibility(unreal.SlateVisibility.COLLAPSED)
    title = widget(bp, unreal.TextBlock, title_name, words.get_name())
    text_style(title, "", 32, WHITE)
    wrapped(title)
    gap(title, top=8)
    line = widget(bp, unreal.TextBlock, line_name, words.get_name())
    text_style(line, "", 19, line_color)
    wrapped(line)
    gap(line, top=6)


def build_lobby():
    """The host's lobby: the map and game type, the players, START,
    INVITE FRIENDS (the game's own Friends screen, cross-platform), PRIVATE /
    PUBLIC GAME, the game's share link or join code, and MAX PLAYERS."""
    name = "WBP_MJOLNIRLobby"
    bp = fresh_widget(name, unreal.CommonActivatableWidget)
    screen_canvas(bp)
    screen_header(bp, "MULTIPLAYER", "CUSTOM GAME", discord=True)

    # Signature Campaign Evolved vertical left cyan guide rail beside the menu.
    if CHROME.get("LeftRail"):
        rail_size = sized(bp, "MenuRailSize", "Root", width=10, height=745)
        place(rail_size, (0.048, 0.28), (0.5, 0.0))
        rail_img = widget(bp, unreal.Image, "MenuRail", rail_size.get_name())
        rail_img.set_brush_from_texture(CHROME["LeftRail"], False)
        rail_img.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)

    menu = sized(bp, "MenuSize", "Root", width=470)
    place(menu, (0.06, 0.28), (0.0, 0.0))
    widget(bp, unreal.VerticalBox, "Menu", "MenuSize")
    gap(rule(bp, "MenuRule", "Menu", ACCENT, 2), bottom=12)
    events = [("Discord", "OnClicked", "discord"), ("Discord", "OnHovered", "btn_hover:Discord")]
    # Listing: the host's game private (fireteam and invites only) or
    # public (listed on the hub for FIND GAMES); Lua sets its label.
    # GameSettings: the host's game settings (WBP_MJOLNIRGameSettings).
    for key, label in (("Start", "START GAME"), ("Invite", "INVITE FRIENDS"), ("ChangeMap", "CHANGE MAP"),
                       ("GameType", "GAME TYPE"), ("GameSettings", "GAME SETTINGS"), ("Listing", "PRIVATE GAME"),
                       ("FindGames", "FIND GAMES"), ("Theater", "THEATER"), ("Back", "BACK")):
        gap(menu_button(bp, key, label, "Menu", size=25, events=events, padding=(34, 13, 34, 13)), bottom=5)
        events.append((key, "OnClicked", key.lower()))
        if key == "Listing":
            events += share_row(bp, "Menu")
            events += max_players_row(bp, "Menu")

    # The card: the map and the game type side by side, then the game
    # settings. Each part is a flat button the host clicks to change it
    # (CHANGE MAP's, GAME TYPE's and GAME SETTINGS' events, so an older
    # MJOLNIRLobby answers them too); Lua makes a fireteam client's
    # HitTestInvisible, and shows their CHANGE marks to the host only. The
    # card's height no longer grows with the settings: Lua writes at most
    # five lines of two columns, the last saying how many more.
    card = panel(bp, "Card", "Root")
    place(card, (0.28, 0.28), (0.0, 0.0))
    sized(bp, "CardSize", "Card", width=840)
    widget(bp, unreal.VerticalBox, "CardStack", "CardSize")
    top_rule(bp, "MapRule", "CardStack")
    widget(bp, unreal.HorizontalBox, "Tiles", "CardStack")
    lobby_tile(bp, "MapTile", "Tiles", (0, 0, 16, 0))
    events.append(("MapTile", "OnClicked", "changemap"))
    events.append(("MapTile", "OnHovered", "btn_hover:MapTile"))
    map_image(bp, "MapImage", "MapTileStack", *LOBBY_TILE)
    tile_words(bp, "MapTile", "MapKicker", "MAP", "MapTitle", "MapMeta", (0.64, 0.78, 0.87, 1.0))
    lobby_tile(bp, "ModeTile", "Tiles", (16, 0, 0, 0))
    events.append(("ModeTile", "OnClicked", "gametype"))
    events.append(("ModeTile", "OnHovered", "btn_hover:ModeTile"))
    # The picker's glyph on a dark field the size of the map's picture. Lua
    # shows the emblem only once its texture loads.
    art = sized(bp, "ModeArtSize", "ModeTileStack", *LOBBY_TILE)
    frame = widget(bp, unreal.Overlay, "ModeArt", art.get_name())
    back = widget(bp, unreal.Border, "ModeArtBack", frame.get_name())
    back.set_editor_property("brush_color", unreal.LinearColor(0.0, 0.0, 0.0, 0.45))
    slot = back.get_editor_property("slot")
    slot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
    slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
    mode_icon_box = sized(bp, "ModeIconBox", frame.get_name(), width=176, height=176)
    slot = mode_icon_box.get_editor_property("slot")
    slot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
    slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_CENTER)
    mode_icon_box.set_visibility(unreal.SlateVisibility.COLLAPSED)
    emblem = medallion(bp, "ModeEmblem", mode_icon_box.get_name(), padding=32)
    icon = widget(bp, unreal.Image, "ModeIcon", emblem.get_name())
    icon.set_visibility(unreal.SlateVisibility.HIDDEN)
    tile_words(bp, "ModeTile", "ModeKicker", "GAME TYPE", "ModeTitle", "MatchFormat", ACCENT)

    gap(rule(bp, "RulesRule", "CardStack"), top=22, bottom=14)
    rules_button = widget(bp, unreal.Button, "RulesButton", "CardStack")
    if CHROME.get("PanelSubtle") and CHROME.get("RowCyanHover"):
        chrome_button_style(rules_button, "PanelSubtle", "RowCyanHover", "RowCyanPress",
                            padding=(20, 14, 20, 14), margin=(0.06, 0.12, 0.06, 0.12))
    else:
        flat_style(rules_button, (0, 0, 0, 0), (0.10, 0.27, 0.36, 0.45), (0.16, 0.40, 0.52, 0.7),
                   padding=(20, 14, 20, 14))
    events.append(("RulesButton", "OnClicked", "gamesettings"))
    events.append(("RulesButton", "OnHovered", "btn_hover:RulesButton"))
    rules_box = widget(bp, unreal.VerticalBox, "RulesBox", "RulesButton")
    rules_box.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
    rules_box.set_visibility(unreal.SlateVisibility.COLLAPSED)
    head = widget(bp, unreal.HorizontalBox, "RulesHead", "RulesBox")
    kicker = widget(bp, unreal.TextBlock, "RulesKicker", head.get_name())
    text_style(kicker, "GAME SETTINGS", 18, ACCENT)
    fill(kicker, 1)
    change = widget(bp, unreal.TextBlock, "RulesChange", head.get_name())
    text_style(change, "CHANGE", 16, GREY)
    change.set_visibility(unreal.SlateVisibility.COLLAPSED)
    none = widget(bp, unreal.TextBlock, "RulesNone", "RulesBox")
    text_style(none, "STANDARD RULES", 21, WHITE)
    gap(none, top=10)
    none.set_visibility(unreal.SlateVisibility.COLLAPSED)
    # Two columns of RULE_ROWS lines, `Rule<i>` (column A's 0-4, B's 5-9):
    # a label that gives way (an ellipsis) to its value, so a long value
    # (ROCKET WARTHOGS) is never cut. Lua shows the lines it fills. The label
    # clips to its own bounds: a text block's ellipsis is applied at its clip
    # rect, and with its column's a long label ran under its value (#494;
    # MJOLNIRLobby's ui_polish.lua sets the same on containers cooked before).
    grid = widget(bp, unreal.HorizontalBox, "RulesGrid", "RulesBox")
    gap(grid, top=10)
    grid.set_visibility(unreal.SlateVisibility.COLLAPSED)
    for side, first in (("A", 0), ("B", RULE_ROWS)):
        size = column(bp, f"RulesColumn{side}Size", grid.get_name(), 394 if side == "A" else None)
        if side == "B":
            size.get_editor_property("slot").set_padding(unreal.Margin(16, 0, 0, 0))
        lines = widget(bp, unreal.VerticalBox, f"RulesColumn{side}", size.get_name())
        for i in range(first, first + RULE_ROWS):
            line = widget(bp, unreal.HorizontalBox, f"Rule{i}", lines.get_name())
            gap(line, bottom=4)
            line.set_visibility(unreal.SlateVisibility.COLLAPSED)
            label = widget(bp, unreal.TextBlock, f"Rule{i}Label", line.get_name())
            text_style(label, "", 19, GREY)
            label.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
            label.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
            fill(label, 1)
            middle(label)
            value = widget(bp, unreal.TextBlock, f"Rule{i}Value", line.get_name())
            text_style(value, "", 19, WHITE)
            value.get_editor_property("slot").set_padding(unreal.Margin(12, 0, 8, 0))
            middle(value)
    # The settings one per line, as an older MJOLNIRLobby fills them.
    rules = widget(bp, unreal.TextBlock, "Rules", "RulesBox")
    text_style(rules, "", 22, WHITE)
    wrapped(rules)
    gap(rules, top=10)

    roster = panel(bp, "Roster", "Root")
    place(roster, (0.94, 0.28), (1.0, 0.0))
    sized(bp, "RosterSize", "Roster", width=640)
    widget(bp, unreal.VerticalBox, "RosterStack", "RosterSize")
    top_rule(bp, "RosterRule", "RosterStack")
    heading = widget(bp, unreal.TextBlock, "PlayersHeading", "RosterStack")
    text_style(heading, "PLAYERS", 22, ACCENT)
    gap(heading, bottom=18)
    sized(bp, "RosterScrollSize", "RosterStack", height=590)
    widget(bp, unreal.ScrollBox, "RosterScroll", "RosterScrollSize")
    for group, title, color in (("FFA", "FIRETEAM", ACCENT), ("Red", "RED TEAM", RED),
                                 ("Blue", "BLUE TEAM", BLUE), ("Unassigned", "AWAITING ASSIGNMENT", GREY)):
        section = widget(bp, unreal.VerticalBox, group + "Roster", "RosterScroll")
        gap(section, bottom=16)
        strip = panel(bp, group + "Strip", group + "Roster", padding=(14, 10, 14, 10), glass=False)
        strip.set_editor_property("brush_color", unreal.LinearColor(*color[:3], 0.18))
        text_style(widget(bp, unreal.TextBlock, group + "Heading", group + "Strip"), title, 20, color)
        for i in range(ROSTER_ROWS):
            # A player: `<group>PlayerRow<i>` stays the outer row container so
            # older MJOLNIRLobby releases still show/hide it, while newer ones
            # get a clickable/right-clickable glass button (`<group>PlayerBtn<i>`)
            # inside with circular avatar, hub name, and role badge.
            line = widget(bp, unreal.HorizontalBox, f"{group}PlayerRow{i}", group + "Roster")
            line.get_editor_property("slot").set_padding(unreal.Margin(0, 4, 0, 0))
            line.set_visibility(unreal.SlateVisibility.COLLAPSED)
            btn = widget(bp, unreal.Button, f"{group}PlayerBtn{i}", line.get_name())
            row_button_style(btn, padding=(16, 8, 16, 8))
            fill(btn, 1)
            events += [
                (btn.get_name(), "OnClicked", f"roster_click:{group}:{i}"),
                (btn.get_name(), "OnHovered", f"roster_hover:{group}:{i}"),
                (btn.get_name(), "OnUnhovered", f"roster_unhover:{group}:{i}"),
            ]
            inner = widget(bp, unreal.HorizontalBox, f"{group}PlayerInner{i}", btn.get_name())
            unpadded(inner)
            inner.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
            face = sized(bp, f"{group}PlayerAvatarSize{i}", inner.get_name(), width=ROSTER_AVATAR, height=ROSTER_AVATAR)
            face.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 12, 0))
            middle(face)
            image = widget(bp, unreal.Image, f"{group}PlayerAvatar{i}", face.get_name())
            round_image(image, ROSTER_AVATAR)
            image.set_visibility(unreal.SlateVisibility.HIDDEN)
            row = widget(bp, unreal.TextBlock, f"{group}Player{i}", inner.get_name())
            text_style(row, "", 23, WHITE)
            row.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
            middle(row)
            fill(row, 1)
            badge = widget(bp, unreal.TextBlock, f"{group}PlayerBadge{i}", inner.get_name())
            text_style(badge, "", 14, ACCENT, "Bold")
            badge.get_editor_property("slot").set_padding(unreal.Margin(10, 0, 0, 0))
            middle(badge)
    hint = widget(bp, unreal.TextBlock, "TeamHint", "RosterStack")
    text_style(hint, "", 18, (0.64, 0.78, 0.87, 1.0))
    wrapped(hint)
    gap(hint, top=12)
    # The main menu pushes this screen without Lua, but only MJOLNIRLobby
    # answers its buttons. Its first fill replaces this line (and its
    # colour), so the warning stays only when the mods are not running.
    # The usual cause is UE4SS giving up at startup (UE4SS.log ends in
    # "Fatal Error: AOB scans could not be completed"), which a restart
    # often gets past.
    text_style(footer(bp, hints=(("ENTER", "SELECT"), ("RMB", "PLAYER PROFILE"), ("ESC", "BACK"))),
               "MJOLNIR MODS DID NOT START, SO THESE BUTTONS DO NOTHING   /   RESTART THE GAME. "
               "IF IT KEEPS HAPPENING, CHECK MJOLNIRLOBBY IS ON IN THE LAUNCHER AND SEND US ue4ss\\UE4SS.log",
               20, GOLD)
    events += player_card_panel(bp)
    events += report_panel(bp)

    if not ui.compile_widget(bp):
        fail(f"{name} does not compile (widget tree)")
    if not ui.add_string_function(bp, "MJ_Event", "Name", ""):
        fail("MJ_Event")
    bind_events(bp, events)
    finish_screen(bp, name)


def player_card_panel(bp):
    """Lobby player service record & context action overlay (right-click or
    click any roster player): avatar, hub identity, live career stats from the
    hub, VIEW PROFILE, REPORT PLAYER, voice, and host KICK / BAN controls."""
    events = []
    backdrop = widget(bp, unreal.Button, "PlayerCardBackdrop", "Root")
    flat_style(backdrop, (0.0, 0.005, 0.014, 0.74), (0.0, 0.005, 0.014, 0.74), (0.0, 0.005, 0.014, 0.74))
    stretch(backdrop)
    backdrop.get_editor_property("slot").set_z_order(14)
    backdrop.set_visibility(unreal.SlateVisibility.COLLAPSED)
    events.append(("PlayerCardBackdrop", "OnClicked", "pcard_close"))

    card = panel(bp, "PlayerCard", "Root", alpha=1.0, padding=(38, 32, 38, 32), modal=True)
    place(card, (0.5, 0.5), (0.5, 0.5))
    card.get_editor_property("slot").set_z_order(15)
    card.set_visibility(unreal.SlateVisibility.COLLAPSED)
    sized(bp, "PlayerCardSize", "PlayerCard", width=920)
    widget(bp, unreal.VerticalBox, "PlayerCardStack", "PlayerCardSize")

    head = widget(bp, unreal.HorizontalBox, "PlayerCardHead", "PlayerCardStack")
    gap(head, bottom=22)
    av_box = sized(bp, "PlayerCardAvatarBox", head.get_name(), width=104, height=104)
    av_box.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 26, 0))
    middle(av_box)
    emblem = medallion(bp, "PlayerCardEmblem", av_box.get_name(), padding=10)
    av = widget(bp, unreal.Image, "PlayerCardAvatar", emblem.get_name())
    round_image(av, 84)
    av.set_visibility(unreal.SlateVisibility.HIDDEN)

    ident = widget(bp, unreal.VerticalBox, "PlayerCardIdent", head.get_name())
    fill(ident, 1)
    middle(ident)
    kicker = widget(bp, unreal.TextBlock, "PlayerCardKicker", ident.get_name())
    text_style(kicker, "SPARTAN SERVICE RECORD", 17, ACCENT, "Bold")
    name_txt = widget(bp, unreal.TextBlock, "PlayerCardName", ident.get_name())
    text_style(name_txt, "", 40, WHITE)
    name_txt.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
    gap(name_txt, top=4, bottom=6)
    sub_txt = widget(bp, unreal.TextBlock, "PlayerCardSub", ident.get_name())
    text_style(sub_txt, "", 18, (0.64, 0.78, 0.87, 1.0))
    wrapped(sub_txt)

    gap(rule(bp, "PlayerCardStatsRule", "PlayerCardStack"), bottom=18)
    stats_head = widget(bp, unreal.HorizontalBox, "PlayerCardStatsHead", "PlayerCardStack")
    gap(stats_head, bottom=12)
    sk = widget(bp, unreal.TextBlock, "PlayerCardStatsKicker", stats_head.get_name())
    text_style(sk, "CAREER RECORD", 16, ACCENT, "Bold")
    fill(sk, 1)
    sn = widget(bp, unreal.TextBlock, "PlayerCardStatsNote", stats_head.get_name())
    text_style(sn, "LOADING...", 15, (0.64, 0.78, 0.87, 1.0))

    stats_row = widget(bp, unreal.HorizontalBox, "PlayerCardStatsRow", "PlayerCardStack")
    gap(stats_row, bottom=24)
    for idx, (label, weight, val_size) in enumerate((
            ("MATCHES", 1.0, 28),
            ("WIN RATE", 1.0, 28),
            ("K / D", 1.0, 28),
            ("TOP WEAPON", 1.65, 22))):
        tile = widget(bp, unreal.Border, f"PlayerCardStat{idx}", stats_row.get_name())
        if CHROME.get("PanelSubtle"):
            tile.set_editor_property("background", box_brush(CHROME["PanelSubtle"], (0.08, 0.12, 0.08, 0.12)))
            tile.set_editor_property("brush_color", unreal.LinearColor(1.0, 1.0, 1.0, 1.0))
        else:
            tile.set_editor_property("brush_color", unreal.LinearColor(0.02, 0.05, 0.08, 0.75))
        tile.set_editor_property("padding", unreal.Margin(18, 14, 18, 14))
        tile.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
        fill(tile, weight)
        tile.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 12 if idx < 3 else 0, 0))
        col = widget(bp, unreal.VerticalBox, f"PlayerCardStat{idx}Col", tile.get_name())
        lbl = widget(bp, unreal.TextBlock, f"PlayerCardStat{idx}Label", col.get_name())
        text_style(lbl, label, 14, ACCENT, "Bold")
        val = widget(bp, unreal.TextBlock, f"PlayerCardStat{idx}Value", col.get_name())
        text_style(val, "—", val_size, WHITE, "Bold")
        val.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        gap(val, top=8 if idx == 3 else 6, bottom=4)
        sub = widget(bp, unreal.TextBlock, f"PlayerCardStat{idx}Sub", col.get_name())
        text_style(sub, "", 14, (0.64, 0.78, 0.87, 1.0))
        sub.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)

    gap(rule(bp, "PlayerCardActionsRule", "PlayerCardStack"), bottom=20)
    actions = widget(bp, unreal.HorizontalBox, "PlayerCardActions", "PlayerCardStack")
    for idx, (key, label, ev, primary) in enumerate((
            ("PlayerCardProfile", "VIEW PROFILE", "pcard_profile", True),
            ("PlayerCardReport", "REPORT PLAYER", "pcard_report", False),
            ("PlayerCardClose", "CLOSE", "pcard_close", False))):
        btn = widget(bp, unreal.Button, key, actions.get_name())
        # Three to a row of 920, each is 297 wide: REPORT PLAYER is 244 in
        # the font MJOLNIRLobby sets, so 30 either side pushed it past the
        # button and off centre.
        button_style(btn, primary=primary, padding=(16, 15, 16, 15))
        lbl = widget(bp, unreal.TextBlock, key + "Label", btn.get_name())
        text_style(lbl, label, 22, GOLD if primary else WHITE)
        lbl.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
        fill(btn, 1)
        btn.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 14 if idx < 2 else 0, 0))
        events += [
            (key, "OnClicked", ev),
            (key, "OnHovered", f"btn_hover:{key}"),
            (key, "OnUnhovered", f"btn_unhover:{key}"),
        ]

    # A listener can mute without being host. Keep the action separate
    # from both the service record links and the host-only controls.
    voice = widget(bp, unreal.Button, "PlayerCardVoice", "PlayerCardStack")
    row_button_style(voice, padding=(24, 12, 24, 12))
    gap(voice, top=12)
    voice.set_visibility(unreal.SlateVisibility.COLLAPSED)
    label = widget(bp, unreal.TextBlock, "PlayerCardVoiceLabel", voice.get_name())
    text_style(label, "", 20, ACCENT, "Bold")
    label.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
    events += [
        ("PlayerCardVoice", "OnClicked", "pcard_voice"),
        ("PlayerCardVoice", "OnHovered", "btn_hover:PlayerCardVoice"),
        ("PlayerCardVoice", "OnUnhovered", "btn_unhover:PlayerCardVoice"),
    ]

    host_row = widget(bp, unreal.HorizontalBox, "PlayerCardHostActions", "PlayerCardStack")
    gap(host_row, top=12)
    host_row.set_visibility(unreal.SlateVisibility.COLLAPSED)
    for idx, (key, label, ev, color) in enumerate((
            ("PlayerCardKick", "KICK FROM LOBBY", "pcard_kick", GOLD),
            ("PlayerCardBan", "BAN FROM MY GAMES", "pcard_ban", RED))):
        btn = widget(bp, unreal.Button, key, host_row.get_name())
        row_button_style(btn, padding=(24, 12, 24, 12))
        lbl = widget(bp, unreal.TextBlock, key + "Label", btn.get_name())
        text_style(lbl, label, 20, color, "Bold")
        lbl.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
        fill(btn, 1)
        btn.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 14 if idx == 0 else 0, 0))
        events += [
            (key, "OnClicked", ev),
            (key, "OnHovered", f"btn_hover:{key}"),
            (key, "OnUnhovered", f"btn_unhover:{key}"),
        ]

    status = widget(bp, unreal.TextBlock, "PlayerCardStatus", "PlayerCardStack")
    text_style(status, "", 17, GOLD)
    wrapped(status)
    gap(status, top=14)
    status.set_visibility(unreal.SlateVisibility.COLLAPSED)
    return events


MODE_TILES = 7     # the families in MJOLNIRLobby's modes.lua, Forge among them
MODE_TAB = 64      # a game type tab's height
MODE_TAB_GAP = 2
# A chosen tab: its button's tint under Lua's SELECTED_BACKGROUND. The tray under
# the tabs has the same colour, so the chosen tab runs into it.
MODE_TAB_TINT = (0.025, 0.06, 0.09, 0.42)
MODE_TRAY = (0.075, 0.21, 0.315, 0.42)


def build_map_select():
    """Every installed map and the hub's maps not installed, a search box
    and filter chips over the list, and the chosen map's details: its
    screenshot, facts and game types as a row of tiles.

    The left column: `SearchBox` (an EditableTextBox: its OnTextChanged and
    OnTextCommitted call MJ_Event("search") and MJ_Event("searched"), and
    Lua reads its text), `SearchClear`, the chips, `ListCount` and the rows
    `Map<i>` (`Map<i>Label`, the game `Map<i>Game`, `Map<i>Tag`: DOWNLOAD,
    UPDATE or CURRENT; hovering previews a map, leaving puts the chosen one
    back). The right panel has a fixed size, so nothing in it reaches SELECT
    and BACK at its foot: `MapImage`, `MapTitle`, `MapTags`, a clipped
    `MapDescription`, `MapMeta`, the tiles `Mode<i>` (`Mode<i>Icon`,
    `Mode<i>Label`, `Mode<i>Mark` under the chosen one) and, beside them,
    the hovered or chosen game type's `ModeName`, `ModeDescription` and
    `ModeFormat`.

    The names an older MJOLNIRLobby fills (Map<i>, Map<i>Label, Mode<i>,
    Mode<i>Label, MapTitle, MapDescription, MapMeta, MapImage,
    ModeDescription, the chips, ListCount, Select, Back) are kept."""
    name = "WBP_MJOLNIRMapSelect"
    bp = fresh_widget(name, unreal.CommonActivatableWidget)
    screen_canvas(bp)
    screen_header(bp, "SELECT MAP", "CUSTOM GAME")
    events = []

    browse = sized(bp, "BrowseSize", "Root", width=680, height=940)
    place(browse, (0.06, 0.208), (0.0, 0.0))
    widget(bp, unreal.VerticalBox, "Browse", "BrowseSize")
    bar = widget(bp, unreal.Border, "SearchBar", "Browse")
    if CHROME.get("PanelSubtle"):
        bar.set_editor_property("background", box_brush(CHROME["PanelSubtle"], (0.08, 0.12, 0.08, 0.12)))
        bar.set_editor_property("brush_color", unreal.LinearColor(1.0, 1.0, 1.0, 1.0))
    else:
        rounded(bar, 8, (0.005, 0.018, 0.03, 0.82))
    bar.set_editor_property("padding", unreal.Margin(18, 6, 8, 6))
    gap(bar, bottom=14)
    row = widget(bp, unreal.HorizontalBox, "SearchRow", bar.get_name())
    box = widget(bp, unreal.EditableTextBox, "SearchBox", row.get_name())
    box.set_editor_property("hint_text", unreal.Text("SEARCH MAPS"))
    box.set_editor_property("clear_keyboard_focus_on_commit", False)
    text_input_style(box, 24)
    fill(box, 1)
    middle(box)
    clear = widget(bp, unreal.Button, "SearchClear", row.get_name())
    flat_style(clear, (0, 0, 0, 0), (0.12, 0.32, 0.43, 0.8), (0.20, 0.48, 0.60, 0.95), padding=(14, 8, 14, 8))
    middle(clear)
    clear.set_visibility(unreal.SlateVisibility.COLLAPSED)
    text_style(widget(bp, unreal.TextBlock, "SearchClearLabel", clear.get_name()), "CLEAR", 16, GREY)
    events += [("SearchBox", "OnTextChanged", "search"), ("SearchBox", "OnTextCommitted", "searched"),
               ("SearchClear", "OnClicked", "search_clear")]

    # Cycling chips (a caption and a value), as FIND GAMES' are. Lua fills
    # the values and colours the chips.
    chips = widget(bp, unreal.HorizontalBox, "Filters", "Browse")
    gap(chips, bottom=12)
    for key, label in (("Game", "GAME"), ("Source", "SOURCE"), ("Installed", "SHOW")):
        chip = widget(bp, unreal.Button, f"Filter{key}", "Filters")
        row_button_style(chip, padding=(16, 10, 18, 10))
        chip.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 10, 0))
        inner = widget(bp, unreal.HorizontalBox, f"Filter{key}Row", chip.get_name())
        unpadded(inner)
        caption = widget(bp, unreal.TextBlock, f"Filter{key}Caption", inner.get_name())
        text_style(caption, label, 16, ACCENT)
        middle(caption)
        value = widget(bp, unreal.TextBlock, f"Filter{key}Value", inner.get_name())
        text_style(value, "ALL", 20, WHITE)
        value.get_editor_property("slot").set_padding(unreal.Margin(10, 0, 0, 0))
        middle(value)
        events.append((chip.get_name(), "OnClicked", f"filter:{key.lower()}"))
    count = widget(bp, unreal.TextBlock, "ListCount", "Browse")
    text_style(count, "MAPS", 18, (0.64, 0.78, 0.87, 1.0))
    gap(count, bottom=10)

    list_panel = panel(bp, "ListPanel", "Browse", padding=(16, 16, 16, 16))
    fill(list_panel, 1)
    scroll = widget(bp, unreal.ScrollBox, "MapList", list_panel.get_name())
    slim_scroll(scroll, "MapList")
    for i in range(MAP_BUTTONS):
        button = widget(bp, unreal.Button, f"Map{i}", "MapList")
        row_button_style(button, padding=(18, 11, 18, 11))
        gap(button, bottom=5)
        line = widget(bp, unreal.HorizontalBox, f"Map{i}Row", button.get_name())
        unpadded(line)
        line.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        label = widget(bp, unreal.TextBlock, f"Map{i}Label", line.get_name())
        text_style(label, "", 24, WHITE)
        label.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        fill(label, 1)
        middle(label)
        for key, color in (("Game", (0.64, 0.78, 0.87, 1.0)), ("Tag", GOLD)):
            note = widget(bp, unreal.TextBlock, f"Map{i}{key}", line.get_name())
            text_style(note, "", 16, color)
            note.get_editor_property("slot").set_padding(unreal.Margin(14, 0, 0, 0))
            middle(note)
        events += [(f"Map{i}", "OnClicked", f"map:{i}"), (f"Map{i}", "OnHovered", f"hover:{i}"),
                   (f"Map{i}", "OnUnhovered", f"unhover:{i}")]

    details = panel(bp, "Details", "Root", padding=(36, 30, 36, 30))
    place(details, (0.345, 0.208), (0.0, 0.0))
    sized(bp, "DetailsSize", "Details", width=1452, height=880)
    widget(bp, unreal.VerticalBox, "DetailsStack", "DetailsSize")
    top_rule(bp, "DetailsRule", "DetailsStack")
    hero = widget(bp, unreal.HorizontalBox, "Hero", "DetailsStack")
    map_image(bp, "MapImage", hero.get_name(), 864, 486)
    info_size = sized(bp, "InfoSize", hero.get_name(), width=548, height=486)
    info_size.get_editor_property("slot").set_padding(unreal.Margin(40, 0, 0, 0))
    info_size.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
    widget(bp, unreal.VerticalBox, "Info", info_size.get_name())
    title = widget(bp, unreal.TextBlock, "MapTitle", "Info")
    text_style(title, "", 44, WHITE)
    wrapped(title)
    tags = widget(bp, unreal.TextBlock, "MapTags", "Info")
    text_style(tags, "", 19, ACCENT)
    wrapped(tags)
    gap(tags, top=10)
    about = widget(bp, unreal.SizeBox, "MapDescriptionSize", "Info")
    about.set_max_desired_height(196)
    about.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
    gap(about, top=18)
    description = widget(bp, unreal.TextBlock, "MapDescription", about.get_name())
    text_style(description, "", 23, WHITE)
    wrapped(description)
    fill(widget(bp, unreal.Spacer, "InfoSpace", "Info"), 1)
    meta = widget(bp, unreal.TextBlock, "MapMeta", "Info")
    text_style(meta, "", 18, GREY)
    wrapped(meta)

    # The game types are tabs across the panel, each an icon beside one line of
    # text, over a tray of what the chosen one is and its variants. The tabs
    # share the width, so a map with fewer of them still fills it.
    gap(rule(bp, "ModesRule", "DetailsStack"), top=20, bottom=14)
    widget(bp, unreal.VerticalBox, "ModesColumn", "DetailsStack")
    widget(bp, unreal.HorizontalBox, "Modes", "ModesColumn")
    for i in range(MODE_TILES):
        key = f"Mode{i}"
        button = widget(bp, unreal.Button, key, "Modes")
        flat_style(button, MODE_TAB_TINT, (0.12, 0.32, 0.43, 0.8), (0.20, 0.48, 0.60, 0.95))
        fill(button, 1)
        button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, MODE_TAB_GAP, 0))
        button.set_visibility(unreal.SlateVisibility.COLLAPSED)
        size = sized(bp, key + "Size", key, height=MODE_TAB)
        unpadded(size)
        slot = size.get_editor_property("slot")
        slot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
        stack = widget(bp, unreal.VerticalBox, key + "Stack", size.get_name())
        mark = sized(bp, key + "MarkSize", stack.get_name(), height=4)
        ink = widget(bp, unreal.Border, key + "Mark", mark.get_name())
        ink.set_editor_property("brush_color", unreal.LinearColor(*GOLD))
        ink.set_visibility(unreal.SlateVisibility.HIDDEN)
        row = widget(bp, unreal.HorizontalBox, key + "Row", stack.get_name())
        fill(row, 1)
        row.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
        icon_size = sized(bp, key + "IconSize", row.get_name(), width=38, height=38)
        middle(icon_size)
        icon_size.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 10, 0))
        # Hidden, not collapsed: the label stays put while the texture loads.
        image = widget(bp, unreal.Image, key + "Icon", icon_size.get_name())
        image.set_visibility(unreal.SlateVisibility.HIDDEN)
        label = widget(bp, unreal.TextBlock, key + "Label", row.get_name())
        text_style(label, "", 16, WHITE)
        middle(label)
        events += [(key, "OnClicked", f"mode:{i}"), (key, "OnHovered", f"modehover:{i}"),
                   (key, "OnUnhovered", f"modeunhover:{i}")]

    tray = widget(bp, unreal.Border, "ModeTray", "ModesColumn")
    tray.set_editor_property("brush_color", unreal.LinearColor(*MODE_TRAY))
    tray.set_editor_property("padding", unreal.Margin(20, 14, 20, 14))
    widget(bp, unreal.VerticalBox, "ModeTrayStack", "ModeTray")
    caption_size = sized(bp, "ModeCaptionSize", "ModeTrayStack", height=84)
    caption = widget(bp, unreal.HorizontalBox, "ModeCaption", caption_size.get_name())
    # At least 300 wide, wider for a long name (PELICAN WARFARE), which would
    # otherwise draw over the description beside it.
    tag_size = widget(bp, unreal.SizeBox, "ModeTagSize", caption.get_name())
    tag_size.set_min_desired_width(300)
    middle(tag_size)
    tag_size.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 24, 0))
    tag = widget(bp, unreal.VerticalBox, "ModeTag", tag_size.get_name())
    mode_name = widget(bp, unreal.TextBlock, "ModeName", tag.get_name())
    text_style(mode_name, "", 26, WHITE)
    mode_format = widget(bp, unreal.TextBlock, "ModeFormat", tag.get_name())
    text_style(mode_format, "", 17, ACCENT)
    gap(mode_format, top=4)
    # Three lines at most, the longest there is.
    about_mode = widget(bp, unreal.SizeBox, "ModeDescriptionSize", caption.get_name())
    about_mode.set_max_desired_height(84)
    about_mode.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
    fill(about_mode, 1)
    middle(about_mode)
    mode_description = widget(bp, unreal.TextBlock, "ModeDescription", about_mode.get_name())
    text_style(mode_description, "", 20, WHITE)
    wrapped(mode_description)

    # The chosen family's variants. Collapsed for an older MJOLNIRLobby, whose
    # tabs step instead. A gold bar marks the chosen one, as on the tabs.
    block_size = sized(bp, "VariantBlockSize", "ModeTrayStack", height=50)
    gap(block_size, top=10)
    block = widget(bp, unreal.HorizontalBox, "VariantBlock", block_size.get_name())
    block.set_visibility(unreal.SlateVisibility.COLLAPSED)
    for i in range(GAME_TYPE_VARIANTS):
        key = f"Variant{i}"
        button = widget(bp, unreal.Button, key, block.get_name())
        flat_style(button, (0.012, 0.035, 0.055, 0.7), (0.12, 0.32, 0.43, 0.8), (0.20, 0.48, 0.60, 0.95))
        fill(button, 1)
        button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 8, 0))
        button.set_visibility(unreal.SlateVisibility.COLLAPSED)
        chip = widget(bp, unreal.VerticalBox, key + "Words", key)
        unpadded(chip)
        slot = chip.get_editor_property("slot")
        slot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
        label = widget(bp, unreal.TextBlock, key + "Label", chip.get_name())
        text_style(label, "", 18, WHITE)
        label.set_editor_property("justification", unreal.TextJustify.CENTER)
        fill(label, 1)
        label.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_CENTER)
        mark = sized(bp, key + "MarkSize", chip.get_name(), height=3)
        ink = widget(bp, unreal.Border, key + "Mark", mark.get_name())
        ink.set_editor_property("brush_color", unreal.LinearColor(*GOLD))
        ink.set_visibility(unreal.SlateVisibility.HIDDEN)
        events += [(key, "OnClicked", f"variant:{i}"), (key, "OnHovered", f"vhover:{i}"),
                   (key, "OnUnhovered", f"vunhover:{i}")]

    fill(widget(bp, unreal.Spacer, "DetailsSpace", "DetailsStack"), 1)
    actions = widget(bp, unreal.HorizontalBox, "Actions", "DetailsStack")
    for key, label in (("Select", "SELECT"), ("Back", "BACK")):
        button = menu_button(bp, key, label, actions.get_name(), size=26, events=events,
                             align="center", padding=(38, 16, 38, 16))
        button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 16, 0))
        events.append((key, "OnClicked", key.lower()))
    # MJOLNIRLobby from mods-v0.39.0 on writes the search hint here; an
    # older one cannot search, so the cooked line does not offer it.
    text_style(footer(bp, hints=(("ENTER", "SELECT MAP"), ("ESC", "BACK"))),
               "CHOOSE A MAP AND GAME TYPE   /   SELECT TO CONFIRM", 20, GREY)

    if not ui.compile_widget(bp):
        fail(f"{name} does not compile (widget tree)")
    if not ui.add_string_function(bp, "MJ_Event", "Name", ""):
        fail("MJ_Event")
    bind_events(bp, events)
    finish_screen(bp, name)


def build_game_type_select(icons):
    """The current map's available game types. The rows on the left are
    families, each naming its variants; the chosen family's variants are
    buttons on the right (VariantBlock, hidden when there is only one).
    Clicking makes a pending choice; SELECT applies it and BACK leaves the
    lobby unchanged. Icons are assigned at runtime, so the widget remains
    usable without an icon and the menu never depends on extracted assets
    from another game.

    The last row and VariantBlock start collapsed: an older MJOLNIRLobby
    fills six rows, steps through variants on the row and knows neither.
    """
    name = "WBP_MJOLNIRGameTypeSelect"
    bp = fresh_widget(name, unreal.CommonActivatableWidget)
    screen_canvas(bp)
    screen_header(bp, "SELECT GAME TYPE", "CUSTOM GAME")
    events = []
    # Hard references keep every glyph in the cook and load them with this
    # screen; Lua finds the textures by path and assigns the available rows.
    palette = widget(bp, unreal.HorizontalBox, "IconPalette", "Root")
    place(palette, (0.0, 0.0), (0.0, 0.0))
    palette.set_visibility(unreal.SlateVisibility.COLLAPSED)
    for icon_name, texture in icons.items():
        image = widget(bp, unreal.Image, "Palette" + icon_name, palette.get_name())
        image.set_brush_from_texture(texture, False)

    count = widget(bp, unreal.TextBlock, "ListCount", "Root")
    place(count, (0.06, 0.220), (0.0, 0.0))
    text_style(count, "AVAILABLE FOR THIS MAP", 20, ACCENT)

    list_panel = panel(bp, "ListPanel", "Root", padding=(20, 22, 20, 22))
    place(list_panel, (0.06, 0.258), (0.0, 0.0))
    sized(bp, "ListSize", "ListPanel", width=740, height=696)
    widget(bp, unreal.VerticalBox, "ModeList", "ListSize")
    top_rule(bp, "ListRule", "ModeList")
    for i in range(GAME_TYPE_BUTTONS):
        key = f"Mode{i}"
        button = widget(bp, unreal.Button, key, "ModeList")
        # The row is 88 high. Its two lines (26 and 16 points in the fonts
        # MJOLNIRLobby sets, Oxanium over Normative Pro) take 74, which a
        # box of 68 spilt out of at the bottom. The box is 74 with 7 above
        # and below, so the mark and the icon sit in the middle of the row.
        row_button_style(button, padding=(20, 7, 20, 7))
        gap(button, bottom=8 if i < GAME_TYPE_BUTTONS - 1 else 0)
        if i >= 6:
            button.set_visibility(unreal.SlateVisibility.COLLAPSED)
        row_size = sized(bp, key + "Size", key, height=74)
        unpadded(row_size)
        row_size.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        row = widget(bp, unreal.HorizontalBox, key + "Row", row_size.get_name())
        mark_box = sized(bp, key + "MarkSize", row.get_name(), width=4)
        mark_box.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
        mark_box.get_editor_property("slot").set_padding(unreal.Margin(0, 6, 14, 6))
        mark = widget(bp, unreal.Border, key + "Mark", mark_box.get_name())
        mark.set_editor_property("brush_color", unreal.LinearColor(*GOLD))
        mark.set_visibility(unreal.SlateVisibility.HIDDEN)
        icon_size = sized(bp, key + "IconSize", row.get_name(), width=48, height=48)
        middle(icon_size)
        icon_size.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 20, 0))
        # Keep the row aligned while a texture loads, without a white square.
        image = widget(bp, unreal.Image, key + "Icon", icon_size.get_name())
        image.set_visibility(unreal.SlateVisibility.HIDDEN)
        words = widget(bp, unreal.VerticalBox, key + "Words", row.get_name())
        fill(words, 1)
        middle(words)
        # A line's box has more room over its capitals than under its
        # baseline (10 over the name, 5 under the line below it), so the
        # words drawn 2 higher leave the same 15 above and below them.
        words.set_render_translation(unreal.Vector2D(0.0, -2.0))
        label = widget(bp, unreal.TextBlock, key + "Label", words.get_name())
        text_style(label, "", 26, WHITE)
        label.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        format_line = widget(bp, unreal.TextBlock, key + "Format", words.get_name())
        text_style(format_line, "", 16, (0.64, 0.78, 0.87, 1.0))
        gap(format_line, top=4)
        current = widget(bp, unreal.TextBlock, key + "Current", row.get_name())
        text_style(current, "", 15, GOLD)
        middle(current)
        current.get_editor_property("slot").set_padding(unreal.Margin(14, 0, 4, 0))
        events += [(key, "OnClicked", f"mode:{i}"), (key, "OnHovered", f"hover:{i}"),
                   (key, "OnUnhovered", f"unhover:{i}")]

    details = panel(bp, "Details", "Root", padding=(36, 30, 36, 30))
    place(details, (0.39, 0.258), (0.0, 0.0))
    sized(bp, "DetailsSize", "Details", width=1336, height=680)
    widget(bp, unreal.VerticalBox, "DetailsStack", "DetailsSize")
    top_rule(bp, "DetailsRule", "DetailsStack")
    hero_size = sized(bp, "HeroSize", "DetailsStack", height=264)
    hero = widget(bp, unreal.HorizontalBox, "ModeHero", hero_size.get_name())
    emblem_size = sized(bp, "EmblemSize", hero.get_name(), width=208, height=208)
    emblem_size.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 36, 0))
    middle(emblem_size)
    emblem = medallion(bp, "Emblem", emblem_size.get_name(), padding=32)
    icon = widget(bp, unreal.Image, "ModeIcon", emblem.get_name())
    icon.set_visibility(unreal.SlateVisibility.HIDDEN)
    words = widget(bp, unreal.VerticalBox, "ModeWords", hero.get_name())
    fill(words, 1)
    middle(words)
    kicker = widget(bp, unreal.TextBlock, "ModeKicker", words.get_name())
    text_style(kicker, "GAME TYPE", 18, ACCENT)
    title = widget(bp, unreal.TextBlock, "ModeTitle", words.get_name())
    text_style(title, "", 46, WHITE)
    wrapped(title)
    gap(title, top=8, bottom=10)
    description = widget(bp, unreal.TextBlock, "ModeDescription", words.get_name())
    text_style(description, "", 24, WHITE)
    wrapped(description)
    format_line = widget(bp, unreal.TextBlock, "MatchFormat", words.get_name())
    text_style(format_line, "", 19, ACCENT)
    gap(format_line, top=14)
    wrapped(format_line)

    # Every variant of the chosen family, side by side under what it does.
    block_size = sized(bp, "VariantBlockSize", "DetailsStack", height=154)
    gap(block_size, top=14)
    block = widget(bp, unreal.VerticalBox, "VariantBlock", block_size.get_name())
    block.set_visibility(unreal.SlateVisibility.COLLAPSED)
    kicker = widget(bp, unreal.TextBlock, "VariantKicker", block.get_name())
    text_style(kicker, "CHOOSE A VARIANT", 18, ACCENT)
    gap(kicker, bottom=12)
    variants_size = sized(bp, "VariantsSize", block.get_name(), height=106)
    variants = widget(bp, unreal.HorizontalBox, "Variants", variants_size.get_name())
    for i in range(GAME_TYPE_VARIANTS):
        key = f"Variant{i}"
        button = widget(bp, unreal.Button, key, variants.get_name())
        # A tile's name, line and mark take 84 in the fonts MJOLNIRLobby sets:
        # with 14 above and below that was 112 in a row of 106.
        row_button_style(button, padding=(22, 10, 22, 10))
        fill(button, 1)
        button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 12, 0))
        button.set_visibility(unreal.SlateVisibility.COLLAPSED)
        chip = widget(bp, unreal.VerticalBox, key + "Words", key)
        unpadded(chip)
        chip.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        chip.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_CENTER)
        label = widget(bp, unreal.TextBlock, key + "Label", chip.get_name())
        text_style(label, "", 23, WHITE)
        label.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        line = widget(bp, unreal.TextBlock, key + "Line", chip.get_name())
        text_style(line, "", 15, (0.64, 0.78, 0.87, 1.0))
        gap(line, top=6)
        vmark = widget(bp, unreal.Border, key + "Mark", chip.get_name())
        vmark.set_editor_property("brush_color", unreal.LinearColor(*GOLD))
        vmark.set_editor_property("padding", unreal.Margin(0, 2, 0, 1))
        vmark.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        gap(vmark, top=10)
        vmark.set_visibility(unreal.SlateVisibility.HIDDEN)
        events += [(key, "OnClicked", f"variant:{i}"), (key, "OnHovered", f"vhover:{i}"),
                   (key, "OnUnhovered", f"vunhover:{i}")]

    gap(rule(bp, "MapRule", "DetailsStack"), top=18, bottom=18)
    map_card = widget(bp, unreal.Border, "MapCard", "DetailsStack")
    if CHROME.get("PanelSubtle"):
        map_card.set_editor_property("background", box_brush(CHROME["PanelSubtle"], (0.08, 0.12, 0.08, 0.12)))
        map_card.set_editor_property("brush_color", unreal.LinearColor(1.0, 1.0, 1.0, 1.0))
    else:
        map_card.set_editor_property("brush_color", unreal.LinearColor(0.015, 0.04, 0.06, 0.55))
    map_card.set_editor_property("padding", unreal.Margin(18, 16, 18, 16))
    map_row = widget(bp, unreal.HorizontalBox, "MapRow", map_card.get_name())
    shot = map_image(bp, "MapImage", map_row.get_name(), 248, 140)
    shot.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 28, 0))
    map_words = widget(bp, unreal.VerticalBox, "MapWords", map_row.get_name())
    fill(map_words, 1)
    middle(map_words)
    text_style(widget(bp, unreal.TextBlock, "MapKicker", map_words.get_name()), "CURRENT MAP", 17, ACCENT)
    map_title = widget(bp, unreal.TextBlock, "MapTitle", map_words.get_name())
    text_style(map_title, "", 32, WHITE)
    wrapped(map_title)
    gap(map_title, top=6, bottom=6)
    hint = widget(bp, unreal.TextBlock, "MapHint", map_words.get_name())
    text_style(hint, "Game types shown are available for this map.", 20, (0.64, 0.78, 0.87, 1.0))
    wrapped(hint)

    actions = widget(bp, unreal.HorizontalBox, "Actions", "Root")
    place(actions, (0.39, 0.798), (0.0, 0.0))
    for key, label in (("Select", "SELECT"), ("Back", "BACK")):
        button = menu_button(bp, key, label, actions.get_name(), size=26, events=events,
                             align="center", padding=(40, 16, 40, 16))
        button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 18, 0))
        events.append((key, "OnClicked", key.lower()))
    text_style(footer(bp, hints=(("ENTER", "SELECT"), ("ESC", "BACK"))),
               "CHOOSE A GAME TYPE   /   SELECT TO CONFIRM", 20, GREY)

    if not ui.compile_widget(bp):
        fail(f"{name} does not compile (widget tree)")
    if not ui.add_string_function(bp, "MJ_Event", "Name", ""):
        fail("MJ_Event")
    bind_events(bp, events)
    finish_screen(bp, name)


def flat_style(button, normal, hovered, pressed, padding=(0, 0, 0, 0)):
    """A tinted, imageless button style (rows, column headers, filter chips)."""
    style = button.get_editor_property("widget_style")
    for state, rgba in (("normal", normal), ("hovered", hovered), ("pressed", pressed),
                        ("disabled", (0.03, 0.04, 0.05, 0.25))):
        brush = style.get_editor_property(state)
        brush.set_editor_property("resource_object", None)
        brush.set_editor_property("draw_as", unreal.SlateBrushDrawType.IMAGE)
        brush.set_editor_property("tint_color", unreal.SlateColor(unreal.LinearColor(*rgba)))
        style.set_editor_property(state, brush)
    style.set_editor_property("normal_padding", unreal.Margin(*padding))
    style.set_editor_property("pressed_padding", unreal.Margin(*padding))
    button.set_editor_property("widget_style", style)


def rounded_style(button, radius, normal, hovered, pressed, padding=(0, 0, 0, 0)):
    """flat_style with each state drawn as a box of corner `radius`."""
    flat_style(button, normal, hovered, pressed, padding)
    style = button.get_editor_property("widget_style")
    for state in ("normal", "hovered", "pressed", "disabled"):
        brush = style.get_editor_property(state)
        brush.set_editor_property("draw_as", unreal.SlateBrushDrawType.ROUNDED_BOX)
        outline = brush.get_editor_property("outline_settings")
        outline.set_editor_property("corner_radii", unreal.Vector4(radius, radius, radius, radius))
        outline.set_editor_property("rounding_type", unreal.SlateBrushRoundingType.FIXED_RADIUS)
        outline.set_editor_property("width", 0.0)
        brush.set_editor_property("outline_settings", outline)
        style.set_editor_property(state, brush)
    button.set_editor_property("widget_style", style)


def fill(w, value):
    w.get_editor_property("slot").set_size(unreal.SlateChildSize(value, unreal.SlateSizeRule.FILL))


def middle(w):
    w.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_CENTER)


def swatch(bp, name, parent, width, height, color):
    """A solid block of colour: `<name>` is the Border Lua recolours."""
    box = sized(bp, name + "Size", parent, width=width, height=height)
    ink = widget(bp, unreal.Border, name, box.get_name())
    ink.set_editor_property("brush_color", unreal.LinearColor(*color))
    ink.set_editor_property("padding", unreal.Margin(0))
    return box


def map_image(bp, name, parent, width, height):
    """A map's hub screenshot, `width` by `height`: `<name>` is the Image Lua
    gives the cached cover (KismetRenderingLibrary.ImportFileAsTexture2D) and
    shows; `<name>Note` the line shown in its place until then. The image is
    hidden, not collapsed, so the box keeps its size and nothing moves when
    the picture arrives."""
    box = sized(bp, name + "Size", parent, width=width, height=height)
    frame = widget(bp, unreal.Overlay, name + "Frame", box.get_name())
    back = widget(bp, unreal.Border, name + "Back", frame.get_name())
    back.set_editor_property("brush_color", unreal.LinearColor(0.0, 0.0, 0.0, 0.45))
    image = widget(bp, unreal.Image, name, frame.get_name())
    image.set_visibility(unreal.SlateVisibility.HIDDEN)
    for w in (back, image):
        slot = w.get_editor_property("slot")
        slot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
    note = widget(bp, unreal.TextBlock, name + "Note", frame.get_name())
    text_style(note, "", 18, GREY)
    note.set_editor_property("justification", unreal.TextJustify.CENTER)
    slot = note.get_editor_property("slot")
    slot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
    slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_CENTER)
    return box


# The server table's columns: key, heading, width (None: the rest), centred.
# Header and row cells are fixed-width boxes with the same inner padding, and
# every button's content slot is unpadded, so the columns line up exactly
# whatever the text in them; the last column takes what is left (the rows
# give some of it to the scroll bar).
GAME_COLUMNS = (("Name", "SERVER", 348, False), ("Map", "MAP", 290, False),
                ("Type", "GAME TYPE", 300, False), ("Players", "PLAYERS", 150, True),
                ("Ping", "PING", 170, False), ("State", "STATUS", None, False))
CELL_PAD = 14
SCROLLBAR = (6, 8)   # the list's scroll bar, when it shows: thickness, gap before it
FILTERS = (("Type", "GAME TYPE", True), ("Map", "MAP", True), ("Full", "HIDE FULL", False),
           ("Match", "HIDE IN MATCH", False), ("Have", "MAPS I HAVE", False))
DIM = (0.20, 0.30, 0.36, 1.0)
GREEN = (0.45, 0.88, 0.55, 1.0)
CAPACITY_PIPS = 16


def column(bp, name, parent, width):
    """A table cell: `width` wide (or the rest of the row), clipped, so a long
    value never runs into the next column."""
    if width:
        box = sized(bp, name, parent, width=width)
    else:
        box = widget(bp, unreal.SizeBox, name, parent)
        fill(box, 1)
    box.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
    return box


def unpadded(w):
    """No padding from the slot a button (or size box) gives its content."""
    w.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 0, 0))


def slim_scroll(scroll, name):
    """A list's scroll bar: SCROLLBAR thin, a flat accent thumb on a faint
    track instead of the stock white bar, and focus changes scrolled to."""
    for prop, value in (("scrollbar_thickness", unreal.Vector2D(SCROLLBAR[0], SCROLLBAR[0])),
                        ("scrollbar_padding", unreal.Margin(SCROLLBAR[1], 0, 0, 0)),
                        ("scroll_when_focus_changes", unreal.ScrollWhenFocusChanges.ANIMATED_SCROLL)):
        try:
            scroll.set_editor_property(prop, value)
        except Exception as e:  # an engine without the property: default look
            unreal.log_warning(f"MJOLNIR UI: {name}.{prop}: {e}")
    try:
        bar = scroll.get_editor_property("widget_bar_style")
        for prop, rgba in (("normal_thumb_image", (0.46, 0.79, 0.94, 0.45)),
                           ("hovered_thumb_image", (0.46, 0.79, 0.94, 0.8)),
                           ("dragged_thumb_image", (0.46, 0.79, 0.94, 1.0)),
                           ("vertical_background_image", (0.0, 0.0, 0.0, 0.3)),
                           ("vertical_top_slot_image", (0.0, 0.0, 0.0, 0.3)),
                           ("vertical_bottom_slot_image", (0.0, 0.0, 0.0, 0.3))):
            brush = bar.get_editor_property(prop)
            brush.set_editor_property("resource_object", None)
            brush.set_editor_property("draw_as", unreal.SlateBrushDrawType.IMAGE)
            brush.set_editor_property("tint_color", unreal.SlateColor(unreal.LinearColor(*rgba)))
            bar.set_editor_property(prop, brush)
        scroll.set_editor_property("widget_bar_style", bar)
    except Exception as e:
        unreal.log_warning(f"MJOLNIR UI: {name} scroll bar style: {e}")


DETAILS_WIDTH = 640            # FIND GAMES' details panel, inside its padding
PANEL_SIDES = 32 + 32          # a panel's own left and right padding


def code_bar(bp, events):
    """JOIN WITH CODE, over FIND GAMES' details panel and as wide, on the
    filter chips' line (MJOLNIRLobby share.lua; collapsed until Lua shows it,
    so a Lobby from before it draws no dead box).

    `CodeBox` is an EditableTextBox that hides what is typed: a join code is
    a private game's key, and players stream. `CodeShow` is its eye
    (MJ_Event("code_show")), `CodeJoin` joins (MJ_Event("code_join")). The
    box's OnTextCommitted is MJ_Event("code_commit"); Lua joins on it only
    while the box still has the keyboard, which is Enter and not a click
    elsewhere."""
    # As tall as the filter chips on its line (56 with the fonts Lua sets).
    size = sized(bp, "CodeBarSize", "Root", width=DETAILS_WIDTH + PANEL_SIDES, height=56)
    place(size, (0.94, 0.205), (1.0, 0.0))
    bar = widget(bp, unreal.HorizontalBox, "CodeBar", size.get_name())
    bar.set_visibility(unreal.SlateVisibility.COLLAPSED)
    field = widget(bp, unreal.Border, "CodeField", "CodeBar")
    if CHROME.get("PanelSubtle"):
        field.set_editor_property("background", box_brush(CHROME["PanelSubtle"], (0.08, 0.12, 0.08, 0.12)))
        field.set_editor_property("brush_color", unreal.LinearColor(1.0, 1.0, 1.0, 1.0))
    else:
        rounded(field, 8, (0.005, 0.018, 0.03, 0.82))
    field.set_editor_property("padding", unreal.Margin(16, 0, 4, 0))
    fill(field, 1)
    row = widget(bp, unreal.HorizontalBox, "CodeRow", field.get_name())
    row.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_CENTER)
    box = widget(bp, unreal.EditableTextBox, "CodeBox", row.get_name())
    box.set_editor_property("hint_text", unreal.Text("JOIN WITH CODE"))
    box.set_editor_property("is_password", True)
    box.set_editor_property("clear_keyboard_focus_on_commit", False)
    text_input_style(box, 21)
    fill(box, 1)
    middle(box)
    eye = widget(bp, unreal.Button, "CodeShow", row.get_name())
    flat_style(eye, (0, 0, 0, 0), (0.12, 0.32, 0.43, 0.8), (0.20, 0.48, 0.60, 0.95), padding=(10, 8, 10, 8))
    middle(eye)
    eye_icons(bp, "Code", "CodeShow", 28)
    # 8 above and below a 36-high label, with the button's edge of 4, is the
    # bar's 56: at 10 the button asked for 60 and was squeezed.
    join = widget(bp, unreal.Button, "CodeJoin", "CodeBar")
    row_button_style(join, padding=(24, 8, 24, 8))
    join.get_editor_property("slot").set_padding(unreal.Margin(8, 0, 0, 0))
    label = widget(bp, unreal.TextBlock, "CodeJoinLabel", "CodeJoin")
    text_style(label, "JOIN", 21, WHITE)
    events += [("CodeBox", "OnTextCommitted", "code_commit"), ("CodeShow", "OnClicked", "code_show"),
               ("CodeJoin", "OnClicked", "code_join")]


def build_find_games():
    """Public games from the hub as a server table: filter chips, sortable
    columns, rows that line up, and the chosen game's details with JOIN and
    QUICK JOIN (docs/multiplayer_servers.md), and JOIN WITH CODE over the
    details. MJOLNIRLobby fills every text and colour.

    Names an older MJOLNIRLobby relies on are kept (Game<i>, Game<i>Label,
    GameKicker, GameTitle, GameDetails, Join, Refresh, Back, Empty, Status),
    so a newer runtime pack still works with it."""
    name = "WBP_MJOLNIRFindGames"
    bp = fresh_widget(name, unreal.CommonActivatableWidget)
    screen_canvas(bp)
    screen_header(bp, "FIND GAMES", "MULTIPLAYER")
    events = []

    # Filters: two cycling chips (a caption and a value) and three toggles
    # (a check square and a label). Lua colours the squares and values.
    bar = widget(bp, unreal.HorizontalBox, "Filters", "Root")
    place(bar, (0.06, 0.205), (0.0, 0.0))
    for key, label, cycles in FILTERS:
        chip = widget(bp, unreal.Button, f"Filter{key}", "Filters")
        row_button_style(chip, padding=(18, 10, 20, 10))
        chip.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 10, 0))
        inner = widget(bp, unreal.HorizontalBox, f"Filter{key}Row", chip.get_name())
        unpadded(inner)
        if cycles:
            caption = widget(bp, unreal.TextBlock, f"Filter{key}Caption", inner.get_name())
            text_style(caption, label, 17, ACCENT)
            middle(caption)
            value = widget(bp, unreal.TextBlock, f"Filter{key}Value", inner.get_name())
            text_style(value, "ALL", 21, WHITE)
            value.get_editor_property("slot").set_padding(unreal.Margin(12, 0, 0, 0))
            middle(value)
        else:
            check = swatch(bp, f"Filter{key}Check", inner.get_name(), 16, 16, DIM)
            middle(check)
            text = widget(bp, unreal.TextBlock, f"Filter{key}Label", inner.get_name())
            text_style(text, label, 20, WHITE)
            text.get_editor_property("slot").set_padding(unreal.Margin(12, 0, 0, 0))
            middle(text)
        events.append((chip.get_name(), "OnClicked", f"filter:{key.lower()}"))
    code_bar(bp, events)

    # The table.
    table = panel(bp, "ListPanel", "Root", padding=(16, 16, 16, 16))
    place(table, (0.06, 0.265), (0.0, 0.0))
    sized(bp, "ListSize", "ListPanel", width=1488)
    widget(bp, unreal.VerticalBox, "ListStack", "ListSize")
    top_rule(bp, "ListRule", "ListStack")
    caption = widget(bp, unreal.HorizontalBox, "ListCaption", "ListStack")
    caption.get_editor_property("slot").set_padding(unreal.Margin(14, 8, 18, 6))
    count = widget(bp, unreal.TextBlock, "ListCount", "ListCaption")
    text_style(count, "PUBLIC GAMES", 18, ACCENT)
    fill(count, 1)
    order = widget(bp, unreal.TextBlock, "ListOrder", "ListCaption")
    text_style(order, "", 18, GREY)

    header = widget(bp, unreal.HorizontalBox, "TableHeader", "ListStack")
    header.get_editor_property("slot").set_padding(unreal.Margin(10, 6, 10, 6))
    sized(bp, "TableHeaderStripe", "TableHeader", width=4)
    for key, title, width, centred in GAME_COLUMNS:
        box = column(bp, f"Head{key}Size", "TableHeader", width)
        cell = widget(bp, unreal.Button, f"Head{key}", box.get_name())
        unpadded(cell)
        flat_style(cell, (0, 0, 0, 0), (0.12, 0.32, 0.43, 0.45), (0.20, 0.48, 0.60, 0.7),
                   padding=(CELL_PAD, 8, CELL_PAD, 8))
        inner = widget(bp, unreal.HorizontalBox, f"Head{key}Row", cell.get_name())
        unpadded(inner)
        if centred:
            inner.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
        else:
            inner.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_LEFT)
        label = widget(bp, unreal.TextBlock, f"Head{key}Label", inner.get_name())
        text_style(label, title, 17, GREY)
        middle(label)
        arrow = widget(bp, unreal.TextBlock, f"Head{key}Sort", inner.get_name())
        text_style(arrow, "", 14, GOLD)
        arrow.get_editor_property("slot").set_padding(unreal.Margin(8, 0, 0, 0))
        middle(arrow)
        events.append((cell.get_name(), "OnClicked", f"sort:{key.lower()}"))
    sized(bp, "TableHeaderScrollGap", "TableHeader", width=sum(SCROLLBAR))
    rule(bp, "TableHeaderRule", "ListStack")

    rows = sized(bp, "RowsSize", "ListStack", height=676)
    rows.get_editor_property("slot").set_padding(unreal.Margin(6, 8, 6, 4))
    scroll = widget(bp, unreal.ScrollBox, "GameList", "RowsSize")
    slim_scroll(scroll, "GameList")
    empty = widget(bp, unreal.TextBlock, "Empty", "GameList")
    text_style(empty, "", 26, (0.64, 0.78, 0.87, 1.0))
    wrapped(empty)
    empty.get_editor_property("slot").set_padding(unreal.Margin(24, 24, 24, 24))

    for i in range(GAME_ROWS):
        row = widget(bp, unreal.Button, f"Game{i}", "GameList")
        row_button_style(row, padding=(0, 0, 0, 0))
        row.set_visibility(unreal.SlateVisibility.COLLAPSED)
        gap(row, bottom=4)
        cols = widget(bp, unreal.HorizontalBox, f"GameCols{i}", row.get_name())
        unpadded(cols)
        cols.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        cols.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
        stripe = sized(bp, f"GameStripeSize{i}", cols.get_name(), width=4)
        ink = widget(bp, unreal.Border, f"GameStripe{i}", stripe.get_name())
        ink.set_editor_property("brush_color", unreal.LinearColor(*ACCENT))
        for key, _, width, centred in GAME_COLUMNS:
            box = column(bp, f"Game{key}Size{i}", cols.get_name(), width)
            middle(box)
            cell = widget(bp, unreal.VerticalBox, f"Game{key}Cell{i}", box.get_name())
            cell.get_editor_property("slot").set_padding(unreal.Margin(CELL_PAD, 9, CELL_PAD, 9))
            justify = unreal.TextJustify.CENTER if centred else unreal.TextJustify.LEFT
            if key == "Ping":
                line = widget(bp, unreal.HorizontalBox, f"GamePingLine{i}", cell.get_name())
                for b, height in enumerate((8, 13, 18, 23)):
                    bar = swatch(bp, f"GamePing{i}Bar{b}", line.get_name(), 5, height, DIM)
                    bar.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_BOTTOM)
                    bar.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 3, 0))
                value = widget(bp, unreal.TextBlock, f"GamePing{i}", line.get_name())
                text_style(value, "", 21, WHITE)
                value.get_editor_property("slot").set_padding(unreal.Margin(10, 0, 0, 0))
                value.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_BOTTOM)
                continue
            # The server name's block keeps the old row label's name.
            main = widget(bp, unreal.TextBlock, f"Game{i}Label" if key == "Name" else f"Game{key}{i}",
                          cell.get_name())
            text_style(main, "", {"Name": 24, "Players": 24, "State": 20}.get(key, 22), WHITE)
            main.set_editor_property("justification", justify)
            main.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
            note = widget(bp, unreal.TextBlock, f"Game{key}Note{i}", cell.get_name())
            text_style(note, "", 16, GREY)
            note.set_editor_property("justification", justify)
            note.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
            note.get_editor_property("slot").set_padding(unreal.Margin(0, 3, 0, 0))
        events += [(f"Game{i}", "OnClicked", f"game:{i}"), (f"Game{i}", "OnHovered", f"hover:{i}"),
                   (f"Game{i}", "OnUnhovered", f"unhover:{i}")]

    # The chosen game.
    details = panel(bp, "Details", "Root")
    place(details, (0.94, 0.265), (1.0, 0.0))
    sized(bp, "DetailsSize", "Details", width=DETAILS_WIDTH)
    widget(bp, unreal.VerticalBox, "DetailsStack", "DetailsSize")
    top_rule(bp, "DetailsRule", "DetailsStack")
    # The kicker, title and host beside the map's screenshot, which adds no
    # height: the panel already reaches the footer with a long game.
    head = widget(bp, unreal.HorizontalBox, "GameHead", "DetailsStack")
    gap(head, bottom=22)
    head_text = widget(bp, unreal.VerticalBox, "GameHeadText", "GameHead")
    fill(head_text, 1)
    kicker = widget(bp, unreal.TextBlock, "GameKicker", "GameHeadText")
    text_style(kicker, "", 18, ACCENT)
    gap(kicker, bottom=10)
    title = widget(bp, unreal.TextBlock, "GameTitle", "GameHeadText")
    text_style(title, "", 42, WHITE)
    wrapped(title)
    host = widget(bp, unreal.TextBlock, "GameHost", "GameHeadText")
    text_style(host, "", 21, GREY)
    gap(host, top=6)
    shot = map_image(bp, "MapImage", "GameHead", 192, 108)
    shot.get_editor_property("slot").set_padding(unreal.Margin(16, 0, 0, 0))
    gap(rule(bp, "InfoRule", "DetailsStack"), bottom=14)
    for key, label in (("Map", "MAP"), ("Type", "GAME TYPE"), ("Players", "PLAYERS"), ("Ping", "PING"),
                       ("Region", "REGION"), ("Version", "VERSION")):
        line = widget(bp, unreal.HorizontalBox, f"Info{key}", "DetailsStack")
        gap(line, top=7, bottom=7)
        size = sized(bp, f"Info{key}LabelSize", line.get_name(), width=190)
        middle(size)
        text_style(widget(bp, unreal.TextBlock, f"Info{key}Label", size.get_name()), label, 17, GREY)
        value = widget(bp, unreal.TextBlock, f"Info{key}Value", line.get_name())
        text_style(value, "", 24, WHITE)
        value.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        fill(value, 1)
        middle(value)
        if key == "Players":
            # One pip per slot: filled for each player, hidden past the cap.
            pips = widget(bp, unreal.HorizontalBox, "Pips", "DetailsStack")
            pips.get_editor_property("slot").set_padding(unreal.Margin(190, 2, 0, 8))
            for p in range(CAPACITY_PIPS):
                pip = swatch(bp, f"Pip{p}", "Pips", 20, 8, DIM)
                pip.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 5, 0))
    info = widget(bp, unreal.TextBlock, "GameDetails", "DetailsStack")
    text_style(info, "", 21, GOLD)
    wrapped(info)
    gap(info, top=14, bottom=22)
    gap(rule(bp, "ActionsRule", "DetailsStack"), bottom=18)
    join = menu_button(bp, "Join", "JOIN", "DetailsStack", size=28, events=events,
                       align="center", padding=(36, 16, 36, 16))
    events.append(("Join", "OnClicked", "join"))
    gap(join, bottom=12)
    actions = widget(bp, unreal.HorizontalBox, "Actions", "DetailsStack")
    for idx, (key, label, event) in enumerate((("QuickJoin", "QUICK JOIN", "quickjoin"),
                                               ("Refresh", "REFRESH", "refresh"),
                                               ("Back", "BACK", "back"))):
        button = menu_button(bp, key, label, actions.get_name(), size=19, events=events,
                             align="center", padding=(14, 14, 14, 14))
        fill(button, 1)
        button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 10 if idx < 2 else 0, 0))
        events.append((key, "OnClicked", event))
    footer(bp, hints=(("ENTER", "JOIN GAME"), ("ESC", "BACK")))

    if not ui.compile_widget(bp):
        fail(f"{name} does not compile (widget tree)")
    if not ui.add_string_function(bp, "MJ_Event", "Name", ""):
        fail("MJ_Event")
    bind_events(bp, events)
    finish_screen(bp, name)


VOTE_OPTIONS = 4
RESULT_ROWS = 18  # sixteen players and the two team headings
RESULT_AVATAR = 34
POST_TOP = 0.2            # both panels' top, just under the emblem
VOTE_WIDTH = 900          # the vote panel's content, two tiles across (MJOLNIRLobby drawVote's BAR)
VOTE_COVER = (432, 243)   # an option's map cover, 16:9 (drawVote's SHARE: its width)
VOTE_RIM = 3              # the ring round a tile, and the button's edge inside it
VOTE_GAP = 12


def vote_tile(bp, i, parent, events):
    """One option of the vote: a tile that is all the button `Vote<i>`
    (MJ_Event "vote:<i>"). The map's cover `VoteImage<i>` fills it; a band
    over its foot holds the game type's icon `VoteModeIcon<i>` on a disc
    (`VoteEmblemSize<i>`, collapsed until Lua has the icon), the map
    `Vote<i>Label`, the game type `VoteMode<i>` and the votes `VoteCount<i>`;
    along the bottom edge, the option's share of the votes, a bar whose width
    Lua sets (`VoteShareSize<i>`, 0 to the cover's width). Two pills at the
    top, collapsed until Lua shows them: `VoteTag<i>` (PLAY AGAIN, NEXT GAME,
    DOWNLOAD: `VoteTagText<i>`) and `VoteMine<i>` (YOUR VOTE). `VoteRow<i>`,
    round the button, is a ring Lua colours for your vote and the winner.

    Every text is clipped to the tile, so a long map name ends in an
    ellipsis instead of running out of the panel. An older MJOLNIRLobby
    writes the whole option ("AGAIN  /  MAP  /  MODE") in Vote<i>Label and
    leaves the rest as cooked."""
    ring = rounded(widget(bp, unreal.Border, f"VoteRow{i}", parent), 7, (0, 0, 0, 0), padding=VOTE_RIM)
    button = widget(bp, unreal.Button, f"Vote{i}", ring.get_name())
    rounded_style(button, 4, (0.02, 0.05, 0.075, 0.7), (*ACCENT[:3], 0.7), (*ACCENT[:3], 0.95),
                  padding=(VOTE_RIM,) * 4)
    events.append((f"Vote{i}", "OnClicked", f"vote:{i}"))
    events.append((f"Vote{i}", "OnHovered", f"btn_hover:Vote{i}"))
    # A fixed size: the band's words never widen the tile.
    size = sized(bp, f"VoteTileSize{i}", button.get_name(), *VOTE_COVER)
    unpadded(size)
    size.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
    tile = widget(bp, unreal.Overlay, f"VoteTile{i}", size.get_name())
    map_image(bp, f"VoteImage{i}", tile.get_name(), *VOTE_COVER)

    band = widget(bp, unreal.Border, f"VoteBand{i}", tile.get_name())
    band.set_editor_property("brush_color", unreal.LinearColor(0.0, 0.01, 0.02, 0.82))
    band.set_editor_property("padding", unreal.Margin(12, 10, 18, 13))
    slot = band.get_editor_property("slot")
    slot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
    slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_BOTTOM)
    info = widget(bp, unreal.HorizontalBox, f"VoteInfo{i}", band.get_name())
    emblem_size = sized(bp, f"VoteEmblemSize{i}", info.get_name(), width=54, height=54)
    middle(emblem_size)
    emblem_size.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 14, 0))
    emblem_size.set_visibility(unreal.SlateVisibility.COLLAPSED)
    emblem = medallion(bp, f"VoteEmblem{i}", emblem_size.get_name(), padding=10)
    icon = widget(bp, unreal.Image, f"VoteModeIcon{i}", emblem.get_name())
    icon.set_visibility(unreal.SlateVisibility.HIDDEN)
    words = widget(bp, unreal.VerticalBox, f"VoteWords{i}", info.get_name())
    fill(words, 1)
    middle(words)
    words.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
    for key, size_px, color in ((f"Vote{i}Label", 27, WHITE), (f"VoteMode{i}", 18, ACCENT)):
        line = widget(bp, unreal.TextBlock, key, words.get_name())
        text_style(line, "", size_px, color)
        line.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
    gap(line, top=3)
    count = widget(bp, unreal.TextBlock, f"VoteCount{i}", info.get_name())
    text_style(count, "", 40, GOLD, face="Bold")
    count.set_editor_property("justification", unreal.TextJustify.RIGHT)
    middle(count)
    count.get_editor_property("slot").set_padding(unreal.Margin(10, 0, 0, 0))

    share = sized(bp, f"VoteShareSize{i}", tile.get_name(), height=5)
    share.set_width_override(0)
    slot = share.get_editor_property("slot")
    slot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_LEFT)
    slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_BOTTOM)
    ink = widget(bp, unreal.Border, f"VoteShare{i}", share.get_name())
    ink.set_editor_property("brush_color", unreal.LinearColor(*GOLD))
    ink.set_editor_property("padding", unreal.Margin(0))

    for key, word, color, align in (
            ("VoteTag", "PLAY AGAIN", GOLD, unreal.HorizontalAlignment.H_ALIGN_LEFT),
            ("VoteMine", "YOUR VOTE", ACCENT, unreal.HorizontalAlignment.H_ALIGN_RIGHT)):
        pill = rounded(widget(bp, unreal.Border, f"{key}{i}", tile.get_name()), 4, color)
        pill.set_editor_property("padding", unreal.Margin(12, 5, 12, 5))
        slot = pill.get_editor_property("slot")
        slot.set_horizontal_alignment(align)
        slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_TOP)
        slot.set_padding(unreal.Margin(12, 12, 12, 0))
        pill.set_visibility(unreal.SlateVisibility.COLLAPSED)
        text_style(widget(bp, unreal.TextBlock, f"{key}Text{i}", pill.get_name()), word, 15,
                   (0.01, 0.03, 0.05, 1.0), face="Bold")
    return ring


POST_TABS = ("OVERVIEW", "SCOREBOARD", "TIMELINE")
POST_PAGE = 608            # minimum for two-line medal captions and the bests below them
POD_MEDALS = 5             # medals on a podium card
POD_MEDAL = 58             # a podium medal's side
POD_INK = ((1.0, 0.80, 0.35, 1.0), (0.78, 0.84, 0.90, 1.0), (0.85, 0.56, 0.36, 1.0))  # gold, silver, bronze
MINE_MEDALS = 9            # the local player's own, in a row
MINE_MEDAL = 64
CHART = (1096, 290)        # the score chart's plot (MJOLNIRLobby postgame.lua CHART)
CHART_SERIES = 4           # lines on it
CHART_POINTS = 48          # points a line (MJOLNIRHud scoreboard.lua Board.POINTS)
CHART_LINE = 3             # a line's thickness
CHART_END = 10             # the dot at a line's end
BARS = 30                  # kills-a-minute bars
BAR_HEIGHT = 100           # the tallest one (postgame.lua BAR)
POST_COLUMNS = (("Medals", "MEDALS", 1.5, unreal.TextJustify.CENTER),)
SERIES_INK = ((1.0, 0.80, 0.35, 1.0), (0.46, 0.79, 0.94, 1.0), (1.0, 0.45, 0.40, 1.0), (0.55, 0.90, 0.60, 1.0))


def overlay_slot(w, horizontal, vertical):
    slot = w.get_editor_property("slot")
    slot.set_horizontal_alignment(horizontal)
    slot.set_vertical_alignment(vertical)
    return slot


def medal_slot(bp, name, parent, size):
    """A medal: `<name>Size` (collapsed until Lua fills it) holding the disc
    `<name>Disc` and rim `<name>Ring` (tinted with the medal's colour), then
    either the glyph `<name>Glyph` or the numeral `<name>Mark` (a multi-kill's
    x2, a spree's 5), and `<name>Count` at the corner when it was earned more
    than once."""
    centre = (unreal.HorizontalAlignment.H_ALIGN_CENTER, unreal.VerticalAlignment.V_ALIGN_CENTER)
    box = sized(bp, name + "Size", parent, width=size, height=size)
    box.set_visibility(unreal.SlateVisibility.COLLAPSED)
    over = widget(bp, unreal.Overlay, name + "Over", box.get_name())
    for layer in ("Disc", "Ring"):
        image = widget(bp, unreal.Image, name + layer, over.get_name())
        overlay_slot(image, unreal.HorizontalAlignment.H_ALIGN_FILL, unreal.VerticalAlignment.V_ALIGN_FILL)
    glyph = sized(bp, name + "GlyphSize", over.get_name(), width=size * 0.46, height=size * 0.46)
    overlay_slot(glyph, *centre)
    widget(bp, unreal.Image, name + "Glyph", glyph.get_name())
    mark = widget(bp, unreal.TextBlock, name + "Mark", over.get_name())
    text_style(mark, "", int(size * 0.30), WHITE, face="Bold")
    overlay_slot(mark, *centre)
    count = widget(bp, unreal.TextBlock, name + "Count", over.get_name())
    text_style(count, "", max(12, int(size * 0.24)), WHITE, face="Bold")
    shadowed(count)
    overlay_slot(count, unreal.HorizontalAlignment.H_ALIGN_RIGHT, unreal.VerticalAlignment.V_ALIGN_BOTTOM)
    return box


def post_overview(bp):
    """The overview page: the top three as cards (`Pod<k>`: avatar, place,
    name, score, a line of kills and deaths, their medals), the local
    player's medals with their names (`Mine<j>`), and the match's bests
    (`Best<k>`)."""
    page = widget(bp, unreal.VerticalBox, "PageOverview", "Pages")
    page.set_visibility(unreal.SlateVisibility.COLLAPSED)
    podium = widget(bp, unreal.HorizontalBox, "Podium", "PageOverview")
    for k in range(3):
        card = rounded(widget(bp, unreal.Border, f"Pod{k}", "Podium"), 10,
                       (0.05, 0.12, 0.16, 0.92) if k == 0 else (0.03, 0.09, 0.13, 0.85), 18)
        brush = card.get_editor_property("background")
        outline = brush.get_editor_property("outline_settings")
        outline.set_editor_property("width", 2.0 if k == 0 else 1.0)
        outline.set_editor_property("color", unreal.SlateColor(unreal.LinearColor(*POD_INK[k][:3], 0.9 if k == 0 else 0.35)))
        brush.set_editor_property("outline_settings", outline)
        card.set_editor_property("background", brush)
        fill(card, 1)
        card.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 0 if k == 2 else 14, 0))
        card.set_visibility(unreal.SlateVisibility.HIDDEN)
        widget(bp, unreal.VerticalBox, f"PodStack{k}", f"Pod{k}")
        gap(swatch(bp, f"PodAccent{k}", f"PodStack{k}", 56, 4, POD_INK[k]), bottom=10)
        top = widget(bp, unreal.HorizontalBox, f"PodTop{k}", f"PodStack{k}")
        face = sized(bp, f"PodAvatarSize{k}", top.get_name(), width=60, height=60)
        middle(face)
        face.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 14, 0))
        round_image(widget(bp, unreal.Image, f"PodAvatar{k}", face.get_name()), 60)
        words = widget(bp, unreal.VerticalBox, f"PodWords{k}", top.get_name())
        fill(words, 1)
        middle(words)
        text_style(widget(bp, unreal.TextBlock, f"PodPlace{k}", words.get_name()), "", 16, POD_INK[k])
        name = widget(bp, unreal.TextBlock, f"PodName{k}", words.get_name())
        text_style(name, "", 25, WHITE)
        name.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        name.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
        score = widget(bp, unreal.TextBlock, f"PodScore{k}", f"PodStack{k}")
        text_style(score, "", 60 if k == 0 else 50, WHITE, face="Bold")
        gap(score, top=2)
        text_style(widget(bp, unreal.TextBlock, f"PodLine{k}", f"PodStack{k}"), "", 17, GREY)
        medals = widget(bp, unreal.HorizontalBox, f"PodMedals{k}", f"PodStack{k}")
        gap(medals, top=10)
        for j in range(POD_MEDALS):
            slot = medal_slot(bp, f"PodMedal{k}_{j}", medals.get_name(), POD_MEDAL)
            slot.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 8, 0))

    kicker = widget(bp, unreal.TextBlock, "MineKicker", "PageOverview")
    text_style(kicker, "YOUR MEDALS", 18, ACCENT)
    gap(kicker, top=16, bottom=10)
    mine = widget(bp, unreal.HorizontalBox, "MineRow", "PageOverview")
    for j in range(MINE_MEDALS):
        cell = sized(bp, f"MineCell{j}", mine.get_name(), width=120)
        cell.set_visibility(unreal.SlateVisibility.COLLAPSED)
        stack = widget(bp, unreal.VerticalBox, f"MineStack{j}", cell.get_name())
        disc = medal_slot(bp, f"Mine{j}", stack.get_name(), MINE_MEDAL)
        disc.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
        caption = widget(bp, unreal.TextBlock, f"Mine{j}Cap", stack.get_name())
        text_style(caption, "", 14, WHITE)
        caption.set_editor_property("justification", unreal.TextJustify.CENTER)
        wrapped(caption)
        gap(caption, top=6)
    note = widget(bp, unreal.TextBlock, "MineNote", "PageOverview")
    text_style(note, "", 17, GREY)

    gap(rule(bp, "BestsRule", "PageOverview"), top=14, bottom=10)
    bests = widget(bp, unreal.HorizontalBox, "Bests", "PageOverview")
    for k in range(4):
        tile = widget(bp, unreal.VerticalBox, f"Best{k}", "Bests")
        fill(tile, 1)
        text_style(widget(bp, unreal.TextBlock, f"Best{k}Label", tile.get_name()), "", 15, ACCENT)
        value = widget(bp, unreal.TextBlock, f"Best{k}Value", tile.get_name())
        text_style(value, "", 26, WHITE, face="Bold")
        who = widget(bp, unreal.TextBlock, f"Best{k}Name", tile.get_name())
        text_style(who, "", 17, GREY)
        who.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        who.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)


def post_timeline(bp):
    """The match over time: each of the top players' scores as a line
    (`Seg<s>_<i>`, placed by Lua on the `Chart` canvas), then the kills of
    every minute as bars (`Bar<i>Size`, sized by Lua)."""
    page = widget(bp, unreal.VerticalBox, "PageTimeline", "Pages")
    page.set_visibility(unreal.SlateVisibility.COLLAPSED)
    head = widget(bp, unreal.HorizontalBox, "ChartHead", "PageTimeline")
    kicker = widget(bp, unreal.TextBlock, "ChartKicker", "ChartHead")
    text_style(kicker, "SCORE OVER TIME", 18, ACCENT)
    fill(kicker, 1)
    middle(kicker)
    for s in range(CHART_SERIES):
        key = sized(bp, f"LegendSize{s}", "ChartHead")
        # Four names plus their gaps must still leave room for the title.
        key.set_max_desired_width(190)
        key.set_visibility(unreal.SlateVisibility.COLLAPSED)
        key.get_editor_property("slot").set_padding(unreal.Margin(18, 0, 0, 0))
        middle(key)
        row = widget(bp, unreal.HorizontalBox, f"LegendRow{s}", key.get_name())
        middle(swatch(bp, f"LegendInk{s}", row.get_name(), 14, 14, SERIES_INK[s]))
        label = widget(bp, unreal.TextBlock, f"Legend{s}", row.get_name())
        text_style(label, "", 17, WHITE)
        fill(label, 1)
        label.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        label.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
        label.get_editor_property("slot").set_padding(unreal.Margin(8, 0, 0, 0))
        middle(label)
    plot = sized(bp, "ChartSize", "PageTimeline", width=CHART[0], height=CHART[1])
    gap(plot, top=12)
    widget(bp, unreal.CanvasPanel, "Chart", "ChartSize")
    back = widget(bp, unreal.Border, "ChartBack", "Chart")
    back.set_editor_property("brush_color", unreal.LinearColor(0.02, 0.06, 0.09, 0.55))
    stretch(back)
    for g in range(4):
        line = widget(bp, unreal.Border, f"ChartGrid{g}", "Chart")
        line.set_editor_property("brush_color", unreal.LinearColor(*LINE))
        slot = line.get_editor_property("slot")
        slot.set_position(unreal.Vector2D(0, CHART[1] * g / 4))
        slot.set_size(unreal.Vector2D(CHART[0], 1))
    top = widget(bp, unreal.TextBlock, "ChartMax", "Chart")
    text_style(top, "", 15, GREY)
    top.get_editor_property("slot").set_position(unreal.Vector2D(8, 4))
    top.get_editor_property("slot").set_auto_size(True)
    # A line is its segments: thin Borders Lua places, sizes and turns about
    # their left end (`Seg<s>_<i>`), then a dot at the end (`End<s>`) with
    # the final score beside it (`EndLabel<s>`).
    for s in range(CHART_SERIES):
        for i in range(CHART_POINTS - 1):
            seg = widget(bp, unreal.Border, f"Seg{s}_{i}", "Chart")
            seg.set_editor_property("brush_color", unreal.LinearColor(*SERIES_INK[s]))
            seg.set_editor_property("padding", unreal.Margin(0))
            seg.set_editor_property("render_transform_pivot", unreal.Vector2D(0.0, 0.5))
            seg.set_visibility(unreal.SlateVisibility.COLLAPSED)
            slot = seg.get_editor_property("slot")
            slot.set_position(unreal.Vector2D(0, 0))
            slot.set_size(unreal.Vector2D(CHART_LINE, CHART_LINE))
    for s in range(CHART_SERIES):
        end = rounded(widget(bp, unreal.Border, f"End{s}", "Chart"), CHART_END / 2, SERIES_INK[s])
        end.set_visibility(unreal.SlateVisibility.COLLAPSED)
        slot = end.get_editor_property("slot")
        slot.set_position(unreal.Vector2D(0, 0))
        slot.set_size(unreal.Vector2D(CHART_END, CHART_END))
        label = widget(bp, unreal.TextBlock, f"EndLabel{s}", "Chart")
        text_style(label, "", 17, SERIES_INK[s], face="Bold")
        shadowed(label)
        label.set_visibility(unreal.SlateVisibility.COLLAPSED)
        label.get_editor_property("slot").set_auto_size(True)
    axis = widget(bp, unreal.HorizontalBox, "ChartAxis", "PageTimeline")
    gap(axis, top=6)
    start = widget(bp, unreal.TextBlock, "ChartStart", "ChartAxis")
    text_style(start, "0:00", 15, GREY)
    fill(start, 1)
    text_style(widget(bp, unreal.TextBlock, "ChartEnd", "ChartAxis"), "", 15, GREY)

    bars_head = widget(bp, unreal.HorizontalBox, "BarsHead", "PageTimeline")
    gap(bars_head, top=16, bottom=10)
    kicker = widget(bp, unreal.TextBlock, "BarsKicker", "BarsHead")
    text_style(kicker, "KILLS A MINUTE", 18, ACCENT)
    fill(kicker, 1)
    text_style(widget(bp, unreal.TextBlock, "BarsNote", "BarsHead"), "", 17, GREY)
    tray = sized(bp, "BarsSize", "PageTimeline", height=BAR_HEIGHT)
    widget(bp, unreal.HorizontalBox, "Bars", "BarsSize")
    for i in range(BARS):
        bar = sized(bp, f"Bar{i}Size", "Bars", width=CHART[0] / BARS - 6, height=2)  # Lua sets both
        bar.set_visibility(unreal.SlateVisibility.COLLAPSED)
        slot = bar.get_editor_property("slot")
        slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_BOTTOM)
        slot.set_padding(unreal.Margin(0, 0, 6, 0))
        ink = widget(bp, unreal.Border, f"Bar{i}", bar.get_name())
        ink.set_editor_property("brush_color", unreal.LinearColor(*ACCENT))
        ink.set_editor_property("padding", unreal.Margin(0))
    gap(rule(bp, "BarsRule", "PageTimeline"), bottom=6)
    widget(bp, unreal.HorizontalBox, "BarsAxis", "PageTimeline")
    start = widget(bp, unreal.TextBlock, "BarsStart", "BarsAxis")
    text_style(start, "0:00", 15, GREY)
    fill(start, 1)
    text_style(widget(bp, unreal.TextBlock, "BarsEnd", "BarsAxis"), "", 15, GREY)


def build_post_game(icons):
    """After a match, on the menu: the final standings, and the vote on the
    next game. Every fireteam member votes; the host can start the leader
    at once or go back to the lobby (docs/multiplayer_postgame.md)."""
    name = "WBP_MJOLNIRPostGame"
    bp = fresh_widget(name, unreal.CommonActivatableWidget)
    screen_canvas(bp)
    screen_header(bp, "POST-GAME", "CUSTOM GAME")

    results = panel(bp, "Results", "Root")
    place(results, (0.06, POST_TOP), (0.0, 0.0))
    sized(bp, "ResultsSize", "Results", width=1160)
    widget(bp, unreal.VerticalBox, "ResultsStack", "ResultsSize")
    top_rule(bp, "ResultsRule", "ResultsStack")
    kicker = widget(bp, unreal.TextBlock, "ResultsKicker", "ResultsStack")
    text_style(kicker, "FINAL STANDINGS", 18, ACCENT)
    gap(kicker, bottom=12)
    winner = widget(bp, unreal.TextBlock, "Winner", "ResultsStack")
    text_style(winner, "", 46, WHITE)
    # Keep both the start of the name and "WINS" on the headline.
    winner.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.MIDDLE_ELLIPSIS)
    winner.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
    summary = widget(bp, unreal.TextBlock, "Summary", "ResultsStack")
    text_style(summary, "", 24, GREY)
    wrapped(summary)
    gap(summary, top=10, bottom=18)

    # Hard references keep every glyph in the cook and load them with this
    # screen; Lua finds the textures by path (a medal is a disc, a rim and
    # one of the feed's glyphs).
    palette = widget(bp, unreal.HorizontalBox, "IconPalette", "Root")
    place(palette, (0.0, 0.0), (0.0, 0.0))
    palette.set_visibility(unreal.SlateVisibility.COLLAPSED)
    for icon_name, texture in icons.items():
        image = widget(bp, unreal.Image, "Palette" + icon_name, palette.get_name())
        image.set_brush_from_texture(texture, False)

    # Three pages under the winner (Tab<i>, MJ_Event "tab:<i>"): the overview
    # (the podium, your medals, the match's bests), the scoreboard, and the
    # match over time. The tabs and the two new pages start collapsed: an
    # older MJOLNIRLobby knows only the scoreboard, which stays as it was.
    events = []
    tabs = widget(bp, unreal.HorizontalBox, "Tabs", "ResultsStack")
    gap(tabs, bottom=14)
    tabs.set_visibility(unreal.SlateVisibility.COLLAPSED)
    for i, label in enumerate(POST_TABS):
        button = widget(bp, unreal.Button, f"Tab{i}", "Tabs")
        flat_style(button, (0, 0, 0, 0), (0.46, 0.79, 0.94, 0.16), (0.46, 0.79, 0.94, 0.28), padding=(18, 8, 18, 6))
        button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 6, 0))
        widget(bp, unreal.VerticalBox, f"TabStack{i}", f"Tab{i}")
        text = widget(bp, unreal.TextBlock, f"TabLabel{i}", f"TabStack{i}")
        text_style(text, label, 20, GREY)
        gap(swatch(bp, f"TabInk{i}", f"TabStack{i}", None, 3, ACCENT), top=6)
        events.append((f"Tab{i}", "OnClicked", f"tab:{i}"))
        events.append((f"Tab{i}", "OnHovered", f"btn_hover:Tab{i}"))
    gap(rule(bp, "TableRule", "ResultsStack"), bottom=14)
    sized(bp, "PagesSize", "ResultsStack").set_min_desired_height(POST_PAGE)
    widget(bp, unreal.VerticalBox, "Pages", "PagesSize")

    post_overview(bp)

    # The scoreboard: every player, as before.
    board = widget(bp, unreal.VerticalBox, "PageBoard", "Pages")
    header = widget(bp, unreal.HorizontalBox, "TableHeader", "PageBoard")
    header.get_editor_property("slot").set_padding(unreal.Margin(16, 0, 16, 10))
    columns(bp, "TableHeader", "H", 18, True, avatar=RESULT_AVATAR, extra=POST_COLUMNS)
    sized(bp, "RowsSize", "PageBoard", height=POST_PAGE - 80)
    widget(bp, unreal.ScrollBox, "Rows", "RowsSize")
    for i in range(RESULT_ROWS):
        row = widget(bp, unreal.Border, f"Row{i}", "Rows")
        row.set_editor_property("padding", unreal.Margin(0))
        row.set_visibility(unreal.SlateVisibility.COLLAPSED)
        # The whole row is a button: clicking another player opens the
        # report panel on them (MJ_Event "row:<i>"). Lua disables a row
        # with no one to report (a heading, yourself, no hub account).
        button = widget(bp, unreal.Button, f"RowButton{i}", f"Row{i}")
        flat_style(button, (0, 0, 0, 0), (0.46, 0.79, 0.94, 0.16), (0.46, 0.79, 0.94, 0.28))
        button.get_editor_property("slot").set_padding(unreal.Margin(0))
        button.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        events.append((f"RowButton{i}", "OnClicked", f"row:{i}"))
        layout = widget(bp, unreal.HorizontalBox, f"RowLayout{i}", f"RowButton{i}")
        layout.get_editor_property("slot").set_padding(unreal.Margin(0))
        layout.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        sized(bp, f"StripeSize{i}", f"RowLayout{i}", width=3)
        widget(bp, unreal.Border, f"Stripe{i}", f"StripeSize{i}")
        content = widget(bp, unreal.HorizontalBox, f"Cols{i}", f"RowLayout{i}")
        content.get_editor_property("slot").set_size(unreal.SlateChildSize(1, unreal.SlateSizeRule.FILL))
        content.get_editor_property("slot").set_padding(unreal.Margin(13, 5, 16, 5))
        columns(bp, f"Cols{i}", str(i), 24, False, avatar=RESULT_AVATAR, extra=POST_COLUMNS)
    hint = widget(bp, unreal.TextBlock, "ResultsHint", "PageBoard")
    text_style(hint, "SELECT A PLAYER TO REPORT THEM", 17, GREY)
    gap(hint, top=12)

    post_timeline(bp)

    # The vote: what it is doing (VoteTimer) and who has voted (VoteTally),
    # the seconds left on a disc (VoteClockSize, VoteSeconds) over a bar
    # that drains (VoteBarSize, its fill VoteBarFillSize from VOTE_WIDTH to
    # nothing), then the options as a grid of tiles (vote_tile). The clock
    # and the bar are collapsed until MJOLNIRLobby shows them, so an older
    # one, which writes "VOTING ENDS IN 12" in VoteTimer, shows neither. The
    # leading game's cover above the options (MapImage) is gone: every tile
    # has its own.
    vote = panel(bp, "Vote", "Root")
    place(vote, (0.94, POST_TOP), (1.0, 0.0))
    sized(bp, "VoteSize", "Vote", width=VOTE_WIDTH)
    widget(bp, unreal.VerticalBox, "VoteStack", "VoteSize")
    top_rule(bp, "VoteRule", "VoteStack")
    vote_head = widget(bp, unreal.HorizontalBox, "VoteHead", "VoteStack")
    vote_text = widget(bp, unreal.VerticalBox, "VoteHeadText", "VoteHead")
    fill(vote_text, 1)
    middle(vote_text)
    heading = widget(bp, unreal.TextBlock, "VoteKicker", "VoteHeadText")
    text_style(heading, "NEXT GAME", 18, ACCENT)
    gap(heading, bottom=10)
    timer = widget(bp, unreal.TextBlock, "VoteTimer", "VoteHeadText")
    text_style(timer, "VOTE", 38, WHITE)
    wrapped(timer)
    tally = widget(bp, unreal.TextBlock, "VoteTally", "VoteHeadText")
    text_style(tally, "", 19, (0.64, 0.78, 0.87, 1.0))
    gap(tally, top=8)
    clock = sized(bp, "VoteClockSize", "VoteHead", width=104, height=104)
    middle(clock)
    clock.get_editor_property("slot").set_padding(unreal.Margin(24, 0, 0, 0))
    clock.set_visibility(unreal.SlateVisibility.COLLAPSED)
    disc = medallion(bp, "VoteClock", clock.get_name(), padding=10)
    disc.set_editor_property("horizontal_alignment", unreal.HorizontalAlignment.H_ALIGN_CENTER)
    disc.set_editor_property("vertical_alignment", unreal.VerticalAlignment.V_ALIGN_CENTER)
    seconds = widget(bp, unreal.TextBlock, "VoteSeconds", disc.get_name())
    text_style(seconds, "", 38, WHITE, face="Bold")
    seconds.set_editor_property("justification", unreal.TextJustify.CENTER)
    bar = sized(bp, "VoteBarSize", "VoteStack", width=VOTE_WIDTH, height=28)
    gap(bar, top=10)
    bar.set_visibility(unreal.SlateVisibility.COLLAPSED)
    bar_overlay = widget(bp, unreal.Overlay, "VoteBarOverlay", bar.get_name())
    track_size = sized(bp, "VoteBarTrackSize", bar_overlay.get_name(), width=VOTE_WIDTH, height=6)
    overlay_slot(track_size, unreal.HorizontalAlignment.H_ALIGN_FILL, unreal.VerticalAlignment.V_ALIGN_CENTER)
    track = widget(bp, unreal.Border, "VoteBarTrack", track_size.get_name())
    track.set_editor_property("brush_color", unreal.LinearColor(*DIM[:3], 0.6))
    track.set_editor_property("padding", unreal.Margin(0))
    track.set_editor_property("horizontal_alignment", unreal.HorizontalAlignment.H_ALIGN_LEFT)
    fill_size = sized(bp, "VoteBarFillSize", track.get_name(), width=VOTE_WIDTH, height=6)
    ink = widget(bp, unreal.Border, "VoteBarFill", fill_size.get_name())
    ink.set_editor_property("brush_color", unreal.LinearColor(*ACCENT))
    ink.set_editor_property("padding", unreal.Margin(0))
    if CHROME.get("VoteBarSpark"):
        spark_size = sized(bp, "VoteBarSparkSize", bar_overlay.get_name(), width=96, height=28)
        overlay_slot(spark_size, unreal.HorizontalAlignment.H_ALIGN_LEFT, unreal.VerticalAlignment.V_ALIGN_CENTER)
        spark = widget(bp, unreal.Image, "VoteBarSpark", spark_size.get_name())
        spark.set_brush_from_texture(CHROME["VoteBarSpark"], False)
        spark.set_visibility(unreal.SlateVisibility.COLLAPSED)

    grid = widget(bp, unreal.VerticalBox, "VoteGrid", "VoteStack")
    gap(grid, top=20)
    for r in range(VOTE_OPTIONS // 2):
        line = widget(bp, unreal.HorizontalBox, f"VoteGridRow{r}", grid.get_name())
        gap(line, top=VOTE_GAP if r else 0)
        for i in (2 * r, 2 * r + 1):
            ring = vote_tile(bp, i, line.get_name(), events)
            ring.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 0 if i % 2 else VOTE_GAP, 0))
    replay_bar = rounded(widget(bp, unreal.Border, "ReplayBar", "VoteStack"), 8, (0.015, 0.038, 0.06, 0.85))
    replay_bar.set_editor_property("padding", unreal.Margin(20, 12, 20, 12))
    gap(replay_bar, top=16)
    replay_bar.set_visibility(unreal.SlateVisibility.COLLAPSED)
    replay_row = widget(bp, unreal.HorizontalBox, "ReplayRow", replay_bar.get_name())
    replay_words = widget(bp, unreal.VerticalBox, "ReplayWords", replay_row.get_name())
    fill(replay_words, 1)
    middle(replay_words)
    text_style(widget(bp, unreal.TextBlock, "ReplayKicker", replay_words.get_name()), "THEATER REPLAY", 14, ACCENT, "Bold")
    replay_sum = widget(bp, unreal.TextBlock, "ReplaySummary", replay_words.get_name())
    text_style(replay_sum, "", 18, WHITE, "Bold")
    wrapped(replay_sum)
    share_btn = menu_button(bp, "ShareReplay", "SHARE REPLAY", replay_row.get_name(), size=20, events=events,
                            align="center", padding=(24, 10, 24, 10))
    share_btn.get_editor_property("slot").set_padding(unreal.Margin(16, 0, 0, 0))
    events.append(("ShareReplay", "OnClicked", "share_replay"))

    # The host's actions, and beside them what they do (a fireteam client's
    # screen has no buttons: there VoteHint says who starts the game).
    gap(rule(bp, "ActionsRule", "VoteStack"), top=22, bottom=18)
    actions = widget(bp, unreal.HorizontalBox, "Actions", "VoteStack")
    for key, label, event in (("Start", "START NOW", "start"), ("Lobby", "LOBBY", "lobby")):
        button = menu_button(bp, key, label, actions.get_name(), size=26, events=events,
                             align="center", padding=(38, 16, 38, 16))
        button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 16, 0))
        events.append((key, "OnClicked", event))
    hint = widget(bp, unreal.TextBlock, "VoteHint", actions.get_name())
    text_style(hint, "", 19, GREY)
    wrapped(hint)
    fill(hint, 1)
    middle(hint)
    hint.get_editor_property("slot").set_padding(unreal.Margin(8, 0, 0, 0))
    footer(bp, hints=(("ENTER", "VOTE"), ("ESC", "LOBBY")))
    events += report_panel(bp)

    if not ui.compile_widget(bp):
        fail(f"{name} does not compile (widget tree)")
    if not ui.add_string_function(bp, "MJ_Event", "Name", ""):
        fail("MJ_Event")
    bind_events(bp, events)
    finish_screen(bp, name)


# Why a player is reported, in the order of the panel's buttons; the keys are
# the hub's (POST /players/reports).
REPORT_REASONS = (("cheating", "CHEATING"), ("betraying", "BETRAYING"), ("harassment", "HARASSMENT"),
                  ("griefing", "GRIEFING / AFK"), ("quitting", "QUITTING"), ("name", "NAME OR AVATAR"),
                  ("other", "OTHER"))


def report_panel(bp):
    """The post-game screen's report panel, over the middle of the screen and
    collapsed until a player row is clicked (docs/player_identity.md): who,
    a reason (`Reason<k>`, MJ_Event "reason:<k>"), what happened
    (`ReportText`, a multi-line text box Lua reads), `ReportStatus`, and SEND
    REPORT / CANCEL. Returns its events."""
    events = []
    backdrop = widget(bp, unreal.Button, "ReportBackdrop", "Root")
    flat_style(backdrop, (0.0, 0.005, 0.014, 0.74), (0.0, 0.005, 0.014, 0.74), (0.0, 0.005, 0.014, 0.74))
    stretch(backdrop)
    backdrop.get_editor_property("slot").set_z_order(19)
    backdrop.set_visibility(unreal.SlateVisibility.COLLAPSED)
    events.append(("ReportBackdrop", "OnClicked", "report_cancel"))

    report = panel(bp, "Report", "Root", alpha=1.0, padding=(44, 34, 44, 36), modal=True)
    place(report, (0.5, 0.5), (0.5, 0.5))
    report.get_editor_property("slot").set_z_order(20)
    report.set_visibility(unreal.SlateVisibility.COLLAPSED)
    sized(bp, "ReportSize", "Report", width=1180)
    widget(bp, unreal.VerticalBox, "ReportStack", "ReportSize")
    top_rule(bp, "ReportRule", "ReportStack", RED, 2)
    kicker = widget(bp, unreal.TextBlock, "ReportKicker", "ReportStack")
    text_style(kicker, "REPORT A PLAYER", 18, RED, "Bold")
    gap(kicker, bottom=14)
    who = widget(bp, unreal.HorizontalBox, "ReportWho", "ReportStack")
    gap(who, bottom=18)
    face = sized(bp, "ReportAvatarSize", "ReportWho", width=84, height=84)
    face.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 22, 0))
    image = widget(bp, unreal.Image, "ReportAvatar", face.get_name())
    round_image(image, 84)
    image.set_visibility(unreal.SlateVisibility.HIDDEN)
    names = widget(bp, unreal.VerticalBox, "ReportNames", "ReportWho")
    middle(names)
    fill(names, 1)
    text_style(widget(bp, unreal.TextBlock, "ReportName", "ReportNames"), "", 38, WHITE)
    count = widget(bp, unreal.TextBlock, "ReportCount", "ReportNames")
    text_style(count, "", 19, GREY)
    gap(count, top=6)
    gap(rule(bp, "ReportHeadRule", "ReportStack"), bottom=18)
    text_style(widget(bp, unreal.TextBlock, "ReasonKicker", "ReportStack"), "WHY", 17, ACCENT, "Bold")
    keys = [key for key, _ in REPORT_REASONS]
    for r, reasons in enumerate((REPORT_REASONS[:4], REPORT_REASONS[4:])):
        line = widget(bp, unreal.HorizontalBox, f"ReasonRow{r}", "ReportStack")
        gap(line, top=10 if r == 0 else 8)
        for idx, (key, label) in enumerate(reasons):
            k = keys.index(key)
            button = widget(bp, unreal.Button, f"Reason{k}", line.get_name())
            row_button_style(button, padding=(12, 12, 12, 12))
            lbl = widget(bp, unreal.TextBlock, f"Reason{k}Label", button.get_name())
            text_style(lbl, label, 18, WHITE)
            lbl.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
            lbl.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
            fill(button, 1)
            right_gap = 0 if (r == 0 and idx == len(reasons) - 1) else 10
            button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, right_gap, 0))
            events += [
                (f"Reason{k}", "OnClicked", f"reason:{k}"),
                (f"Reason{k}", "OnHovered", f"btn_hover:Reason{k}"),
                (f"Reason{k}", "OnUnhovered", f"btn_unhover:Reason{k}"),
            ]
        if len(reasons) < 4:
            spacer = widget(bp, unreal.Spacer, f"ReasonFill{r}", line.get_name())
            fill(spacer, 4 - len(reasons))
    detail = widget(bp, unreal.TextBlock, "DetailKicker", "ReportStack")
    text_style(detail, "WHAT HAPPENED", 17, ACCENT, "Bold")
    gap(detail, top=22, bottom=10)
    box = sized(bp, "ReportTextSize", "ReportStack", height=180)
    text = widget(bp, unreal.MultiLineEditableTextBox, "ReportText", box.get_name())
    text.set_editor_property("hint_text",
                             unreal.Text("Tell the moderators what happened (optional, up to 1000 characters)"))
    try:
        style = text.get_editor_property("widget_style")
        for state in ("background_image_normal", "background_image_hovered", "background_image_focused",
                      "background_image_read_only"):
            if CHROME.get("PanelSubtle"):
                tint = (1.18, 1.32, 1.42, 1.0) if state == "background_image_focused" else (0.92, 0.96, 1.0, 1.0)
                style.set_editor_property(state, box_brush(CHROME["PanelSubtle"], (0.06, 0.12, 0.06, 0.12), tint=tint))
            else:
                brush = style.get_editor_property(state)
                brush.set_editor_property("resource_object", None)
                brush.set_editor_property("draw_as", unreal.SlateBrushDrawType.IMAGE)
                brush.set_editor_property("tint_color", unreal.SlateColor(unreal.LinearColor(
                    0.0, 0.03, 0.05, 0.95 if state == "background_image_focused" else 0.8)))
                style.set_editor_property(state, brush)
        style.set_editor_property("foreground_color", unreal.SlateColor(unreal.LinearColor(*WHITE)))
        style.set_editor_property("padding", unreal.Margin(16, 12, 16, 12))
        inner = style.get_editor_property("text_style")
        font = inner.get_editor_property("font")
        font.set_editor_property("size", 20)
        inner.set_editor_property("font", font)
        style.set_editor_property("text_style", inner)
        text.set_editor_property("widget_style", style)
    except Exception as e:  # a style field this engine lacks: the stock look
        unreal.log_warning(f"MJOLNIR UI: report text style: {e}")
    status = widget(bp, unreal.TextBlock, "ReportStatus", "ReportStack")
    text_style(status, "", 19, GREY)
    wrapped(status)
    gap(status, top=16, bottom=18)
    actions = widget(bp, unreal.HorizontalBox, "ReportActions", "ReportStack")
    for key, label, event in (("ReportSend", "SEND REPORT", "report_send"),
                              ("ReportCancel", "CANCEL", "report_cancel")):
        button = menu_button(bp, key, label, actions.get_name(), size=24, events=events,
                             align="center", padding=(34, 14, 34, 14))
        button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 16, 0))
        events.append((key, "OnClicked", event))
    return events


DOWNLOAD_TRACK = 1000
DOWNLOAD_INFO = (("Author", "BY"), ("Rating", "RATING"), ("Downloads", "DOWNLOADS"), ("Size", "DOWNLOAD"),
                 ("Version", "VERSION"), ("Modes", "GAME TYPES"))


def build_map_download():
    """A map this PC does not have (docs/live_map_install.md): its hub
    screenshot and details, DOWNLOAD and CANCEL, and the download's progress
    bar. MJOLNIRLobby pushes it when joining a game on such a map, or when
    the host or a vote picks one, and fills every text; the bar's fill is a
    size box whose width Lua sets (ProgressFillSize, 0 to DOWNLOAD_TRACK)."""
    name = "WBP_MJOLNIRMapDownload"
    bp = fresh_widget(name, unreal.CommonActivatableWidget)
    screen_canvas(bp)
    screen_header(bp, "DOWNLOAD MAP", "MULTIPLAYER")
    events = []

    card = panel(bp, "Card", "Root")
    place(card, (0.06, 0.25), (0.0, 0.0))
    sized(bp, "CardSize", "Card", width=2200)
    widget(bp, unreal.HorizontalBox, "CardRow", "CardSize")
    map_image(bp, "MapImage", "CardRow", 1120, 630)
    side_size = sized(bp, "SideSize", "CardRow", width=1000)
    side_size.get_editor_property("slot").set_padding(unreal.Margin(48, 0, 0, 0))
    widget(bp, unreal.VerticalBox, "Side", "SideSize")
    top_rule(bp, "SideRule", "Side")
    kicker = widget(bp, unreal.TextBlock, "Kicker", "Side")
    text_style(kicker, "MAP NOT INSTALLED", 18, GOLD)
    gap(kicker, bottom=10)
    title = widget(bp, unreal.TextBlock, "MapTitle", "Side")
    text_style(title, "", 56, WHITE)
    wrapped(title)
    reason = widget(bp, unreal.TextBlock, "Reason", "Side")
    text_style(reason, "", 22, GREY)
    wrapped(reason)
    gap(reason, top=8, bottom=20)
    gap(rule(bp, "InfoRule", "Side"), bottom=10)
    for key, label in DOWNLOAD_INFO:
        line = widget(bp, unreal.HorizontalBox, f"Info{key}", "Side")
        gap(line, top=6, bottom=6)
        size = sized(bp, f"Info{key}LabelSize", line.get_name(), width=220)
        middle(size)
        text_style(widget(bp, unreal.TextBlock, f"Info{key}Label", size.get_name()), label, 17, GREY)
        value = widget(bp, unreal.TextBlock, f"Info{key}Value", line.get_name())
        text_style(value, "", 24, WHITE)
        value.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        fill(value, 1)
        middle(value)
    description = widget(bp, unreal.TextBlock, "MapDescription", "Side")
    text_style(description, "", 22, GREY)
    wrapped(description)
    gap(description, top=16, bottom=22)

    # The download: a track, its fill, and a line under it.
    progress = widget(bp, unreal.VerticalBox, "Progress", "Side")
    gap(progress, bottom=18)
    track_size = sized(bp, "ProgressTrackSize", "Progress", width=DOWNLOAD_TRACK, height=14)
    track = widget(bp, unreal.Border, "ProgressTrack", track_size.get_name())
    track.set_editor_property("brush_color", unreal.LinearColor(*DIM[:3], 0.6))
    track.set_editor_property("padding", unreal.Margin(0))
    track.set_editor_property("horizontal_alignment", unreal.HorizontalAlignment.H_ALIGN_LEFT)
    fill_size = sized(bp, "ProgressFillSize", "ProgressTrack", width=1, height=14)
    ink = widget(bp, unreal.Border, "ProgressFill", fill_size.get_name())
    ink.set_editor_property("brush_color", unreal.LinearColor(*ACCENT))
    ink.set_editor_property("padding", unreal.Margin(0))
    line = widget(bp, unreal.TextBlock, "ProgressText", "Progress")
    text_style(line, "", 21, WHITE)
    wrapped(line)
    gap(line, top=10)

    gap(rule(bp, "ActionsRule", "Side"), bottom=18)
    actions = widget(bp, unreal.HorizontalBox, "Actions", "Side")
    for key, label in (("Download", "DOWNLOAD"), ("Cancel", "CANCEL")):
        button = menu_button(bp, key, label, actions.get_name(), size=26, events=events,
                             align="center", padding=(38, 16, 38, 16))
        button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 16, 0))
        events.append((key, "OnClicked", key.lower()))
    text_style(footer(bp, hints=(("ENTER", "DOWNLOAD"), ("ESC", "CANCEL"))),
               "MAPS COME FROM MJOLNIRCORE.COM, SIGNED BY THEIR AUTHORS AND CHECKED BEFORE THEY INSTALL",
               20, GREY)

    if not ui.compile_widget(bp):
        fail(f"{name} does not compile (widget tree)")
    if not ui.add_string_function(bp, "MJ_Event", "Name", ""):
        fail("MJ_Event")
    bind_events(bp, events)
    finish_screen(bp, name)


SETTINGS_PAGES = 5
SETTINGS_ROWS = 12


def build_game_settings():
    """The host's game settings (docs/host_game_settings.md): page buttons,
    then up to SETTINGS_ROWS rows of `<  LABEL  value  >`, and a help panel
    for the highlighted row, as CE's EDIT GAMETYPES pages had. Generic:
    MJOLNIRLobby's settings.lua names, fills and hides everything, so a new
    setting needs no new cook."""
    name = "WBP_MJOLNIRGameSettings"
    bp = fresh_widget(name, unreal.CommonActivatableWidget)
    screen_canvas(bp)
    screen_header(bp, "GAME SETTINGS", "CUSTOM GAME")
    mode_line = widget(bp, unreal.TextBlock, "ModeLine", "Root")
    place(mode_line, (0.06, 0.205), (0.0, 0.0))
    text_style(mode_line, "", 20, ACCENT)
    events = []

    pages = sized(bp, "PagesSize", "Root", width=360)
    place(pages, (0.06, 0.26), (0.0, 0.0))
    widget(bp, unreal.VerticalBox, "Pages", "PagesSize")
    gap(rule(bp, "PagesRule", "Pages", ACCENT, 2), bottom=12)
    for i in range(SETTINGS_PAGES):
        key = f"Page{i}"
        button = widget(bp, unreal.Button, key, "Pages")
        button_style(button, primary=False, padding=(0, 0, 0, 0))
        gap(button, bottom=8)
        wrap = widget(bp, unreal.Overlay, key + "Wrap", key)
        unpadded(wrap)
        wrap.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        wrap.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
        mark_box = sized(bp, key + "MarkSize", wrap.get_name(), width=4)
        mslot = mark_box.get_editor_property("slot")
        mslot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_LEFT)
        mslot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
        mslot.set_padding(unreal.Margin(7, 4, 0, 4))
        mark = widget(bp, unreal.Border, key + "Mark", mark_box.get_name())
        mark.set_editor_property("brush_color", unreal.LinearColor(*GOLD))
        mark.set_visibility(unreal.SlateVisibility.HIDDEN)
        block = widget(bp, unreal.TextBlock, key + "Label", wrap.get_name())
        text_style(block, "", 26, WHITE)
        lslot = block.get_editor_property("slot")
        lslot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_LEFT)
        lslot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_CENTER)
        lslot.set_padding(unreal.Margin(34, 15, 34, 15))
        events += [
            (key, "OnClicked", f"page:{i}"),
            (key, "OnHovered", f"btn_hover:{key}"),
            (key, "OnUnhovered", f"btn_unhover:{key}"),
        ]
    gap(rule(bp, "ActionsRule", "Pages"), top=20, bottom=12)
    for key, label in (("Reset", "RESET"), ("Back", "DONE")):
        gap(menu_button(bp, key, label, "Pages", size=26, events=events, padding=(34, 15, 34, 15)), bottom=8)
        events.append((key, "OnClicked", key.lower()))

    # Widths are UI units (the screen is 2560 wide at any resolution), not
    # pixels: pages end near 0.21, the rows run to 0.61, the help to 0.94.
    options = panel(bp, "Options", "Root", padding=(24, 22, 24, 22))
    place(options, (0.225, 0.26), (0.0, 0.0))
    sized(bp, "OptionsSize", "Options", width=960)
    widget(bp, unreal.VerticalBox, "Rows", "OptionsSize")
    for i in range(SETTINGS_ROWS):
        row = widget(bp, unreal.HorizontalBox, f"Row{i}", "Rows")
        gap(row, bottom=8)
        for key, text in ((f"Row{i}Prev", "<"), (f"Row{i}Pick", None), (f"Row{i}Next", ">")):
            button = widget(bp, unreal.Button, key, f"Row{i}")
            row_button_style(button, padding=(20, 12, 20, 12) if text is None else (18, 12, 18, 12))
            if text is None:
                fill(button, 1)
                button.get_editor_property("slot").set_padding(unreal.Margin(6, 0, 6, 0))
                inner = widget(bp, unreal.HorizontalBox, f"Row{i}Inner", key)
                # The label on the left, the value on the right, across the
                # whole button (a button centres its content otherwise).
                inner.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
                label = widget(bp, unreal.TextBlock, f"Row{i}Label", inner.get_name())
                text_style(label, "", 25, WHITE)
                fill(label, 1)
                middle(label)
                value = widget(bp, unreal.TextBlock, f"Row{i}Value", inner.get_name())
                text_style(value, "", 25, WHITE)
                value.set_editor_property("justification", unreal.TextJustify.RIGHT)
                value.get_editor_property("slot").set_padding(unreal.Margin(24, 0, 0, 0))
                middle(value)
            else:
                lbl = widget(bp, unreal.TextBlock, key + "Label", key)
                text_style(lbl, text, 24, WHITE)
                lbl.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
        events += [(f"Row{i}Prev", "OnClicked", f"prev:{i}"), (f"Row{i}Pick", "OnClicked", f"row:{i}"),
                   (f"Row{i}Pick", "OnHovered", f"hover:{i}"), (f"Row{i}Next", "OnClicked", f"next:{i}")]

    help_panel = panel(bp, "Help", "Root")
    place(help_panel, (0.64, 0.26), (0.0, 0.0))
    sized(bp, "HelpSize", "Help", width=700)
    widget(bp, unreal.VerticalBox, "HelpStack", "HelpSize")
    top_rule(bp, "HelpRule", "HelpStack")
    title = widget(bp, unreal.TextBlock, "HelpTitle", "HelpStack")
    text_style(title, "", 20, ACCENT)
    value = widget(bp, unreal.TextBlock, "HelpValue", "HelpStack")
    text_style(value, "", 44, WHITE)
    gap(value, top=10, bottom=18)
    help_text = widget(bp, unreal.TextBlock, "HelpText", "HelpStack")
    text_style(help_text, "", 26, GREY)
    wrapped(help_text)
    text_style(footer(bp, hints=(("ENTER", "CHANGE"), ("ESC", "DONE"))), "", 20, GREY)

    if not ui.compile_widget(bp):
        fail(f"{name} does not compile (widget tree)")
    if not ui.add_string_function(bp, "MJ_Event", "Name", ""):
        fail("MJ_Event")
    bind_events(bp, events)
    finish_screen(bp, name)


# The level's sounds, each at the player's own level (MJOLNIRLevelLoader,
# Scripts/mixer.lua, docs/sound_mixer.md): `/sounds` in chat or the console
# command `mjolnir_sounds` opens it over the match. MIXER_ROWS rows of
#   Row<i>Heard  a dot while the sound is heard from where the player stands
#   Row<i>Name   the sound (Halo 2's tag name), Row<i>Kind under it
#   Row<i>Slider its level, 0..1 (Lua maps it to decibels, 0 = muted)
#   Row<i>Value  the level as Lua words it
# then PREV / page / NEXT, RESET ALL and DONE. Generic: Lua names, fills and
# collapses every row, so a map with new sounds needs no new cook. The
# sliders send no events; Lua reads them while the panel is open.
MIXER_ROWS = 12
MIXER_WIDTH = 1500


def mixer_slider(slider):
    slider.set_editor_property("min_value", 0.0)
    slider.set_editor_property("max_value", 1.0)
    slider.set_editor_property("step_size", 0.01)
    slider.set_editor_property("is_focusable", False)
    slider.set_editor_property("slider_bar_color", unreal.LinearColor(*LINE[:3], 0.9))
    slider.set_editor_property("slider_handle_color", unreal.LinearColor(*ACCENT))
    style = slider.get_editor_property("widget_style")
    style.set_editor_property("bar_thickness", 4.0)
    for state in ("normal_thumb_image", "hovered_thumb_image", "disabled_thumb_image"):
        thumb = style.get_editor_property(state)
        thumb.set_editor_property("resource_object", None)
        thumb.set_editor_property("draw_as", unreal.SlateBrushDrawType.ROUNDED_BOX)
        size = thumb.get_editor_property("image_size")  # a DeprecateSlateVector2D, not a Vector2D
        size.set_editor_property("x", 22.0)
        size.set_editor_property("y", 22.0)
        thumb.set_editor_property("image_size", size)
        outline = thumb.get_editor_property("outline_settings")
        outline.set_editor_property("corner_radii", unreal.Vector4(11, 11, 11, 11))
        outline.set_editor_property("rounding_type", unreal.SlateBrushRoundingType.FIXED_RADIUS)
        outline.set_editor_property("width", 0.0)
        thumb.set_editor_property("outline_settings", outline)
        style.set_editor_property(state, thumb)
    for state in ("normal_bar_image", "hovered_bar_image", "disabled_bar_image"):
        bar = style.get_editor_property(state)
        bar.set_editor_property("resource_object", None)
        bar.set_editor_property("draw_as", unreal.SlateBrushDrawType.IMAGE)
        style.set_editor_property(state, bar)
    slider.set_editor_property("widget_style", style)


def build_sound_mixer():
    name = "WBP_MJOLNIRSoundMixer"
    bp = fresh_widget(name)
    widget(bp, unreal.CanvasPanel, "Viewport")
    fit = widget(bp, unreal.ScaleBox, "Fit", "Viewport")
    stretch(fit)
    fit.set_stretch(unreal.Stretch.SCALE_TO_FIT)
    sized(bp, "Design", "Fit", width=2560, height=1440)
    widget(bp, unreal.CanvasPanel, "Root", "Design")
    shade = widget(bp, unreal.Border, "Shade", "Root")
    shade.set_editor_property("brush_color", unreal.LinearColor(0.0, 0.008, 0.02, 0.45))
    stretch(shade)

    box = widget(bp, unreal.Border, "Panel", "Root")
    rounded(box, 12, (0.005, 0.018, 0.03, 0.92))
    box.set_editor_property("padding", unreal.Margin(40, 32, 40, 28))
    place(box, (0.5, 0.5), (0.5, 0.5))
    sized(bp, "PanelSize", "Panel", width=MIXER_WIDTH)
    widget(bp, unreal.VerticalBox, "Stack", "PanelSize")
    kicker = widget(bp, unreal.TextBlock, "Kicker", "Stack")
    text_style(kicker, "YOUR MIX  /  MJOLNIR", 20, ACCENT)
    title = widget(bp, unreal.TextBlock, "Title", "Stack")
    text_style(title, "SOUNDS", 56, WHITE)
    gap(title, top=6, bottom=4)
    map_line = widget(bp, unreal.TextBlock, "MapLine", "Stack")
    text_style(map_line, "", 20, GREY)
    gap(map_line, bottom=16)
    gap(rule(bp, "TopRule", "Stack", ACCENT, 2), bottom=12)

    widget(bp, unreal.VerticalBox, "Rows", "Stack")
    for i in range(MIXER_ROWS):
        row = widget(bp, unreal.HorizontalBox, f"Row{i}", "Rows")
        gap(row, top=4, bottom=4)
        heard = widget(bp, unreal.TextBlock, f"Row{i}Heard", row.get_name())
        text_style(heard, "●", 18, ACCENT)
        heard.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 14, 0))
        middle(heard)
        words_size = sized(bp, f"Row{i}WordsSize", row.get_name(), width=560)
        middle(words_size)
        words = widget(bp, unreal.VerticalBox, f"Row{i}Words", words_size.get_name())
        label = widget(bp, unreal.TextBlock, f"Row{i}Name", words.get_name())
        text_style(label, "", 24, WHITE)
        kind = widget(bp, unreal.TextBlock, f"Row{i}Kind", words.get_name())
        text_style(kind, "", 16, GREY)
        for w in (words_size,):
            w.set_editor_property("clipping", unreal.WidgetClipping.CLIP_TO_BOUNDS)
        slider = widget(bp, unreal.Slider, f"Row{i}Slider", row.get_name())
        mixer_slider(slider)
        fill(slider, 1)
        middle(slider)
        slider.get_editor_property("slot").set_padding(unreal.Margin(20, 0, 20, 0))
        value_size = sized(bp, f"Row{i}ValueSize", row.get_name(), width=160)
        middle(value_size)
        value = widget(bp, unreal.TextBlock, f"Row{i}Value", value_size.get_name())
        text_style(value, "", 24, WHITE)
        value.set_editor_property("justification", unreal.TextJustify.RIGHT)

    gap(rule(bp, "BottomRule", "Stack"), top=12, bottom=16)
    foot = widget(bp, unreal.HorizontalBox, "Foot", "Stack")
    events = []
    for key, label in (("Prev", "<"), ("Next", ">")):
        if key == "Next":
            page = widget(bp, unreal.TextBlock, "PageLine", "Foot")
            text_style(page, "", 22, GREY)
            middle(page)
            page.get_editor_property("slot").set_padding(unreal.Margin(18, 0, 18, 0))
        middle(menu_button(bp, key, label, "Foot", size=26))
        events.append((key, "OnClicked", key.lower()))
    spacer = widget(bp, unreal.Spacer, "FootSpace", "Foot")
    fill(spacer, 1)
    for key, label in (("Reset", "RESET ALL"), ("Done", "DONE")):
        button = menu_button(bp, key, label, "Foot", size=26)
        middle(button)
        button.get_editor_property("slot").set_padding(unreal.Margin(12, 0, 0, 0))
        events.append((key, "OnClicked", key.lower()))
    hint = widget(bp, unreal.TextBlock, "Hint", "Stack")
    text_style(hint, "", 18, GREY)
    gap(hint, top=14)
    wrapped(hint)

    if not ui.compile_widget(bp):
        fail(f"{name} does not compile (widget tree)")
    if not ui.add_string_function(bp, "MJ_Event", "Name", ""):
        fail("MJ_Event")
    bind_events(bp, events)
    finish(bp, name)


# Match chat (MJOLNIRHud, Scripts/chat.lua): CHAT_ROWS lines, oldest at the
# top, at the left of the screen above the kill feed, and the box you type
# in. Lua fills the lines from the bottom, collapses the rest, and fades
# them out a few seconds after they arrive; while the box is open every
# line shows on a dark panel.
#
#   Chat               VerticalBox at the left edge, growing up
#    ChatPanel         rounded Border: clear, dark while typing
#     ChatLines        the lines
#      ChatLine<i>     rounded Border: one line's own dark fill
#       ChatTag<i>     [TEAM], collapsed for all chat
#       ChatAvatar<i>  the sender's hub avatar, round (collapsed without one)
#       ChatName<i>    the sender, in their colour
#       ChatText<i>    what they said, wrapped
#    ChatInputBar      rounded Border, collapsed until T (all) or Y (team)
#     ChatChannel      ALL or TEAM
#     ChatInput        the EditableTextBox; Lua focuses it
#    ChatHint          ENTER to send, ESC to cancel
#
# Every container passes the mouse through (SelfHitTestInvisible) and the
# lines take nothing; only the input box is hit-testable, because Slate
# gives keyboard focus only along a path of visible widgets.
CHAT_ROWS = 10
CHAT_WIDTH = 920
CHAT_FILL = (0.012, 0.03, 0.045, 0.62)
CHAT_AVATAR = 28
CHAT_SUGGEST_ROWS = 6  # Scripts/commands.lua ROWS


def chat_line(bp, i):
    line = widget(bp, unreal.Border, f"ChatLine{i}", "ChatLines")
    rounded(line, 6, CHAT_FILL)
    line.set_editor_property("padding", unreal.Margin(12, 7, 16, 7))
    line.set_visibility(unreal.SlateVisibility.COLLAPSED)
    line.get_editor_property("slot").set_padding(unreal.Margin(0, 3, 0, 0))
    line.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_LEFT)
    row = widget(bp, unreal.HorizontalBox, f"ChatLineBox{i}", line.get_name())
    tag = hidden_text(widget(bp, unreal.TextBlock, f"ChatTag{i}", row.get_name()))
    text_style(tag, "[TEAM]", 17, ACCENT, "Bold")
    tag.get_editor_property("slot").set_padding(unreal.Margin(0, 6, 8, 0))
    face = icon_box(bp, f"ChatAvatar{i}", row.get_name(), CHAT_AVATAR, CHAT_AVATAR)
    # Centred on the first line of text: Normative Pro's 22 px line is about
    # 42 px tall, so a 28 px picture at the top of the row sat high (and,
    # beside the text's drop shadow, a little left). A message that wraps
    # keeps its name and picture on its first line.
    face.get_editor_property("slot").set_padding(unreal.Margin(2, 7, 8, 0))
    face.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_TOP)
    round_image(face.get_content(), CHAT_AVATAR)
    name = widget(bp, unreal.TextBlock, f"ChatName{i}", row.get_name())
    text_style(name, "", 22, WHITE, "Bold")
    shadowed(name)
    text = widget(bp, unreal.TextBlock, f"ChatText{i}", row.get_name())
    text_style(text, "", 22, WHITE)
    # A fixed wrap width: auto-wrap in a row sized to its content wraps at
    # almost nothing ("Press T to / chat"). A short line keeps a short row.
    text.set_editor_property("wrap_text_at", CHAT_WIDTH - 260)
    shadowed(text)
    text.get_editor_property("slot").set_padding(unreal.Margin(8, 0, 0, 0))
    for w in (row, name, text):
        w.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)


def text_input_style(box, size=24):
    """An EditableTextBox with no box of its own (its Border is the field),
    white text at `size`."""
    try:
        style = box.get_editor_property("widget_style")
        for state in ("background_image_normal", "background_image_hovered", "background_image_focused",
                      "background_image_read_only"):
            brush = style.get_editor_property(state)
            brush.set_editor_property("resource_object", None)
            brush.set_editor_property("draw_as", unreal.SlateBrushDrawType.IMAGE)
            brush.set_editor_property("tint_color", unreal.SlateColor(unreal.LinearColor(0.0, 0.0, 0.0, 0.0)))
            style.set_editor_property(state, brush)
        style.set_editor_property("foreground_color", unreal.SlateColor(unreal.LinearColor(*WHITE)))
        style.set_editor_property("padding", unreal.Margin(4, 6, 4, 6))
        inner = style.get_editor_property("text_style")
        font = inner.get_editor_property("font")
        font.set_editor_property("size", size)
        inner.set_editor_property("font", font)
        style.set_editor_property("text_style", inner)
        box.set_editor_property("widget_style", style)
    except Exception as e:  # a style field this engine lacks: the stock look
        unreal.log_warning(f"MJOLNIR UI: text input style: {e}")



def build_chat():
    name = "WBP_MJOLNIRChat"
    bp = fresh_widget(name)
    passes = unreal.SlateVisibility.SELF_HIT_TEST_INVISIBLE
    viewport = widget(bp, unreal.CanvasPanel, "Viewport")
    fit = widget(bp, unreal.ScaleBox, "Fit", "Viewport")
    stretch(fit)
    fit.set_stretch(unreal.Stretch.SCALE_TO_FIT)
    design = sized(bp, "Design", "Fit", width=2560, height=1440)
    root = widget(bp, unreal.CanvasPanel, "Root", "Design")
    for w in (viewport, fit, design, root):
        w.set_visibility(passes)

    chat = widget(bp, unreal.VerticalBox, "Chat", "Root")
    place(chat, (0.018, 0.55), (0.0, 1.0))
    chat.set_visibility(passes)
    size = sized(bp, "ChatSize", "Chat", width=CHAT_WIDTH)
    size.set_visibility(passes)
    stack = widget(bp, unreal.VerticalBox, "ChatStack", size.get_name())
    stack.set_visibility(passes)

    chat_panel = widget(bp, unreal.Border, "ChatPanel", stack.get_name())
    rounded(chat_panel, 8, (0.005, 0.018, 0.03, 0.0), padding=8)
    chat_panel.set_visibility(passes)
    lines = widget(bp, unreal.VerticalBox, "ChatLines", chat_panel.get_name())
    lines.set_visibility(passes)
    for i in range(CHAT_ROWS):
        chat_line(bp, i)

    # Slash commands (Scripts/commands.lua): what "/" can do, under the
    # lines and over the box, the one Tab completes highlighted.
    suggest = widget(bp, unreal.Border, "ChatSuggest", stack.get_name())
    rounded(suggest, 8, (0.0, 0.03, 0.05, 0.92), padding=6)
    gap(suggest, top=8)
    suggest.set_visibility(unreal.SlateVisibility.COLLAPSED)
    rows = widget(bp, unreal.VerticalBox, "ChatSugRows", suggest.get_name())
    rows.set_visibility(passes)
    for i in range(CHAT_SUGGEST_ROWS):
        row = widget(bp, unreal.Border, f"ChatSugRow{i}", rows.get_name())
        rounded(row, 5, (0.0, 0.0, 0.0, 0.0))
        row.set_editor_property("padding", unreal.Margin(10, 4, 10, 4))
        row.set_visibility(unreal.SlateVisibility.COLLAPSED)
        line = widget(bp, unreal.HorizontalBox, f"ChatSugLine{i}", row.get_name())
        line.set_visibility(passes)
        label = widget(bp, unreal.TextBlock, f"ChatSugName{i}", line.get_name())
        text_style(label, "", 20, ACCENT, "Bold")
        hint_text = widget(bp, unreal.TextBlock, f"ChatSugHelp{i}", line.get_name())
        text_style(hint_text, "", 18, GREY)
        hint_text.get_editor_property("slot").set_padding(unreal.Margin(14, 1, 0, 0))
        for w in (label, hint_text):
            w.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)

    bar = widget(bp, unreal.Border, "ChatInputBar", stack.get_name())
    rounded(bar, 8, (0.0, 0.03, 0.05, 0.92), padding=0)
    bar.set_editor_property("padding", unreal.Margin(16, 6, 16, 6))
    gap(bar, top=8)
    bar.set_visibility(unreal.SlateVisibility.COLLAPSED)
    row = widget(bp, unreal.HorizontalBox, "ChatInputRow", bar.get_name())
    row.set_visibility(passes)
    channel = widget(bp, unreal.TextBlock, "ChatChannel", row.get_name())
    text_style(channel, "ALL", 22, ACCENT, "Bold")
    middle(channel)
    channel.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 14, 0))
    channel.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)
    box = widget(bp, unreal.EditableTextBox, "ChatInput", row.get_name())
    box.set_editor_property("hint_text", unreal.Text("Say something"))
    box.set_editor_property("clear_keyboard_focus_on_commit", False)
    text_input_style(box, 24)
    fill(box, 1)
    middle(box)

    hint = widget(bp, unreal.TextBlock, "ChatHint", stack.get_name())
    text_style(hint, "ENTER  SEND      ESC  CANCEL      /  COMMANDS      TAB  COMPLETE", 15, GREY, "Bold")
    gap(hint, top=6)
    hint.set_visibility(unreal.SlateVisibility.COLLAPSED)
    shadowed(hint)

    # The chat rules, shown the first time a player opens chat; chat opens
    # only once they agree. Lua fills the text (Scripts/chat.lua RULES), so
    # the wording can change without a new container.
    rules = panel(bp, "ChatRules", "Root", alpha=0.94, padding=(48, 40, 48, 36))
    rounded(rules, 12, (0.005, 0.018, 0.03, 0.94), padding=0)
    rules.set_editor_property("padding", unreal.Margin(48, 40, 48, 36))
    place(rules, (0.5, 0.5), (0.5, 0.5))
    rules.set_visibility(unreal.SlateVisibility.COLLAPSED)
    size = sized(bp, "ChatRulesSize", rules.get_name(), width=1080)
    stack = widget(bp, unreal.VerticalBox, "ChatRulesStack", size.get_name())
    title = widget(bp, unreal.TextBlock, "ChatRulesTitle", stack.get_name())
    text_style(title, "MATCH CHAT IS MODERATED", 34, ACCENT, "Bold")
    body = widget(bp, unreal.TextBlock, "ChatRulesBody", stack.get_name())
    text_style(body, "", 22, WHITE)
    wrapped(body)
    gap(body, top=18)
    listed = widget(bp, unreal.TextBlock, "ChatRulesList", stack.get_name())
    text_style(listed, "", 21, WHITE)
    wrapped(listed)
    gap(listed, top=18)
    note = widget(bp, unreal.TextBlock, "ChatRulesNote", stack.get_name())
    text_style(note, "", 19, GREY)
    wrapped(note)
    gap(note, top=18)
    actions = widget(bp, unreal.HorizontalBox, "ChatRulesActions", stack.get_name())
    gap(actions, top=28)
    events = []
    for key, label, event in (("ChatRulesAccept", "I AGREE", "chat_accept"),
                              ("ChatRulesDecline", "NOT NOW", "chat_decline")):
        button = menu_button(bp, key, label, actions.get_name(), size=26)
        button.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 16, 0))
        events.append((key, "OnClicked", event))
    keys = widget(bp, unreal.TextBlock, "ChatRulesKeys", stack.get_name())
    text_style(keys, "ENTER  AGREE      ESC  NOT NOW", 15, GREY, "Bold")
    gap(keys, top=14)

    if not ui.compile_widget(bp):
        fail(f"{name} does not compile (widget tree)")
    if not ui.add_string_function(bp, "MJ_Event", "Name", ""):
        fail("MJ_Event")
    bind_events(bp, events)
    finish(bp, name)


# --- Forge -------------------------------------------------------------------
#
# WBP_MJOLNIRForge, the HUD of a FORGE game (mods/MJOLNIRForge; docs/forge.md),
# in a folder and chunk of its own (/Game/MJOLNIR/ForgeUI, chunk 980,
# pakchunk980-MJOLNIRFORGEUI) so it ships beside the CE runtime's monitor fix
# without rebuilding chunk 984. A HUD: nothing takes the mouse or focus; the
# keys are MJOLNIRForge's own binds. Lua fills every text and colour.
#
#   ForgeBadge     top left: ForgeMark (the Monitor glyph), ForgeTitle
#                  ("FORGE"), ForgeRule, ForgeMode (MONITOR / SPARTAN),
#                  ForgeMap (the map's name)
#   ReticleBox     the Monitor's cursor, Reticle, tinted per state
#   TargetCard     right of the cursor: TargetIconBox / TargetIcon (the game's
#                  weapon silhouette, hidden without one), TargetCategory
#                  (WEAPON ...), TargetName, TargetCap<i> / TargetKey<i> /
#                  TargetAct<i> (what the keys do to it), and while holding,
#                  DistanceRow: DistanceFill (a SizeBox Lua widens over
#                  DistanceTrack) and DistanceValue
#   ControlBar     bottom centre: Control<i> = ControlCap<i> / ControlKey<i> /
#                  ControlAct<i>, every action's key; Lua dims what does not
#                  apply and hides the slots it does not use
#   Toast          above the bar: ToastAccent and ToastText, the last action,
#                  faded out by Lua
FORGE_ROOT = "/Game/MJOLNIR/ForgeUI"
FORGE_CHUNK = 980
FORGE_ICON_ROOT = f"{FORGE_ROOT}/Icons"
FORGE_CARD_HINTS = 3
FORGE_CONTROLS = 6
FORGE_DISTANCE_TRACK = (280, 6)
FORGE_PALETTE_WIDTH = 380
FORGE_PALETTE_ROWS = 7
FORGE_FILL = (0.008, 0.024, 0.038, 0.78)
KEYCAP_FILL = (0.85, 0.95, 1.0, 0.14)


def keycap(bp, name, parent, key, action, key_size=18, action_size=17):
    """A key cap (`<name>Cap`, rounded, `<name>Key` inside) and the action
    beside it (`<name>Act`), in a HorizontalBox `<name>`."""
    row = widget(bp, unreal.HorizontalBox, name, parent)
    cap = rounded(widget(bp, unreal.Border, f"{name}Cap", row.get_name()), 6, KEYCAP_FILL)
    cap.set_editor_property("padding", unreal.Margin(10, 3, 10, 4))
    middle(cap)
    block = widget(bp, unreal.TextBlock, f"{name}Key", cap.get_name())
    text_style(block, key, key_size, WHITE, "Bold")
    act = widget(bp, unreal.TextBlock, f"{name}Act", row.get_name())
    text_style(act, action, action_size, GREY, "Bold")
    act.get_editor_property("slot").set_padding(unreal.Margin(8, 0, 0, 0))
    middle(act)
    shadowed(act)
    return row


def build_forge_hud(icons):
    name = "WBP_MJOLNIRForge"
    bp = fresh_widget(name, root=FORGE_ROOT)
    hud_root(bp)

    # The badge.
    badge = widget(bp, unreal.VerticalBox, "ForgeBadge", "Root")
    place(badge, (0.018, 0.035), (0.0, 0.0))
    title_row = widget(bp, unreal.HorizontalBox, "ForgeTitleRow", badge.get_name())
    mark = icon_box(bp, "ForgeMark", title_row.get_name(), 44, 44, collapsed=False)
    middle(mark)
    mark.get_content().set_brush_from_texture(icons["Mark"], False)
    mark.get_content().set_color_and_opacity(unreal.LinearColor(*ACCENT))
    title = widget(bp, unreal.TextBlock, "ForgeTitle", title_row.get_name())
    text_style(title, "FORGE", 40, ACCENT, "Bold")
    title.get_editor_property("slot").set_padding(unreal.Margin(12, 0, 0, 0))
    middle(title)
    shadowed(title)
    line = rule(bp, "ForgeRule", badge.get_name(), color=LINE, height=2)
    line.set_width_override(300)
    gap(line, top=8)
    mode = widget(bp, unreal.TextBlock, "ForgeMode", badge.get_name())
    text_style(mode, "MONITOR", 21, WHITE, "Bold")
    gap(mode, top=8)
    shadowed(mode)
    where = widget(bp, unreal.TextBlock, "ForgeMap", badge.get_name())
    text_style(where, "", 17, GREY)
    shadowed(where)

    # The cursor.
    # (A SizeBox on the canvas, not icon_box: a canvas slot has no alignment.)
    reticle = sized(bp, "ReticleBox", "Root", width=76, height=76)
    place(reticle, (0.5, 0.5), (0.5, 0.5))
    cursor = widget(bp, unreal.Image, "Reticle", reticle.get_name())
    cursor.set_brush_from_texture(icons["Reticle"], False)
    cursor.set_color_and_opacity(unreal.LinearColor(*ACCENT))
    reticle.set_visibility(unreal.SlateVisibility.COLLAPSED)

    # The target card.
    card = rounded(widget(bp, unreal.Border, "TargetCard", "Root"), 10, FORGE_FILL)
    card.set_editor_property("padding", unreal.Margin(20, 14, 22, 16))
    place(card, (0.5, 0.5), (0.0, 0.5), (74.0, 0.0))
    card.set_visibility(unreal.SlateVisibility.COLLAPSED)
    stack = widget(bp, unreal.VerticalBox, "TargetStack", card.get_name())
    top = widget(bp, unreal.HorizontalBox, "TargetTop", stack.get_name())
    picture = icon_box(bp, "TargetIcon", top.get_name(), 120, 40)
    picture.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 14, 0))
    middle(picture)
    words = widget(bp, unreal.VerticalBox, "TargetWords", top.get_name())
    middle(words)
    category = widget(bp, unreal.TextBlock, "TargetCategory", words.get_name())
    text_style(category, "OBJECT", 15, ACCENT, "Bold")
    named = widget(bp, unreal.TextBlock, "TargetName", words.get_name())
    text_style(named, "", 30, WHITE, "Bold")
    shadowed(named)
    hints = widget(bp, unreal.HorizontalBox, "TargetHints", stack.get_name())
    gap(hints, top=12)
    for i in range(FORGE_CARD_HINTS):
        hint = keycap(bp, f"Target{i}", hints.get_name(), "V", "PICK UP", key_size=16, action_size=15)
        hint.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 18, 0))
    # Holding: how far out it is, as a bar over 1..60 m and the metres.
    distance = widget(bp, unreal.VerticalBox, "DistanceRow", stack.get_name())
    gap(distance, top=12)
    distance.set_visibility(unreal.SlateVisibility.COLLAPSED)
    caption_row = widget(bp, unreal.HorizontalBox, "DistanceCaptionRow", distance.get_name())
    caption = widget(bp, unreal.TextBlock, "DistanceLabel", caption_row.get_name())
    text_style(caption, "DISTANCE", 14, GREY, "Bold")
    fill(widget(bp, unreal.Spacer, "DistanceSpace", caption_row.get_name()), 1)
    metres = widget(bp, unreal.TextBlock, "DistanceValue", caption_row.get_name())
    text_style(metres, "", 14, WHITE, "Bold")
    track = sized(bp, "DistanceTrack", distance.get_name(), width=FORGE_DISTANCE_TRACK[0],
                  height=FORGE_DISTANCE_TRACK[1])
    gap(track, top=6)
    frame = widget(bp, unreal.Overlay, "DistanceFrame", track.get_name())
    back = rounded(widget(bp, unreal.Border, "DistanceBack", frame.get_name()), 3, (0.85, 0.95, 1.0, 0.12))
    lane = widget(bp, unreal.HorizontalBox, "DistanceLane", frame.get_name())
    for w in (back, lane):
        slot = w.get_editor_property("slot")
        slot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
    bar = widget(bp, unreal.SizeBox, "DistanceFill", lane.get_name())
    bar.set_width_override(0)
    bar.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
    bar.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
    rounded(widget(bp, unreal.Border, "DistanceInk", bar.get_name()), 3, ACCENT)
    fill(widget(bp, unreal.Spacer, "DistanceRest", lane.get_name()), 1)

    # The palette: what Insert places. A category (the scenario's palette, or
    # one tag group of it) between its keys, the selected object with its
    # picture, and a window of the category's list around it.
    shelf = sized(bp, "PaletteSize", "Root", width=FORGE_PALETTE_WIDTH)
    place(shelf, (0.985, 0.5), (1.0, 0.5))
    shelf.set_visibility(unreal.SlateVisibility.COLLAPSED)
    board = rounded(widget(bp, unreal.Border, "PalettePanel", shelf.get_name()), 10, FORGE_FILL)
    board.set_editor_property("padding", unreal.Margin(20, 14, 20, 16))
    column = widget(bp, unreal.VerticalBox, "PaletteStack", board.get_name())
    head = widget(bp, unreal.HorizontalBox, "PaletteHead", column.get_name())
    heading = widget(bp, unreal.TextBlock, "PaletteTitle", head.get_name())
    text_style(heading, "PALETTE", 15, ACCENT, "Bold")
    middle(heading)
    fill(widget(bp, unreal.Spacer, "PaletteHeadSpace", head.get_name()), 1)
    count = widget(bp, unreal.TextBlock, "PaletteCount", head.get_name())
    text_style(count, "", 14, GREY, "Bold")
    middle(count)
    gap(rule(bp, "PaletteRule", column.get_name(), color=LINE, height=2), top=8)
    tabs = widget(bp, unreal.HorizontalBox, "PaletteTabs", column.get_name())
    gap(tabs, top=10)
    keycap(bp, "PalettePrev", tabs.get_name(), "<", "", key_size=15, action_size=1)
    shelf_name = widget(bp, unreal.TextBlock, "PaletteGroup", tabs.get_name())
    text_style(shelf_name, "WEAPONS", 19, WHITE, "Bold")
    shelf_name.set_editor_property("justification", unreal.TextJustify.CENTER)
    fill(shelf_name, 1)
    middle(shelf_name)
    shadowed(shelf_name)
    keycap(bp, "PaletteNext", tabs.get_name(), ">", "", key_size=15, action_size=1)
    chosen = widget(bp, unreal.HorizontalBox, "PaletteChosen", column.get_name())
    gap(chosen, top=12)
    picture = icon_box(bp, "PaletteIcon", chosen.get_name(), 120, 40)
    picture.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 14, 0))
    named = widget(bp, unreal.TextBlock, "PaletteName", chosen.get_name())
    text_style(named, "", 26, WHITE, "Bold")
    middle(named)
    shadowed(named)
    listing = widget(bp, unreal.VerticalBox, "PaletteList", column.get_name())
    gap(listing, top=10)
    for i in range(FORGE_PALETTE_ROWS):
        line = rounded(widget(bp, unreal.Border, f"PaletteRow{i}", listing.get_name()), 5, (0, 0, 0, 0))
        line.set_editor_property("padding", unreal.Margin(12, 4, 12, 5))
        gap(line, top=2)
        label = widget(bp, unreal.TextBlock, f"PaletteRow{i}Name", line.get_name())
        text_style(label, "", 17, GREY, "Bold")
    hints = widget(bp, unreal.HorizontalBox, "PaletteHints", column.get_name())
    gap(hints, top=12)
    for i, (key, action) in enumerate((("^ / v", "OBJECT"), ("INS", "PLACE"))):
        hint = keycap(bp, f"PaletteHint{i}", hints.get_name(), key, action, key_size=15, action_size=14)
        hint.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 18, 0))

    # The toast: what the last key did.
    toast = rounded(widget(bp, unreal.Border, "Toast", "Root"), 8, FORGE_FILL)
    toast.set_editor_property("padding", unreal.Margin(0, 0, 20, 0))
    place(toast, (0.5, 0.875), (0.5, 1.0))
    toast.set_visibility(unreal.SlateVisibility.COLLAPSED)
    toast_row = widget(bp, unreal.HorizontalBox, "ToastRow", toast.get_name())
    accent = sized(bp, "ToastAccentSize", toast_row.get_name(), width=4, height=46)
    rounded(widget(bp, unreal.Border, "ToastAccent", accent.get_name()), 2, ACCENT)
    said = widget(bp, unreal.TextBlock, "ToastText", toast_row.get_name())
    text_style(said, "", 22, WHITE, "Bold")
    said.get_editor_property("slot").set_padding(unreal.Margin(16, 0, 0, 0))
    middle(said)

    # The control bar.
    strip = rounded(widget(bp, unreal.Border, "ControlBar", "Root"), 10, FORGE_FILL)
    strip.set_editor_property("padding", unreal.Margin(22, 12, 4, 12))
    place(strip, (0.5, 0.955), (0.5, 1.0))
    row = widget(bp, unreal.HorizontalBox, "ControlRow", strip.get_name())
    for i in range(FORGE_CONTROLS):
        control = keycap(bp, f"Control{i}", row.get_name(), "B", "MONITOR")
        control.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 22, 0))

    finish(bp, name, root=FORGE_ROOT)


def build_forge_label():
    full = f"{FORGE_ROOT}/PAL_MJOLNIR_ForgeUI"
    if eal.does_asset_exist(full):
        eal.delete_asset(full)
    label = assets.create_asset("PAL_MJOLNIR_ForgeUI", FORGE_ROOT, unreal.PrimaryAssetLabel, unreal.DataAssetFactory())
    rules = label.get_editor_property("rules")
    rules.set_editor_property("chunk_id", FORGE_CHUNK)
    rules.set_editor_property("apply_recursively", True)
    rules.set_editor_property("cook_rule", unreal.PrimaryAssetCookRule.ALWAYS_COOK)
    label.set_editor_property("rules", rules)
    label.set_editor_property("label_assets_in_my_directory", True)
    eal.save_loaded_asset(label)


THEATER_SCRUB_WIDTH = 1120
THEATER_SCRUB_HEIGHT = 10
THEATER_MARKS = 24
THEATER_BROWSER_ROWS = 48
THEATER_CONTROLS = (
    ("[", "PREV BOOKMARK"),
    ("]", "NEXT BOOKMARK"),
    ("- / +", "SPEED"),
    ("P", "PAUSE"),
    ("F6", "CAMERA"),
    ("F7", "SHARE"),
    ("H", "HIDE HUD"),
)


def theater_card_chrome(bp, name, parent, padding):
    if CHROME.get("PanelGlass"):
        return panel(bp, name, parent, alpha=0.84, padding=padding, glass=True)
    card = rounded(widget(bp, unreal.Border, name, parent), 10, FORGE_FILL)
    card.set_editor_property("padding", unreal.Margin(*padding))
    return card


def build_theater_hud():
    """The in-game Theater overlay (`WBP_MJOLNIRTheater`, mods/MJOLNIRTheater/Scripts/hud.lua):
    active camera/film badge, Hub tier & compression status card, bottom scrub timeline with
    up to 24 highlight markers, playhead, bookmark callout, toast banner, and control bar."""
    name = "WBP_MJOLNIRTheater"
    bp = fresh_widget(name)
    hud_root(bp)

    # Top-left badge.
    badge = theater_card_chrome(bp, "TheaterBadgeCard", "Root", (20, 14, 24, 16))
    place(badge, (0.018, 0.032), (0.0, 0.0))
    bstack = widget(bp, unreal.VerticalBox, "TheaterBadge", badge.get_name())
    title = widget(bp, unreal.TextBlock, "TheaterTitle", bstack.get_name())
    text_style(title, "THEATER", 36, ACCENT, "Bold")
    shadowed(title)
    line = rule(bp, "TheaterRule", bstack.get_name(), color=LINE, height=2)
    line.set_width_override(280)
    gap(line, top=6)
    cam = widget(bp, unreal.TextBlock, "CameraMode", bstack.get_name())
    text_style(cam, "FLYING", 21, WHITE, "Bold")
    gap(cam, top=8)
    shadowed(cam)
    sub = widget(bp, unreal.TextBlock, "FilmSubtitle", bstack.get_name())
    text_style(sub, "", 15, ACCENT, "Bold")
    gap(sub, top=2)
    sub.set_visibility(unreal.SlateVisibility.COLLAPSED)
    meta = widget(bp, unreal.TextBlock, "FilmMeta", bstack.get_name())
    text_style(meta, "WAITING FOR SAVED FILM", 15, GREY)
    gap(meta, top=2)
    shadowed(meta)

    # Top-right replay / Hub attachment card.
    rcard = theater_card_chrome(bp, "ReplayStatusCard", "Root", (20, 14, 20, 16))
    place(rcard, (0.982, 0.032), (1.0, 0.0))
    rstack = widget(bp, unreal.VerticalBox, "ReplayStatusStack", rcard.get_name())
    rtier = widget(bp, unreal.TextBlock, "ReplayTier", rstack.get_name())
    text_style(rtier, "SAVED FILM", 14, ACCENT, "Bold")
    rsize = widget(bp, unreal.TextBlock, "ReplaySize", rstack.get_name())
    text_style(rsize, "RECORDING", 19, WHITE, "Bold")
    shadowed(rsize)
    rstate = widget(bp, unreal.TextBlock, "ReplayState", rstack.get_name())
    text_style(rstate, "AUTO-ATTACH <= 4 MIB  |  SHARE <= 24 MIB", 14, GREY)

    # Bottom scrub timeline & highlight markers.
    scrub = theater_card_chrome(bp, "ScrubPanel", "Root", (24, 14, 24, 16))
    place(scrub, (0.5, 0.885), (0.5, 1.0))
    sstack = widget(bp, unreal.VerticalBox, "ScrubStack", scrub.get_name())
    stop = widget(bp, unreal.HorizontalBox, "ScrubTop", sstack.get_name())
    pstate = widget(bp, unreal.TextBlock, "PlayState", stop.get_name())
    text_style(pstate, "PLAYING", 16, ACCENT, "Bold")
    sval = widget(bp, unreal.TextBlock, "SpeedValue", stop.get_name())
    text_style(sval, "1.00x", 16, WHITE, "Bold")
    sval.get_editor_property("slot").set_padding(unreal.Margin(14, 0, 0, 0))
    fill(widget(bp, unreal.Spacer, "ScrubSpace", stop.get_name()), 1)
    tval = widget(bp, unreal.TextBlock, "TimeValue", stop.get_name())
    text_style(tval, "0:00", 16, WHITE, "Bold")
    tickval = widget(bp, unreal.TextBlock, "TickValue", stop.get_name())
    text_style(tickval, "TICK 0", 15, GREY, "Bold")
    tickval.get_editor_property("slot").set_padding(unreal.Margin(16, 0, 0, 0))

    track_box = sized(bp, "ScrubTrack", sstack.get_name(), width=THEATER_SCRUB_WIDTH, height=26)
    gap(track_box, top=8)
    scanvas = widget(bp, unreal.CanvasPanel, "ScrubCanvas", track_box.get_name())
    bar_box = sized(bp, "ScrubBar", scanvas.get_name(), width=THEATER_SCRUB_WIDTH, height=THEATER_SCRUB_HEIGHT)
    place(bar_box, (0.0, 0.5), (0.0, 0.5))
    frame = widget(bp, unreal.Overlay, "ScrubFrame", bar_box.get_name())
    back = rounded(widget(bp, unreal.Border, "ScrubBack", frame.get_name()), 4, (0.85, 0.95, 1.0, 0.14))
    lane = widget(bp, unreal.HorizontalBox, "ScrubLane", frame.get_name())
    for w in (back, lane):
        slot = w.get_editor_property("slot")
        slot.set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        slot.set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
    sfill = widget(bp, unreal.SizeBox, "ScrubFill", lane.get_name())
    sfill.set_width_override(0)
    sfill.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
    sfill.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_FILL)
    rounded(widget(bp, unreal.Border, "ScrubInk", sfill.get_name()), 4, ACCENT)
    fill(widget(bp, unreal.Spacer, "ScrubRest", lane.get_name()), 1)

    for i in range(THEATER_MARKS):
        mbox = sized(bp, f"Mark{i}", scanvas.get_name(), width=6, height=22)
        place(mbox, (0.0, 0.5), (0.5, 0.5), (0.0, 0.0))
        mbox.set_visibility(unreal.SlateVisibility.COLLAPSED)
        rounded(widget(bp, unreal.Border, f"Mark{i}Ink", mbox.get_name()), 2, GOLD)

    shead = sized(bp, "ScrubHead", scanvas.get_name(), width=8, height=24)
    place(shead, (0.0, 0.5), (0.5, 0.5), (0.0, 0.0))
    rounded(widget(bp, unreal.Border, "ScrubHeadInk", shead.get_name()), 3, WHITE)

    bnow = widget(bp, unreal.TextBlock, "BookmarkNow", sstack.get_name())
    text_style(bnow, "", 16, GOLD, "Bold")
    gap(bnow, top=6)
    bnow.set_visibility(unreal.SlateVisibility.COLLAPSED)

    # Toast above scrub panel.
    toast = theater_card_chrome(bp, "Toast", "Root", (0, 0, 20, 0))
    place(toast, (0.5, 0.77), (0.5, 1.0))
    toast.set_visibility(unreal.SlateVisibility.COLLAPSED)
    trow = widget(bp, unreal.HorizontalBox, "ToastRow", toast.get_name())
    tacc = sized(bp, "ToastAccentSize", trow.get_name(), width=4, height=44)
    rounded(widget(bp, unreal.Border, "ToastAccent", tacc.get_name()), 2, ACCENT)
    tsaid = widget(bp, unreal.TextBlock, "ToastText", trow.get_name())
    text_style(tsaid, "", 20, WHITE, "Bold")
    tsaid.get_editor_property("slot").set_padding(unreal.Margin(16, 0, 0, 0))
    middle(tsaid)

    # Bottom control bar.
    strip = theater_card_chrome(bp, "ControlBar", "Root", (22, 12, 4, 12))
    place(strip, (0.5, 0.955), (0.5, 1.0))
    crow = widget(bp, unreal.HorizontalBox, "ControlRow", strip.get_name())
    for i, (key, action) in enumerate(THEATER_CONTROLS):
        control = keycap(bp, f"Control{i}", crow.get_name(), key, action, key_size=16, action_size=15)
        control.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 22, 0))

    finish(bp, name)


def build_theater_browser():
    """In-game Saved Films browser (`WBP_MJOLNIRTheaterBrowser`,
    mods/MJOLNIRLobby/Scripts/theater_browser.lua): lists all local `.film`
    captures across autosave & SavedFilms with filter chips, search, live map
    cover preview, telemetry stats, PLAY FILM, and SHARE TO HUB."""
    name = "WBP_MJOLNIRTheaterBrowser"
    bp = fresh_widget(name, unreal.CommonActivatableWidget)
    screen_canvas(bp)
    screen_header(bp, "THEATER", "SAVED FILMS")
    events = []

    # Top filter & search bar across the full content width.
    bar_wrap = sized(bp, "TopBarSize", "Root", width=2252)
    place(bar_wrap, (0.06, 0.217), (0.0, 0.0))
    bar = widget(bp, unreal.HorizontalBox, "TopBar", bar_wrap.get_name())

    for key, label in (
        ("All", "ALL FILMS"),
        ("Mp", "MULTIPLAYER"),
        ("Forge", "FORGE"),
        ("Shared", "ON HUB"),
        ("Bookmarked", "BOOKMARKS"),
    ):
        chip = widget(bp, unreal.Button, f"Filter{key}", bar.get_name())
        row_button_style(chip, padding=(18, 9, 18, 9))
        chip.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 10, 0))
        middle(chip)
        txt = widget(bp, unreal.TextBlock, f"Filter{key}Label", chip.get_name())
        text_style(txt, label, 17, WHITE, "Bold")
        ev_key = key.lower()
        events += [
            (chip.get_name(), "OnClicked", f"filter:{ev_key}"),
            (chip.get_name(), "OnHovered", f"btn_hover:Filter{key}"),
            (chip.get_name(), "OnUnhovered", f"btn_unhover:Filter{key}"),
        ]

    sbox_wrap = sized(bp, "SearchWrap", bar.get_name(), width=430)
    sbox_wrap.get_editor_property("slot").set_padding(unreal.Margin(8, 0, 10, 0))
    middle(sbox_wrap)
    sbar = widget(bp, unreal.Border, "SearchBorder", sbox_wrap.get_name())
    if CHROME.get("PanelSubtle"):
        sbar.set_editor_property("background", box_brush(CHROME["PanelSubtle"], (0.08, 0.12, 0.08, 0.12)))
        sbar.set_editor_property("brush_color", unreal.LinearColor(1.0, 1.0, 1.0, 1.0))
    else:
        rounded(sbar, 8, (0.005, 0.018, 0.03, 0.82))
    sbar.set_editor_property("padding", unreal.Margin(14, 4, 8, 4))
    srow = widget(bp, unreal.HorizontalBox, "SearchRow", sbar.get_name())
    sinput = widget(bp, unreal.EditableTextBox, "SearchBox", srow.get_name())
    sinput.set_editor_property("hint_text", unreal.Text("SEARCH MAP, FILE, DATE"))
    sinput.set_editor_property("clear_keyboard_focus_on_commit", False)
    text_input_style(sinput, 19)
    fill(sinput, 1)
    middle(sinput)
    sclear = widget(bp, unreal.Button, "SearchClear", srow.get_name())
    flat_style(sclear, (0, 0, 0, 0), (0.12, 0.32, 0.43, 0.8), (0.20, 0.48, 0.60, 0.95), padding=(10, 5, 10, 5))
    middle(sclear)
    sclear.set_visibility(unreal.SlateVisibility.COLLAPSED)
    text_style(widget(bp, unreal.TextBlock, "SearchClearLabel", sclear.get_name()), "CLEAR", 14, GREY)
    events += [
        ("SearchBox", "OnTextChanged", "search"),
        ("SearchBox", "OnTextCommitted", "searched"),
        ("SearchClear", "OnClicked", "search_clear"),
    ]

    ref = widget(bp, unreal.Button, "Refresh", bar.get_name())
    row_button_style(ref, padding=(18, 9, 18, 9))
    middle(ref)
    text_style(widget(bp, unreal.TextBlock, "RefreshLabel", ref.get_name()), "REFRESH", 17, ACCENT, "Bold")
    events += [
        ("Refresh", "OnClicked", "refresh"),
        ("Refresh", "OnHovered", "btn_hover:Refresh"),
        ("Refresh", "OnUnhovered", "btn_unhover:Refresh"),
    ]

    cnt = widget(bp, unreal.TextBlock, "CountLabel", bar.get_name())
    text_style(cnt, "0 SAVED FILMS", 18, GREY, "Bold")
    cnt.set_editor_property("justification", unreal.TextJustify.RIGHT)
    fill(cnt, 1)
    middle(cnt)

    # Signature left cyan guide rail beside the film table.
    if CHROME.get("LeftRail"):
        rail_size = sized(bp, "BrowserRailSize", "Root", width=10, height=850)
        place(rail_size, (0.048, 0.265), (0.5, 0.0))
        rail_img = widget(bp, unreal.Image, "BrowserRail", rail_size.get_name())
        rail_img.set_brush_from_texture(CHROME["LeftRail"], False)
        rail_img.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)

    # Left list panel.
    list_panel = panel(bp, "ListPanel", "Root", padding=(20, 18, 20, 16))
    place(list_panel, (0.06, 0.265), (0.0, 0.0))
    sized(bp, "ListSize", "ListPanel", width=1310, height=816)
    widget(bp, unreal.VerticalBox, "ListStack", "ListSize")
    top_rule(bp, "ListRule", "ListStack")

    thead = widget(bp, unreal.HorizontalBox, "TableHeader", "ListStack")
    thead.get_editor_property("slot").set_padding(unreal.Margin(14, 2, 14, 8))
    h_map = widget(bp, unreal.TextBlock, "HeadMap", thead.get_name())
    text_style(h_map, "MAP / MODE / RECORDED", 15, ACCENT, "Bold")
    fill(h_map, 1)
    for hkey, htitle, hwidth in (("Duration", "LENGTH", 115), ("Size", "SIZE", 125), ("Hub", "STATUS", 120)):
        hbox = sized(bp, f"Head{hkey}Size", thead.get_name(), width=hwidth)
        htxt = widget(bp, unreal.TextBlock, f"Head{hkey}", hbox.get_name())
        text_style(htxt, htitle, 15, ACCENT, "Bold")
        htxt.set_editor_property("justification", unreal.TextJustify.RIGHT)
    sized(bp, "HeadScrollGap", thead.get_name(), width=sum(SCROLLBAR))
    gap(rule(bp, "TableHeaderRule", "ListStack"), bottom=8)

    scroll_box = sized(bp, "FilmScrollSize", "ListStack", height=740)
    scroll = widget(bp, unreal.ScrollBox, "FilmScroll", scroll_box.get_name())
    slim_scroll(scroll, "FilmScroll")

    empty_box = widget(bp, unreal.VerticalBox, "EmptyBox", scroll.get_name())
    empty_box.set_visibility(unreal.SlateVisibility.COLLAPSED)
    empty_box.get_editor_property("slot").set_padding(unreal.Margin(24, 36, 24, 24))
    etitle = widget(bp, unreal.TextBlock, "EmptyTitle", empty_box.get_name())
    text_style(etitle, "NO SAVED FILMS FOUND", 26, WHITE, "Bold")
    ebody = widget(bp, unreal.TextBlock, "EmptyBody", empty_box.get_name())
    text_style(ebody, "Play a multiplayer or Forge match with MJOLNIRTheater enabled, or open a replay from the Hub.", 18, GREY)
    wrapped(ebody)
    gap(ebody, top=8)

    for i in range(THEATER_BROWSER_ROWS):
        row = widget(bp, unreal.Button, f"FilmRow{i}", scroll.get_name())
        row_button_style(row, padding=(14, 10, 14, 10))
        row.set_visibility(unreal.SlateVisibility.COLLAPSED)
        gap(row, bottom=5)
        cols = widget(bp, unreal.HorizontalBox, f"FilmRow{i}Cols", row.get_name())
        unpadded(cols)
        cols.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_FILL)
        cols.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_CENTER)

        cbox = sized(bp, f"FilmRow{i}CodeSize", cols.get_name(), width=70)
        middle(cbox)
        cpill = widget(bp, unreal.Border, f"FilmRow{i}CodeBox", cbox.get_name())
        rounded(cpill, 6, (0.04, 0.13, 0.19, 0.85), padding=(8, 6, 8, 6))
        ctxt = widget(bp, unreal.TextBlock, f"FilmRow{i}Code", cpill.get_name())
        text_style(ctxt, "BGL", 16, ACCENT, "Bold")
        ctxt.set_editor_property("justification", unreal.TextJustify.CENTER)

        mcol = widget(bp, unreal.VerticalBox, f"FilmRow{i}Meta", cols.get_name())
        mcol.get_editor_property("slot").set_padding(unreal.Margin(14, 0, 12, 0))
        fill(mcol, 1)
        middle(mcol)
        ftitle = widget(bp, unreal.TextBlock, f"FilmRow{i}Title", mcol.get_name())
        text_style(ftitle, "", 21, WHITE, "Bold")
        ftitle.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        fsub = widget(bp, unreal.TextBlock, f"FilmRow{i}Sub", mcol.get_name())
        text_style(fsub, "", 15, GREY)
        fsub.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
        gap(fsub, top=2)

        dbox = sized(bp, f"FilmRow{i}DurationSize", cols.get_name(), width=115)
        middle(dbox)
        dtxt = widget(bp, unreal.TextBlock, f"FilmRow{i}Duration", dbox.get_name())
        text_style(dtxt, "", 18, WHITE, "Bold")
        dtxt.set_editor_property("justification", unreal.TextJustify.RIGHT)

        sbox = sized(bp, f"FilmRow{i}SizeBox", cols.get_name(), width=125)
        middle(sbox)
        stxt = widget(bp, unreal.TextBlock, f"FilmRow{i}Size", sbox.get_name())
        text_style(stxt, "", 16, GREY)
        stxt.set_editor_property("justification", unreal.TextJustify.RIGHT)

        bbox = sized(bp, f"FilmRow{i}BadgeBox", cols.get_name(), width=120)
        middle(bbox)
        btxt = widget(bp, unreal.TextBlock, f"FilmRow{i}Badge", bbox.get_name())
        text_style(btxt, "", 15, GOLD, "Bold")
        btxt.set_editor_property("justification", unreal.TextJustify.RIGHT)

        events += [
            (f"FilmRow{i}", "OnClicked", f"film:{i}"),
            (f"FilmRow{i}", "OnHovered", f"film_hover:{i}"),
            (f"FilmRow{i}", "OnUnhovered", f"film_unhover:{i}"),
        ]

    # Right Selected Film Inspector panel.
    detail = panel(bp, "DetailPanel", "Root", padding=(28, 22, 28, 22))
    place(detail, (0.94, 0.265), (1.0, 0.0))
    sized(bp, "DetailSize", "DetailPanel", width=846, height=810)
    dstack = widget(bp, unreal.VerticalBox, "DetailStack", "DetailSize")
    top_rule(bp, "DetailRule", "DetailStack")

    dhead = widget(bp, unreal.HorizontalBox, "DetailHead", dstack.get_name())
    gap(dhead, bottom=4)
    cover = map_image(bp, "DetailCover", dhead.get_name(), 448, 252)
    cover.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 20, 0))

    dmeta = widget(bp, unreal.VerticalBox, "DetailMeta", dhead.get_name())
    fill(dmeta, 1)
    middle(dmeta)
    dmode = widget(bp, unreal.TextBlock, "DetailMode", dmeta.get_name())
    text_style(dmode, "SLAYER  /  60 HZ", 16, ACCENT, "Bold")
    dtitle = widget(bp, unreal.TextBlock, "DetailTitle", dmeta.get_name())
    text_style(dtitle, "SELECT A SAVED FILM", 30, WHITE, "Bold")
    wrapped(dtitle)
    gap(dtitle, top=6)
    drec = widget(bp, unreal.TextBlock, "DetailRecorded", dmeta.get_name())
    text_style(drec, "", 15, GREY)
    wrapped(drec)
    gap(drec, top=6)

    gap(rule(bp, "DetailStatsRule", dstack.get_name()), top=12, bottom=12)

    stat_rows = (
        (("StatDuration", "DURATION"), ("StatSize", "FILE SIZE")),
        (("StatTier", "HUB TIER"), ("StatBookmarks", "BOOKMARKS")),
        (("StatPlayers", "PLAYERS"), ("StatFile", "FILE NAME")),
    )
    for ridx, pair in enumerate(stat_rows):
        sgrid = widget(bp, unreal.HorizontalBox, f"DetailStatRow{ridx}", dstack.get_name())
        gap(sgrid, bottom=10)
        for cidx, (skey, slabel) in enumerate(pair):
            tile = widget(bp, unreal.Border, f"{skey}Tile", sgrid.get_name())
            if CHROME.get("PanelSubtle"):
                tile.set_editor_property("background", box_brush(CHROME["PanelSubtle"], (0.08, 0.12, 0.08, 0.12)))
                tile.set_editor_property("brush_color", unreal.LinearColor(1.0, 1.0, 1.0, 1.0))
            else:
                tile.set_editor_property("brush_color", unreal.LinearColor(0.02, 0.05, 0.08, 0.72))
            tile.set_editor_property("padding", unreal.Margin(14, 10, 14, 10))
            tile.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)
            fill(tile, 1)
            tile.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 10 if cidx == 0 else 0, 0))
            scol = widget(bp, unreal.VerticalBox, f"{skey}Col", tile.get_name())
            lbl = widget(bp, unreal.TextBlock, f"{skey}Label", scol.get_name())
            text_style(lbl, slabel, 13, ACCENT, "Bold")
            val = widget(bp, unreal.TextBlock, f"{skey}Value", scol.get_name())
            text_style(val, "—", 18, WHITE, "Bold")
            val.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
            gap(val, top=3)

    notice = widget(bp, unreal.Border, "ShareNotice", dstack.get_name())
    rounded(notice, 8, (0.03, 0.11, 0.16, 0.90), padding=(14, 10, 14, 10))
    gap(notice, top=4, bottom=6)
    notice.set_visibility(unreal.SlateVisibility.COLLAPSED)
    ntext = widget(bp, unreal.TextBlock, "ShareNoticeText", notice.get_name())
    text_style(ntext, "", 16, ACCENT, "Bold")
    wrapped(ntext)

    fill(widget(bp, unreal.Spacer, "DetailSpacer", dstack.get_name()), 1)

    play_btn = menu_button(bp, "PlayFilm", "PLAY FILM", dstack.get_name(), size=24, events=events,
                           align="center", padding=(28, 14, 28, 14))
    gap(play_btn, bottom=8)
    events.append(("PlayFilm", "OnClicked", "play"))

    act_row = widget(bp, unreal.HorizontalBox, "DetailActions", dstack.get_name())
    for idx, (bkey, blabel, bev, collapsed) in enumerate((
        ("ShareFilm", "SHARE TO HUB", "share", False),
        ("OpenHub", "OPEN ON HUB", "open_hub", True),
        ("Back", "BACK", "back", False),
    )):
        btn = menu_button(bp, bkey, blabel, act_row.get_name(), size=18, events=events,
                          align="center", padding=(14, 12, 14, 12))
        fill(btn, 1)
        btn.get_editor_property("slot").set_padding(unreal.Margin(0, 0, 8 if idx < 2 else 0, 0))
        if collapsed:
            btn.set_visibility(unreal.SlateVisibility.COLLAPSED)
        events.append((bkey, "OnClicked", bev))

    text_style(
        footer(bp, hints=(("ENTER", "PLAY FILM"), ("F7", "SHARE"), ("ESC", "BACK"))),
        "SELECT A SAVED FILM TO WATCH IN THEATER OR SHARE TO MJOLNIRCORE.COM",
        19,
        GREY,
    )

    if not ui.compile_widget(bp):
        fail(f"{name} does not compile (widget tree)")
    if not ui.add_string_function(bp, "MJ_Event", "Name", ""):
        fail("MJ_Event")
    bind_events(bp, events)
    finish_screen(bp, name)


# The Armory (docs/armory.md): the player's Spartan, drawn by the game into a
# render target, with the pieces to choose from at its left and the chosen
# one's details at its right. Neither side may cover the figure, which stands
# between them: 894 to 1766 of the 2560 design width.
ARMORY_LIST = 740          # the left panel's width
ARMORY_DETAILS = 640       # the right panel's
ARMORY_HEIGHT = 940        # both, from 0.208 down
ARMORY_CELLS = (4, 6)      # columns, rows: 24 a page, the hub's page size too
ARMORY_CELL = (169, 112)
ARMORY_PICTURE = (160, 80)  # the game's own previews are 2048x1024
ARMORY_SWATCHES = (8, 3)   # columns, rows
ARMORY_SWATCH = (65, 48)
ARMORY_TABS = (("TabArmor", "ARMOR"), ("TabHelmet", "HELMET"), ("TabWeapons", "WEAPONS"),
               ("TabLooks", "MY LOOKS"), ("TabHub", "HUB"))
ARMORY_HINTS = 6           # the footer's key hints: the first two shown, the rest for Lua
ARMORY_ZOOM = 320          # how far the wheel turns, from all of the figure to its helmet
ARMORY_SHARE = (800, 450)  # the picture that will be shared, 16:9


def armory_icons():
    """The Armory's three textures, as T_MJArmory_<Name>: `Lock` and `Check`,
    white glyphs an Image tints, and `Clear`, which draws nothing. An Image
    with no texture is a white block, so every picture Lua fills in starts as
    Clear. Shapes this plain are drawn here, into Intermediate, and imported
    from there."""
    side, fine = 64, 4

    def box(x, y, x0, y0, x1, y1, r):
        dx = max(x0 + r - x, 0, x - (x1 - r))
        dy = max(y0 + r - y, 0, y - (y1 - r))
        return dx * dx + dy * dy <= r * r

    def lock(x, y):
        """A closed padlock: the shackle, the body, and its keyhole."""
        if box(x, y, 0.18, 0.44, 0.82, 0.92, 0.07):
            return not box(x, y, 0.45, 0.59, 0.55, 0.77, 0.05)
        return y < 0.5 and box(x, y, 0.28, 0.08, 0.72, 0.9, 0.22) and not box(x, y, 0.38, 0.18, 0.62, 0.9, 0.12)

    def check(x, y):
        """A tick: two strokes with round ends."""
        for x0, y0, x1, y1 in ((0.16, 0.54, 0.40, 0.78), (0.40, 0.78, 0.86, 0.24)):
            dx, dy = x1 - x0, y1 - y0
            t = min(1, max(0, ((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy)))
            if (x - x0 - t * dx) ** 2 + (y - y0 - t * dy) ** 2 <= 0.075 ** 2:
                return True
        return False

    folder = os.path.join(unreal.Paths.convert_relative_path_to_full(unreal.Paths.project_intermediate_dir()),
                          "ArmoryIcons")
    os.makedirs(folder, exist_ok=True)
    for name, shape in (("Lock", lock), ("Check", check), ("Clear", lambda x, y: False)):
        rows = bytearray()
        for py in range(side):
            rows.append(0)   # this row is not filtered
            for px in range(side):
                hits = sum(bool(shape((px + (i + 0.5) / fine) / side, (py + (j + 0.5) / fine) / side))
                           for i in range(fine) for j in range(fine))
                rows += bytes((255, 255, 255, round(255 * hits / fine ** 2)))
        png = b"\x89PNG\r\n\x1a\n"
        for kind, body in ((b"IHDR", struct.pack(">IIBBBBB", side, side, 8, 6, 0, 0, 0)),
                           (b"IDAT", zlib.compress(bytes(rows))), (b"IEND", b"")):
            png += struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
        with open(os.path.join(folder, name + ".png"), "wb") as f:
            f.write(png)
    # Shown at a third of their size and less: mips keep the edges clean.
    return import_hud_icons(folder, f"{ROOT}/Armory", "T_MJArmory_", mips=True)


def armory_button(bp, name, label, parent, events, size=20, padding=(16, 12, 16, 12), chrome=True,
                  mark=False):
    """A button, its centred text `<name>Text`, and its three events: a menu
    button (gold when it is a primary), or without `chrome` a row button.
    With `mark` it is one of a set, and `<name>Mark` is the gold bar that
    shows it chosen."""
    if chrome:
        button = menu_button(bp, name, label, parent, size=size, align="center", padding=padding, suffix="Text")
    else:
        button = widget(bp, unreal.Button, name, parent)
        row_button_style(button, padding=(0, 0, 0, 0))
        face = widget(bp, unreal.Overlay, f"{name}Face", name)
        over(face, "FILL", "FILL")
        block = widget(bp, unreal.TextBlock, f"{name}Text", face.get_name())
        text_style(block, label, size, WHITE)
        over(block, "CENTER", "CENTER", padding)
        if mark:
            # In from the glass, whose edge is drawn 2 inside the button's.
            over(armory_mark(bp, f"{name}Mark", face.get_name()), "FILL", "BOTTOM", (3, 0, 3, 3))
    armory_events(events, name)
    return button


def armory_events(events, name):
    """A click sends the button's own name."""
    events += [(name, "OnClicked", name), (name, "OnHovered", f"btn_hover:{name}"),
               (name, "OnUnhovered", f"btn_unhover:{name}")]


def armory_field(bp, name, parent, hint, events, size=20):
    """A text box `<name>` in its frame `<name>Field`, which is returned."""
    field = widget(bp, unreal.Border, f"{name}Field", parent)
    if CHROME.get("PanelSubtle"):
        field.set_editor_property("background", box_brush(CHROME["PanelSubtle"], (0.08, 0.12, 0.08, 0.12)))
        field.set_editor_property("brush_color", unreal.LinearColor(1.0, 1.0, 1.0, 1.0))
    else:
        rounded(field, 8, (0.005, 0.018, 0.03, 0.82))
    field.set_editor_property("padding", unreal.Margin(14, 3, 10, 3))
    box = widget(bp, unreal.EditableTextBox, name, field.get_name())
    box.set_editor_property("hint_text", unreal.Text(hint))
    box.set_editor_property("clear_keyboard_focus_on_commit", False)
    text_input_style(box, size)
    events += [(name, "OnTextChanged", f"{name}:changed"), (name, "OnTextCommitted", f"{name}:committed")]
    return field


def over(w, horizontal, vertical, padding=(0, 0, 0, 0)):
    """Where an Overlay or a Button puts its child."""
    slot = w.get_editor_property("slot")
    slot.set_horizontal_alignment(getattr(unreal.HorizontalAlignment, f"H_ALIGN_{horizontal}"))
    slot.set_vertical_alignment(getattr(unreal.VerticalAlignment, f"V_ALIGN_{vertical}"))
    slot.set_padding(unreal.Margin(*padding))


def one_line(block):
    """Text cut to its own width with an ellipsis. Slate measures that against
    the clipping rectangle, so the block clips to itself. Its slot centers it,
    not its justification, which would cut a long text at both ends."""
    block.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.ELLIPSIS)
    block.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)


def any_words(block):
    """Wrapped text from outside, such as a hub look's name (any 60 characters,
    spaces or not) or a server's answer: a word wider than the line breaks."""
    wrapped(block)
    block.set_editor_property("wrapping_policy", unreal.TextWrappingPolicy.ALLOW_PER_CHARACTER_WRAPPING)


def cut_short(block):
    """any_words() in a box of fixed size: what does not fit ends in an
    ellipsis."""
    any_words(block)
    block.set_editor_property("text_overflow_policy", unreal.TextOverflowPolicy.MULTILINE_ELLIPSIS)
    block.set_clipping(unreal.WidgetClipping.CLIP_TO_BOUNDS)


def armory_image(bp, name, parent, icon, width, height, tint=None):
    """An Image `<name>` in a SizeBox `<name>Size`, which is returned."""
    size = sized(bp, f"{name}Size", parent, width=width, height=height)
    image = widget(bp, unreal.Image, name, size.get_name())
    image.set_brush_from_texture(icon, False)
    image.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)
    if tint:
        image.set_color_and_opacity(unreal.LinearColor(*tint))
    return size


def armory_mark(bp, name, parent, height=4):
    """A gold bar along the foot of a choice, hidden until Lua shows it."""
    size = sized(bp, f"{name}Size", parent, height=height)
    ink = widget(bp, unreal.Border, name, size.get_name())
    ink.set_editor_property("brush_color", unreal.LinearColor(*GOLD))
    ink.set_visibility(unreal.SlateVisibility.HIDDEN)
    return size


def armory_cell(bp, i, parent, icons, events):
    """One choice: its picture over its name, the lock at its top right, the
    equipped mark at its top left, `CellPick<i>` lit behind them while it is
    the one shown on the figure. The box around the button keeps its place
    in the grid when Lua hides the button."""
    key = f"Cell{i}"
    size = sized(bp, f"{key}Size", parent, width=ARMORY_CELL[0], height=ARMORY_CELL[1])
    if i % ARMORY_CELLS[0]:
        size.get_editor_property("slot").set_padding(unreal.Margin(8, 0, 0, 0))
    button = widget(bp, unreal.Button, key, size.get_name())
    row_button_style(button, padding=(0, 0, 0, 0))
    armory_events(events, key)
    face = widget(bp, unreal.Overlay, f"{key}Face", key)
    over(face, "FILL", "FILL")
    # The chosen cell's light: a brighter tint on the button does not show.
    pick = widget(bp, unreal.Image, f"CellPick{i}", face.get_name())
    pick.set_editor_property("brush", box_brush(CHROME.get("RowCyanPress"), (0.06, 0.16, 0.06, 0.16)))
    pick.set_visibility(unreal.SlateVisibility.HIDDEN)
    over(pick, "FILL", "FILL")
    # Lua narrows a hub look's box to its 16:9 picture.
    picture = armory_image(bp, f"CellImage{i}", face.get_name(), icons.get("Clear"), *ARMORY_PICTURE)
    over(picture, "CENTER", "TOP", (0, 5, 0, 0))
    name = widget(bp, unreal.TextBlock, f"CellName{i}", face.get_name())
    text_style(name, "", 14, WHITE)
    one_line(name)
    over(name, "CENTER", "BOTTOM", (7, 0, 7, 5))
    for part, icon, tint, side in (("Lock", "Lock", GREY, "RIGHT"), ("Mark", "Check", GOLD, "LEFT")):
        badge = armory_image(bp, f"Cell{part}{i}", face.get_name(), icons.get(icon), 22, 22, tint)
        over(badge, side, "TOP", (9, 8, 9, 0))
        badge.get_content().set_visibility(unreal.SlateVisibility.HIDDEN)


def armory_list(bp, icons, events):
    """The left column: the tabs, and under them the page of choices."""
    column = sized(bp, "BrowseSize", "Root", width=ARMORY_LIST, height=ARMORY_HEIGHT)
    place(column, (0.06, 0.208), (0.0, 0.0))
    widget(bp, unreal.VerticalBox, "Browse", column.get_name())
    if CHROME.get("LeftRail"):
        rail = sized(bp, "BrowseRailSize", "Root", width=10, height=ARMORY_HEIGHT)
        place(rail, (0.048, 0.208), (0.5, 0.0))
        image = widget(bp, unreal.Image, "BrowseRail", rail.get_name())
        image.set_brush_from_texture(CHROME["LeftRail"], False)
        image.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)

    tabs_size = sized(bp, "TabsSize", "Browse", height=56)
    # The glass below is drawn 7 inside its panel.
    tabs_size.get_editor_property("slot").set_padding(unreal.Margin(7, 7, 7, 1))
    widget(bp, unreal.HorizontalBox, "Tabs", tabs_size.get_name())
    for i, (key, label) in enumerate(ARMORY_TABS):
        tab = widget(bp, unreal.Button, key, "Tabs")
        flat_style(tab, MODE_TAB_TINT, (0.12, 0.32, 0.43, 0.8), (0.20, 0.48, 0.60, 0.95))
        fill(tab, 1)
        tab.get_editor_property("slot").set_padding(unreal.Margin(0 if i == 0 else 2, 0, 0, 0))
        armory_events(events, key)
        face = widget(bp, unreal.Overlay, f"{key}Face", key)
        over(face, "FILL", "FILL")
        text = widget(bp, unreal.TextBlock, f"{key}Text", face.get_name())
        text_style(text, label, 18, WHITE)
        over(text, "CENTER", "CENTER")
        over(armory_mark(bp, f"{key}Mark", face.get_name()), "FILL", "BOTTOM")

    listing = panel(bp, "ListPanel", "Browse", padding=(20, 16, 20, 16))
    fill(listing, 1)
    widget(bp, unreal.VerticalBox, "ListStack", listing.get_name())
    # One line: what is listed, and at its right what the tab adds to it.
    head_size = sized(bp, "ListHeadSize", "ListStack", height=50)
    gap(head_size, bottom=10)
    widget(bp, unreal.HorizontalBox, "ListHead", head_size.get_name())
    title = widget(bp, unreal.TextBlock, "ListTitle", "ListHead")
    text_style(title, "ARMOR SETS", 24, WHITE)
    one_line(title)
    fill(title, 1)
    middle(title)

    weapons = sized(bp, "WeaponBar", "ListHead", width=440)
    weapons.set_visibility(unreal.SlateVisibility.COLLAPSED)
    widget(bp, unreal.HorizontalBox, "WeaponRow", weapons.get_name())
    armory_button(bp, "WeaponPrev", "<", "WeaponRow", events, size=22, padding=(20, 6, 20, 6), chrome=False)
    weapon = widget(bp, unreal.TextBlock, "WeaponName", "WeaponRow")
    text_style(weapon, "", 21, ACCENT)
    one_line(weapon)
    fill(weapon, 1)
    weapon.get_editor_property("slot").set_horizontal_alignment(unreal.HorizontalAlignment.H_ALIGN_CENTER)
    middle(weapon)
    armory_button(bp, "WeaponNext", ">", "WeaponRow", events, size=22, padding=(20, 6, 20, 6), chrome=False)

    hub = sized(bp, "HubBar", "ListHead", width=520)
    hub.set_visibility(unreal.SlateVisibility.COLLAPSED)
    widget(bp, unreal.HorizontalBox, "HubRow", hub.get_name())
    fill(armory_field(bp, "SearchBox", "HubRow", "SEARCH LOOKS", events, size=18), 1)
    for key, label in (("SortNew", "NEWEST"), ("SortLiked", "LIKED")):
        sort = armory_button(bp, key, label, "HubRow", events, size=16, padding=(16, 6, 16, 6), chrome=False,
                             mark=True)
        sort.get_editor_property("slot").set_padding(unreal.Margin(8, 0, 0, 0))

    area = widget(bp, unreal.Overlay, "GridArea", "ListStack")
    fill(area, 1)
    grid = widget(bp, unreal.VerticalBox, "Grid", area.get_name())
    over(grid, "FILL", "FILL")
    columns_, rows = ARMORY_CELLS
    for r in range(rows):
        line = widget(bp, unreal.HorizontalBox, f"GridRow{r}", "Grid")
        gap(line, bottom=8)
        for c in range(columns_):
            armory_cell(bp, r * columns_ + c, line.get_name(), icons, events)
    empty = widget(bp, unreal.TextBlock, "ListEmpty", area.get_name())
    text_style(empty, "", 22, GREY)
    empty.set_editor_property("justification", unreal.TextJustify.CENTER)
    any_words(empty)
    over(empty, "FILL", "CENTER", (60, 0, 60, 60))
    empty.set_visibility(unreal.SlateVisibility.COLLAPSED)

    widget(bp, unreal.HorizontalBox, "Pager", "ListStack")
    armory_button(bp, "PagePrev", "PREVIOUS", "Pager", events, size=17, padding=(20, 9, 20, 9), chrome=False)
    page = widget(bp, unreal.TextBlock, "PageText", "Pager")
    text_style(page, "", 18, (0.64, 0.78, 0.87, 1.0))
    page.set_editor_property("justification", unreal.TextJustify.CENTER)
    fill(page, 1)
    middle(page)
    armory_button(bp, "PageNext", "NEXT", "Pager", events, size=17, padding=(20, 9, 20, 9), chrome=False)


def armory_details(bp, events):
    """The right panel: the chosen piece, its colors, a look's name while it
    is being named, and what can be done with it."""
    details = panel(bp, "Details", "Root", padding=(32, 26, 32, 26))
    place(details, (0.94, 0.208), (1.0, 0.0))
    inner = ARMORY_DETAILS - 64
    sized(bp, "DetailsSize", "Details", width=inner, height=ARMORY_HEIGHT - 52)
    widget(bp, unreal.VerticalBox, "DetailsStack", "DetailsSize")
    top_rule(bp, "DetailsRule", "DetailsStack")
    name = widget(bp, unreal.TextBlock, "ItemName", "DetailsStack")
    text_style(name, "", 38, WHITE)
    any_words(name)
    state = widget(bp, unreal.TextBlock, "ItemState", "DetailsStack")
    text_style(state, "", 19, ACCENT)
    any_words(state)
    gap(state, top=8, bottom=14)
    gap(rule(bp, "ItemRule", "DetailsStack"), bottom=14)
    colors = widget(bp, unreal.VerticalBox, "ColorPanel", "DetailsStack")
    gap(colors, top=4, bottom=18)
    head = widget(bp, unreal.HorizontalBox, "ColorHead", colors.get_name())
    gap(head, bottom=12)
    text_style(widget(bp, unreal.TextBlock, "ColorTitle", head.get_name()), "ARMOR COLOR", 17, ACCENT, "Bold")
    color_name = widget(bp, unreal.TextBlock, "ColorName", head.get_name())
    text_style(color_name, "", 17, WHITE)
    color_name.set_editor_property("justification", unreal.TextJustify.RIGHT)
    fill(color_name, 1)
    columns_, rows = ARMORY_SWATCHES
    for r in range(rows):
        line = widget(bp, unreal.HorizontalBox, f"SwatchRow{r}", colors.get_name())
        gap(line, bottom=8)
        for c in range(columns_):
            key = f"Swatch{r * columns_ + c}"
            size = sized(bp, f"{key}Size", line.get_name(), width=ARMORY_SWATCH[0], height=ARMORY_SWATCH[1])
            if c:
                size.get_editor_property("slot").set_padding(unreal.Margin(8, 0, 0, 0))
            button = widget(bp, unreal.Button, key, size.get_name())
            flat_style(button, (0.30, 0.52, 0.64, 0.35), ACCENT, WHITE, padding=(3, 3, 3, 3))
            armory_events(events, key)
            face = widget(bp, unreal.Overlay, f"{key}Face", key)
            over(face, "FILL", "FILL")
            # No texture: a plain block, whose color Lua sets.
            ink = widget(bp, unreal.Image, key.replace("Swatch", "SwatchFill"), face.get_name())
            ink.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)
            ink.set_color_and_opacity(unreal.LinearColor(0.10, 0.14, 0.17, 1.0))
            over(ink, "FILL", "FILL")
            over(armory_mark(bp, key.replace("Swatch", "SwatchMark"), face.get_name(), height=6), "FILL", "BOTTOM")

    armory_custom(bp, colors.get_name(), events)

    # The text has the room that is left: under the colors, or the whole panel
    # for the pieces of a look, and less of it while a look is being named.
    text = widget(bp, unreal.TextBlock, "ItemText", "DetailsStack")
    text_style(text, "", 20, (0.64, 0.78, 0.87, 1.0))
    cut_short(text)
    fill(text, 1)
    gap(text, bottom=18)

    naming = widget(bp, unreal.VerticalBox, "NamePanel", "DetailsStack")
    gap(naming, bottom=18)
    naming.set_visibility(unreal.SlateVisibility.COLLAPSED)
    caption = widget(bp, unreal.TextBlock, "NameTitle", naming.get_name())
    text_style(caption, "NAME THIS LOOK", 17, ACCENT, "Bold")
    gap(caption, bottom=10)
    gap(armory_field(bp, "NameBox", naming.get_name(), "LOOK NAME", events, size=22), bottom=10)
    armory_row(bp, "NameActions", naming.get_name(), (("NameOk", "SAVE"), ("NameCancel", "CANCEL")), events)

    # Of the first line, Lua shows the one that fits: an owned piece is
    # equipped, a locked one leads to where it is earned or bought, a look
    # is applied.
    armory_row(bp, "MainActions", "DetailsStack",
               (("Equip", "EQUIP"), ("GetItem", "HOW TO GET IT"), ("ApplyLook", "APPLY LOOK")), events,
               size=25, padding=(24, 14, 24, 14), hidden=("GetItem", "ApplyLook"))
    armory_row(bp, "LookActions", "DetailsStack",
               (("SaveLook", "SAVE LOOK"), ("ShareLook", "SHARE"), ("DeleteLook", "DELETE")), events,
               hidden=("DeleteLook",))


def armory_custom(bp, parent, events):
    """A color of the player's own, under the swatches while it is chosen: a
    line each for hue, saturation and brightness, `<Key>Down`, the slider
    `<Key>Bar` (0..1, Lua reads it on `<Key>Bar:changed`) and `<Key>Up`, whose
    buttons are what a controller presses; and the color itself, `HexBox`."""
    stack = widget(bp, unreal.VerticalBox, "CustomPanel", parent)
    stack.set_visibility(unreal.SlateVisibility.COLLAPSED)
    for key, label in (("Hue", "HUE"), ("Sat", "SATURATION"), ("Light", "BRIGHTNESS")):
        line = widget(bp, unreal.HorizontalBox, f"{key}Row", stack.get_name())
        gap(line, bottom=4)
        words = sized(bp, f"{key}NameSize", line.get_name(), width=140)
        middle(words)
        text_style(widget(bp, unreal.TextBlock, f"{key}Name", words.get_name()), label, 16, (0.64, 0.78, 0.87, 1.0))
        armory_button(bp, f"{key}Down", "-", line.get_name(), events, size=20, padding=(18, 4, 18, 4), chrome=False)
        bar = widget(bp, unreal.Slider, f"{key}Bar", line.get_name())
        mixer_slider(bar)
        fill(bar, 1)
        middle(bar)
        bar.get_editor_property("slot").set_padding(unreal.Margin(14, 0, 14, 0))
        events.append((f"{key}Bar", "OnValueChanged", f"{key}Bar:changed"))
        armory_button(bp, f"{key}Up", "+", line.get_name(), events, size=20, padding=(18, 4, 18, 4), chrome=False)
    line = widget(bp, unreal.HorizontalBox, "HexRow", stack.get_name())
    words = sized(bp, "HexNameSize", line.get_name(), width=140)
    middle(words)
    text_style(widget(bp, unreal.TextBlock, "HexName", words.get_name()), "COLOR CODE", 16, (0.64, 0.78, 0.87, 1.0))
    fill(armory_field(bp, "HexBox", line.get_name(), "#RRGGBB", events, size=18), 1)


def armory_row(bp, name, parent, buttons, events, size=20, padding=(16, 12, 16, 12), hidden=()):
    """Menu buttons that share a line's width, whichever of them are shown;
    `hidden` start collapsed."""
    row = widget(bp, unreal.HorizontalBox, name, parent)
    for key, label in buttons:
        button = armory_button(bp, key, label, row.get_name(), events, size=size, padding=padding)
        fill(button, 1)
        if key in hidden:
            button.set_visibility(unreal.SlateVisibility.COLLAPSED)


def armory_grab(bp, events):
    """What the mouse holds over the figure, under every panel: `Zoom`, a
    scroll box without a bar whose offset is the wheel's place (its start is
    all the way in, its end all the way out), and in it `Grab`, an unseen
    button for the drag, which keeps the mouse until it is let go."""
    zoom = widget(bp, unreal.ScrollBox, "Zoom", "Root")
    stretch(zoom)
    zoom.set_scroll_bar_visibility(unreal.SlateVisibility.COLLAPSED)
    zoom.set_allow_overscroll(False)
    zoom.set_animate_wheel_scrolling(False)
    zoom.set_editor_property("allow_right_click_drag_scrolling", False)
    size = sized(bp, "ZoomSize", "Zoom", height=1440 + ARMORY_ZOOM)
    grab = widget(bp, unreal.Button, "Grab", size.get_name())
    flat_style(grab, *(((0.0, 0.0, 0.0, 0.0),) * 3))
    grab.set_editor_property("is_focusable", False)
    events += [("Zoom", "OnUserScrolled", "Zoom:changed"),
               ("Grab", "OnPressed", "TurnGrab"), ("Grab", "OnReleased", "TurnDrop")]


def armory_modal(bp, name, title, width, cancel, events):
    """A card over the whole screen: `<name>` holds the card and the shade
    behind it, so showing or hiding that one widget is enough. Clicking the
    shade sends `cancel`. Returns the card's stack."""
    layer = widget(bp, unreal.Overlay, name, "Root")
    stretch(layer)
    layer.get_editor_property("slot").set_z_order(20)
    layer.set_visibility(unreal.SlateVisibility.COLLAPSED)
    backdrop = widget(bp, unreal.Button, f"{name}Backdrop", name)
    flat_style(backdrop, *(((0.0, 0.005, 0.014, 0.74),) * 3))
    over(backdrop, "FILL", "FILL")
    events.append((f"{name}Backdrop", "OnClicked", cancel))
    frame = widget(bp, unreal.Overlay, f"{name}Frame", name)
    over(frame, "CENTER", "CENTER")
    # The glass lets the text behind it show through its own: a solid ground
    # under it, as far in from the edges as the glass is drawn.
    ground = widget(bp, unreal.Border, f"{name}Ground", frame.get_name())
    ground.set_editor_property("brush_color", unreal.LinearColor(0.001, 0.004, 0.008, 1.0))
    over(ground, "FILL", "FILL", (8, 8, 8, 8))
    card = panel(bp, f"{name}Card", frame.get_name(), alpha=1.0, padding=(44, 36, 44, 36), modal=True)
    over(card, "FILL", "FILL")
    sized(bp, f"{name}Size", card.get_name(), width=width)
    stack = widget(bp, unreal.VerticalBox, f"{name}Stack", f"{name}Size")
    kicker = widget(bp, unreal.TextBlock, f"{name}Title", stack.get_name())
    text_style(kicker, title, 18, ACCENT, "Bold")
    gap(kicker, bottom=18)
    return stack


def armory_share(bp, icons, events):
    """What will be public, before it is: the picture, the name, and who can
    find it."""
    stack = armory_modal(bp, "SharePanel", "SHARE THIS LOOK ON THE HUB", 1400, "ShareCancel", events)
    body = widget(bp, unreal.HorizontalBox, "ShareBody", stack.get_name())
    frame = widget(bp, unreal.Border, "ShareImageFrame", body.get_name())
    frame.set_editor_property("brush_color", unreal.LinearColor(0.0, 0.0, 0.0, 1.0))
    frame.set_editor_property("padding", unreal.Margin(0))
    frame.get_editor_property("slot").set_vertical_alignment(unreal.VerticalAlignment.V_ALIGN_TOP)
    armory_image(bp, "ShareImage", frame.get_name(), icons.get("Clear"), *ARMORY_SHARE)
    words = widget(bp, unreal.VerticalBox, "ShareWords", body.get_name())
    words.get_editor_property("slot").set_padding(unreal.Margin(40, 0, 0, 0))
    fill(words, 1)
    for key, label, top in (("ShareNameTitle", "NAME", 0), ("ShareWhoTitle", "WHO CAN FIND IT", 26)):
        caption = widget(bp, unreal.TextBlock, key, words.get_name())
        text_style(caption, label, 17, ACCENT, "Bold")
        gap(caption, top=top, bottom=10)
        if key == "ShareNameTitle":
            armory_field(bp, "ShareName", words.get_name(), "LOOK NAME", events, size=24)
    who = widget(bp, unreal.HorizontalBox, "ShareWho", words.get_name())
    for i, (key, label) in enumerate((("SharePublic", "EVERYONE"), ("ShareUnlisted", "ONLY WITH THE LINK"))):
        choice = armory_button(bp, key, label, who.get_name(), events, size=18, padding=(12, 13, 12, 13),
                               chrome=False, mark=True)
        fill(choice, 1)
        choice.get_editor_property("slot").set_padding(unreal.Margin(8 if i else 0, 0, 0, 0))
    text = widget(bp, unreal.TextBlock, "ShareText", words.get_name())
    text_style(text, "", 19, (0.64, 0.78, 0.87, 1.0))
    wrapped(text)
    gap(text, top=24)
    gap(rule(bp, "ShareRule", stack.get_name()), top=28, bottom=18)
    foot = widget(bp, unreal.HorizontalBox, "ShareFoot", stack.get_name())
    state = widget(bp, unreal.TextBlock, "ShareState", foot.get_name())
    text_style(state, "", 19, GREY)
    any_words(state)
    fill(state, 1)
    middle(state)
    for key, label in (("SharePost", "SHARE"), ("ShareCancel", "CANCEL")):
        button = armory_button(bp, key, label, foot.get_name(), events, size=24, padding=(48, 14, 48, 14))
        button.get_editor_property("slot").set_padding(unreal.Margin(12, 0, 0, 0))


def build_armory(icons):
    """The Armory (docs/armory.md; the widgets are listed in
    docs/custom_ui.md). `Stage` is the picture behind everything: Lua gives
    it the render target the Spartan is drawn into. A button's event is its
    own name; `btn_hover:<name>` and `btn_unhover:<name>` come before and
    after; a text box sends `<name>:changed` and `<name>:committed`."""
    name = "WBP_MJOLNIRArmory"
    bp = fresh_widget(name, unreal.CommonActivatableWidget)
    screen_canvas(bp)
    # Past the design's edges on a wider or taller screen: the color the
    # picture's own ground has.
    behind = widget(bp, unreal.Border, "StageBack", "Viewport")
    behind.set_editor_property("brush_color", unreal.LinearColor(0.0, 0.0, 0.0, 1.0))
    stretch(behind)
    behind.get_editor_property("slot").set_z_order(-1)
    stage = widget(bp, unreal.Image, "Stage", "Root")
    stage.set_brush_from_texture(icons.get("Clear"), False)
    stage.set_visibility(unreal.SlateVisibility.HIT_TEST_INVISIBLE)
    stretch(stage)
    events = []
    armory_grab(bp, events)
    screen_header(bp, "ARMORY", "YOUR SPARTAN", shade=False, line=ARMORY_LIST)
    armory_list(bp, icons, events)
    armory_details(bp, events)
    # The status line keeps to the list's width, off the figure's feet, and
    # above the key bar.
    hints = (("ENTER", "SELECT"), ("ESC", "BACK")) + (("", ""),) * (ARMORY_HINTS - 2)
    text_style(footer(bp, hints=hints, width=ARMORY_LIST, height=98), "", 20, GREY)
    armory_share(bp, icons, events)
    stack = armory_modal(bp, "ConfirmPanel", "ARE YOU SURE?", 760, "ConfirmNo", events)
    question = widget(bp, unreal.TextBlock, "ConfirmText", stack.get_name())
    text_style(question, "", 26, WHITE)
    any_words(question)
    gap(question, bottom=30)
    armory_row(bp, "ConfirmActions", stack.get_name(), (("ConfirmYes", "YES"), ("ConfirmNo", "NO")), events, size=24,
               padding=(34, 14, 34, 14))

    if not ui.compile_widget(bp):
        fail(f"{name} does not compile (widget tree)")
    if not ui.add_string_function(bp, "MJ_Event", "Name", ""):
        fail("MJ_Event")
    bind_events(bp, events)
    finish_screen(bp, name)


# The victory podium (docs/multiplayer_postgame.md): what stands over the
# picture of the match's best three after a match, before the lobby. The stage
# and the figures are in the world behind it; MJOLNIRHud (Scripts/podium.lua)
# sets the words, the pictures and the colours, and hides what a match does not
# need.
#
# Every number is in the design's units, 2560 x 1440, and a rectangle is
# (left, top, width, height). The camera keeps the figures' height on a wider
# screen, as the design does, so the plates stay under them. The pictures come
# from tools/ue/draw_podium_art.py, which draws them for these rectangles.
#
# The parts Lua may hide, move or fade as one, in the order they are drawn: the
# footer's soft shade lies under the plates.
PODIUM_AREAS = {
    "Brand": (0, 56, 820, 272),
    "Footer": (60, 1280, 1160, 144),
    "Header": (640, 23, 1280, 300),
    # 1st in the middle, 2nd at its left, 3rd at its right.
    "Plate2": (387, 1188, 480, 124),
    "Plate3": (1693, 1188, 480, 124),
    "Plate1": (1040, 1188, 480, 124),
}
PODIUM_INK = (0.0, 0.004, 0.012)        # what the soft shades are made of
PODIUM_BLUE = (0.05, 0.24, 0.92, 1.0)   # a plate's picture for the blue team
PODIUM_SKY = (0.13, 0.52, 1.0, 1.0)     # its frame, chip and underline: deep, the art adds the white
PODIUM_LIGHT = (0.42, 0.74, 1.0, 1.0)   # words and bars of the podium's own, over the dark
PODIUM_TAN = (0.66, 0.53, 0.30, 1.0)    # the brand's second line, quieter than the gold
PODIUM_PALE = (0.70, 0.80, 0.88, 1.0)   # words beside others that matter more
PODIUM_PLACES = (("1ST", (1.0, 0.74, 0.29, 1.0)), ("2ND", (0.84, 0.66, 0.36, 1.0)), ("3RD", (0.78, 0.50, 0.24, 1.0)))
# name, its area, its texture, the design's rectangle, a tint.
PODIUM_PICTURES = (
    ("BrandPanel", "Brand", "BrandPanel", (0, 62, 1024, 256), None),
    # In its place on a screen wider than 16:9, where the game cuts every widget
    # at the design's edge.
    ("BrandPanelWide", "Brand", "BrandWide", (0, 62, 1024, 256), None),
    ("BrandLogo", "Brand", "Emblem", (64, 67, 256, 256), None),
    ("FooterShade", "Footer", "Shade", (20, 1284, 1160, 136), PODIUM_INK + (0.66,)),
    ("HeaderShade", "Header", "Shade", (700, 23, 1160, 300), PODIUM_INK + (0.62,)),
    ("TitleFrame", "Header", "Frame", (768, 45, 1024, 256), PODIUM_SKY),
    ("TitleFrameHot", "Header", "FrameHot", (768, 45, 1024, 256), None),
)
# The same in each plate, measured from the plate's own corner.
PODIUM_PLATE_PICTURES = (
    ("PlaceShade", "Shade", (-46, -14, 200, 76), PODIUM_INK + (0.60,)),
    ("PlateBase", "PlateBase", (-16, 20, 512, 128), None),
    ("PlateArt", "PlateArt", (0, 44, 480, 68), PODIUM_BLUE),
    ("Avatar", "Avatar", (2, 46, 64, 64), None),
    ("Line", "Line", (-16, 102, 512, 32), PODIUM_SKY),
    ("LineHot", "LineHot", (-16, 102, 512, 32), None),
)
# name, its area, the rectangle it may fill, the side it keeps to, size, colour,
# face, text. A text longer than its rectangle is drawn smaller until it fits.
PODIUM_WORDS = (
    ("BrandTitle", "Brand", (330, 139, 384, 58), "LEFT", 33, GOLD, "Bold", "MJOLNIR CORE"),
    ("BrandSub", "Brand", (330, 189, 368, 30), "LEFT", 15.5, PODIUM_TAN, "Regular", "MULTIPLAYER // POST-GAME SUMMARY"),
    ("BrandKind", "Brand", (330, 237, 240, 30), "LEFT", 15.5, WHITE, "Regular", ""),
    ("Over", "Header", (880, 79, 800, 42), "CENTER", 22, WHITE, "Regular", ""),
    ("Title", "Header", (926, 122, 708, 104), "CENTER", 53, (0.94, 0.98, 1.0, 1.0), "Bold", ""),
)
# Slate then rounds every letter to whole pixels, which can make such a line up
# to a tenth wider again: on a plate the rectangles leave room for that.
PODIUM_PLATE_WORDS = (
    ("Place", (2, 0, 240, 47), "LEFT", 24.5, GOLD, "Bold", ""),
    ("Tag", (84, 48, 360, 34), "LEFT", 18.5, PODIUM_PALE, "Regular", ""),
    ("Name", (84, 73, 360, 40), "LEFT", 22, WHITE, "Bold", ""),
)
PODIUM_SUB = (840, 229, 880, 42)     # the mode line and the chip, one centred row that shrinks to fit
PODIUM_CHIP = (16, 4, 16, 4)         # the chip's padding round its words
PODIUM_FOOT = (156, 1352)            # the footer's row: its left end, and its middle
PODIUM_KEY = 46                      # the round key hint's side; a longer key makes it a pill
PODIUM_BOX = 41                      # the height of the footer's outlined boxes
PODIUM_BAR = (132, 8)                # the countdown's bar


def set_rect(w, rect, area=(0, 0)):
    """A canvas child at a fixed place and size, given in the design's units."""
    slot = w.get_editor_property("slot")
    slot.set_auto_size(False)
    slot.set_position(unreal.Vector2D(rect[0] - area[0], rect[1] - area[1]))
    slot.set_size(unreal.Vector2D(rect[2], rect[3]))


def podium_picture(bp, name, parent, tex, rect, tint, area=(0, 0)):
    image = widget(bp, unreal.Image, name, parent)
    image.set_brush_from_texture(tex, False)
    if tint:
        image.set_color_and_opacity(unreal.LinearColor(*tint))
    set_rect(image, rect, area)
    return image


def soft_shadow(block):
    """A drop shadow in proportion to small print, and quiet enough for the
    title, which stands in its own light."""
    block.set_shadow_offset(unreal.Vector2D(1.6, 1.6))
    block.set_shadow_color_and_opacity(unreal.LinearColor(0.0, 0.0, 0.0, 0.65))


def podium_words(bp, name, parent, rect, side, size, color, face, text, area=(0, 0)):
    """A line of text in a box of its own (`<name>Fit`), which draws a text too
    long for it smaller: nothing a player is called is cut. The box is taller
    than a line, so that its height never shrinks one."""
    fit = widget(bp, unreal.ScaleBox, f"{name}Fit", parent)
    fit.set_stretch(unreal.Stretch.SCALE_TO_FIT)
    fit.set_stretch_direction(unreal.StretchDirection.DOWN_ONLY)
    set_rect(fit, rect, area)
    block = widget(bp, unreal.TextBlock, name, fit.get_name())
    text_style(block, text, size, color, face)
    soft_shadow(block)
    overlay_slot(block, getattr(unreal.HorizontalAlignment, f"H_ALIGN_{side}"), unreal.VerticalAlignment.V_ALIGN_CENTER)
    return block


def podium_box(bp, name, parent, radius, fill_color, line, width, padding=(0, 0, 0, 0)):
    """A dark box with a thin outline. The outline takes the box's own opacity:
    by default it keeps its own, and would stay behind when the footer fades."""
    box = rounded(widget(bp, unreal.Border, name, parent), radius, fill_color, padding)
    brush = box.get_editor_property("background")
    outline = brush.get_editor_property("outline_settings")
    outline.set_editor_property("width", width)
    outline.set_editor_property("color", unreal.SlateColor(unreal.LinearColor(*line)))
    outline.set_editor_property("use_brush_transparency", True)
    brush.set_editor_property("outline_settings", outline)
    box.set_editor_property("background", brush)
    return box


def podium_row_text(bp, name, parent, text, size, color, face="Regular", left=0):
    """A line of the footer or the mode line: as wide as its text, centred."""
    block = widget(bp, unreal.TextBlock, name, parent)
    text_style(block, text, size, color, face)
    soft_shadow(block)
    middle(block)
    block.get_editor_property("slot").set_padding(unreal.Margin(left, 0, 0, 0))
    return block


def podium_key(bp, name, parent, key, side):
    """A key hint drawn as the controller's round buttons are: a ring `side`
    across, wider for a key with a longer name. `<name>` is the key's text."""
    size = widget(bp, unreal.SizeBox, f"{name}Size", parent)
    size.set_height_override(side)
    size.set_min_desired_width(side)
    middle(size)
    ring = podium_box(bp, f"{name}Ring", size.get_name(), side / 2, (0.004, 0.010, 0.018, 0.88), (0.80, 0.90, 0.97, 1.0),
                      side * 0.055, padding=(side * 0.26, 0, side * 0.26, 0))
    block = widget(bp, unreal.TextBlock, name, ring.get_name())
    text_style(block, key, round(side * 0.40, 1), WHITE, "Bold")
    overlay_slot(block, unreal.HorizontalAlignment.H_ALIGN_CENTER, unreal.VerticalAlignment.V_ALIGN_CENTER)
    return size


def podium_bar(bp, name, parent, width, height):
    """The countdown's bar. Its style is set whole: the engine's own points at
    textures the game does not have."""
    size = sized(bp, f"{name}Size", parent, width=width, height=height)
    middle(size)
    bar = widget(bp, unreal.ProgressBar, name, size.get_name())
    style = bar.get_editor_property("widget_style")
    for part, tint in (("background_image", (0.70, 0.86, 1.0, 0.20)), ("fill_image", (1.0, 1.0, 1.0, 1.0)),
                       ("marquee_image", (0.0, 0.0, 0.0, 0.0))):
        style.set_editor_property(part, image_brush(None, tint))
    bar.set_editor_property("widget_style", style)
    bar.set_editor_property("border_padding", unreal.Vector2D(0.0, 0.0))
    bar.set_fill_color_and_opacity(unreal.LinearColor(*PODIUM_LIGHT))
    bar.set_percent(1.0)
    return size


def build_podium(art):
    """The overlay of the victory podium (`WBP_MJOLNIRPodium`). Layout only,
    like the HUD's: MJOLNIRHud (Scripts/podium.lua) fills it. Frame, chip, line
    and plate pictures are white, for the winner's or the player's colour."""
    name = "WBP_MJOLNIRPodium"
    bp = fresh_widget(name)
    hud_root(bp)

    for area, rect in PODIUM_AREAS.items():
        set_rect(widget(bp, unreal.CanvasPanel, area, "Root"), rect)
    pictures = {part: podium_picture(bp, part, area, art[tex], rect, tint, PODIUM_AREAS[area])
                for part, area, tex, rect, tint in PODIUM_PICTURES}
    pictures["BrandPanelWide"].set_visibility(unreal.SlateVisibility.COLLAPSED)
    for part, area, rect, *look in PODIUM_WORDS:
        podium_words(bp, part, area, rect, *look, area=PODIUM_AREAS[area])
    # A TextBlock is one flat colour: this darkens the feet of the title's letters.
    podium_picture(bp, "BrandInk", "Brand", art["BrandInk"], (318, 150, 392, 40), None, PODIUM_AREAS["Brand"])

    # The mode line and the chip share a row, centred with or without the chip.
    fit = widget(bp, unreal.ScaleBox, "SubFit", "Header")
    fit.set_stretch(unreal.Stretch.SCALE_TO_FIT)
    fit.set_stretch_direction(unreal.StretchDirection.DOWN_ONLY)
    set_rect(fit, PODIUM_SUB, PODIUM_AREAS["Header"])
    row = widget(bp, unreal.HorizontalBox, "SubRow", "SubFit")
    overlay_slot(row, unreal.HorizontalAlignment.H_ALIGN_CENTER, unreal.VerticalAlignment.V_ALIGN_CENTER)
    podium_row_text(bp, "Sub", "SubRow", "", 17, WHITE)
    chip = widget(bp, unreal.Overlay, "Chip", "SubRow")
    chip.get_editor_property("slot").set_padding(unreal.Margin(16, 0, 0, 0))
    middle(chip)
    back = widget(bp, unreal.Image, "ChipBack", "Chip")
    back.set_editor_property("brush", box_brush(art["Chip"], (0.125, 0.25, 0.125, 0.25)))
    back.set_color_and_opacity(unreal.LinearColor(*PODIUM_SKY))
    over(back, "FILL", "FILL")
    words = widget(bp, unreal.TextBlock, "ChipText", "Chip")
    text_style(words, "", 16, PODIUM_LIGHT)
    soft_shadow(words)
    over(words, "CENTER", "CENTER", PODIUM_CHIP)

    for i, (place_text, ink) in enumerate(PODIUM_PLACES, 1):
        for part, tex, rect, tint in PODIUM_PLATE_PICTURES:
            podium_picture(bp, f"{part}{i}", f"Plate{i}", art[tex], rect, tint)
        for part, rect, side, size, color, face, text in PODIUM_PLATE_WORDS:
            if part == "Place":
                text, color = place_text, ink
            podium_words(bp, f"{part}{i}", f"Plate{i}", rect, side, size, color, face, text)

    # The footer: the skip and its votes, the countdown, the scoreboard's key.
    foot = widget(bp, unreal.HorizontalBox, "FooterRow", "Footer")
    left, top = PODIUM_AREAS["Footer"][:2]
    place(foot, (0.0, 0.0), (0.0, 0.5), (PODIUM_FOOT[0] - left, PODIUM_FOOT[1] - top))
    middle(widget(bp, unreal.HorizontalBox, "Skip", "FooterRow"))
    podium_key(bp, "SkipKey", "Skip", "A", PODIUM_KEY)
    podium_row_text(bp, "SkipText", "Skip", "CONTINUE", 18.5, WHITE, left=18)
    podium_row_text(bp, "Votes", "FooterRow", "", 18.5, PODIUM_LIGHT, "Bold", left=18)
    line = (0.52, 0.72, 0.86, 1.0)
    for box, inner in (("CountBox", (16, 0, 18, 0)), ("Scores", (12, 0, 18, 0))):
        size = sized(bp, f"{box}Size", "FooterRow", height=PODIUM_BOX)
        middle(size)
        size.get_editor_property("slot").set_padding(unreal.Margin(28 if box == "CountBox" else 14, 0, 0, 0))
        podium_box(bp, box, size.get_name(), 2, (0.006, 0.016, 0.028, 0.62), line, 1.5, inner)
        row = widget(bp, unreal.HorizontalBox, f"{box}Row", box)
        overlay_slot(row, unreal.HorizontalAlignment.H_ALIGN_LEFT, unreal.VerticalAlignment.V_ALIGN_CENTER)
    podium_row_text(bp, "Count", "CountBoxRow", "", 20, WHITE, "Bold")
    podium_bar(bp, "CountBar", "CountBoxRow", *PODIUM_BAR).get_editor_property("slot").set_padding(unreal.Margin(14, 0, 0, 0))
    podium_key(bp, "ScoresKey", "ScoresRow", "TAB", 29)
    podium_row_text(bp, "ScoresText", "ScoresRow", "SCOREBOARD", 17.5, WHITE, left=12)

    # Over everything, for the cut to the stage and away: Lua drives its
    # render opacity.
    fade = widget(bp, unreal.Image, "Fade", "Viewport")
    fade.set_color_and_opacity(unreal.LinearColor(0.0, 0.0, 0.0, 1.0))
    stretch(fade)
    fade.get_editor_property("slot").set_z_order(10)
    fade.set_render_opacity(0.0)
    finish(bp, name)


def build_label():
    full = f"{ROOT}/PAL_MJOLNIR_UI"
    if eal.does_asset_exist(full):
        eal.delete_asset(full)
    label = assets.create_asset("PAL_MJOLNIR_UI", ROOT, unreal.PrimaryAssetLabel, unreal.DataAssetFactory())
    rules = label.get_editor_property("rules")
    rules.set_editor_property("chunk_id", CHUNK)
    rules.set_editor_property("apply_recursively", True)
    rules.set_editor_property("cook_rule", unreal.PrimaryAssetCookRule.ALWAYS_COOK)
    label.set_editor_property("rules", rules)
    # Chunk 958 independently ships the PWR overview in the same UI namespace.
    # Keep the existing shared widgets, art and subdirectories exclusive to 984.
    excluded = {full, f"{ROOT}/WBP_MJOLNIRTacticalMap", f"{ROOT}/WBP_MJOLNIRWarfareZones"}
    owned = [eal.load_asset(path) for path in eal.list_assets(ROOT, recursive=True, include_folder=False)
             if path.split(".")[0] not in excluded]
    label.set_editor_property("label_assets_in_my_directory", False)
    label.set_editor_property("explicit_assets", owned)
    eal.save_loaded_asset(label)


BRAND.update(import_hud_icons("Brand", f"{ROOT}/Brand", "T_MJBrand_", mips=True))
CHROME.update(import_hud_icons("UIChrome", f"{ROOT}/Chrome", "T_MJChrome_", mips=False))
build_hello()
HUD_ICONS = import_hud_icons()
build_kill_feed(HUD_ICONS)
build_scoreboard()
build_lobby()
build_map_select()
build_game_type_select(import_hud_icons("GameTypeIcons", f"{ROOT}/ModeIcons", "T_MJMode_"))
build_find_games()
build_post_game(HUD_ICONS)
build_map_download()
build_game_settings()
build_chat()
build_sound_mixer()
build_theater_hud()
build_theater_browser()
build_armory(armory_icons())
build_podium(import_hud_icons("Podium", f"{ROOT}/PodiumUI", "T_MJPodiumUI_", mips=True))
build_label()
build_forge_hud(import_hud_icons("ForgeIcons", FORGE_ICON_ROOT, "T_MJForge_"))
build_forge_label()
unreal.log("MJOLNIR UI built")
