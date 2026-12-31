# Custom UI: our own Widget Blueprints in the game

MJOLNIR's screens (the lobby, map select, FIND GAMES, game settings,
post-game, map download and Armory screens, and the HUD's chat, kill feed,
scoreboard and podium) are real Widget Blueprints, cooked in our Unreal project and
loaded by the game from a container of ours
(`unreal/MJOLNIRMaterials/Scripts/build_mjolnir_ui.py`). They don't have to
be buttons injected into the shipped screens; `mods/MJOLNIRLobby` falls back
to those only when our UI container is missing.

Proven 2026-10-01 with `WBP_MJOLNIRHello`:

1. The game loaded the cooked class from `pakchunk984-MJOLNIRUI-Windows`.
2. Lua created it, added it to the viewport and called its Blueprint function
   `SetMessage`.
3. A real mouse click on its button ran the widget's own `OnClicked` graph,
   which called `MJ_Event("hello_clicked")`.
4. A Lua `RegisterHook` on `MJ_Event` received the call.

No native delegate binding was needed for any of it.

## Why widgets cook when meshes and components don't

The game runs 343's fork of UE 5.5.4. Our project (`unreal/MJOLNIRMaterials`)
is stock UE 5.5. Cooked packages store properties unversioned, by position,
so a class whose property layout differs in the fork reads garbage. That is
why a stock cook of scene components, static meshes or materials is misread
([ue_mesh_write.md](ue_mesh_write.md), [re/fork_renderer.md](re/fork_renderer.md)).
`tools/ue/cook.ps1` now re-encodes each staged container's materials and
static meshes (`-Classes` names others) in the game's layout by property name
(`mjolnir ue retarget --rewrite`, `crates/ue-asset/src/retarget.rs`).
The widget classes listed as identical below need none of it.

Comparing the fork's layouts (`defs/ue/Meteorite-2607-CU3.usmap`) with stock
headers, 2026-10-01:

- **Identical to stock:**
  - `Widget`, `UserWidget`, `WidgetTree`, `WidgetAnimation`, `WidgetBlueprintGeneratedClass`
  - `TextBlock`, `Button`, `EditableText`, `EditableTextBox`, `Image`, `Border`
  - `ScrollBox`, `ListView`, the box slots, `CanvasPanelSlot`
  - `CommonActivatableWidget`, `CommonUserWidget`
- **Different, so never cook them:**
  - `CommonButtonBase` (adds `bSetIsSelectedWhenClicked`)
  - `CommonTextBlock` (adds `TextScalingCategory`)
  - `SceneComponent` and `PrimitiveComponent`, so no components in a widget

Re-checked 2026-10-17 against `defs/ue/UE-5.5-stock.usmap`, also identical:
`Overlay`/`OverlaySlot`, `SizeBox`/`SizeBoxSlot`, `ScaleBox`, `Spacer`,
`SlateBrush` with `SlateBrushOutlineSettings` (so rounded-box brushes cook),
`SlateFontInfo`, `WidgetTransform`, `Texture`/`Texture2D` (so our own UI
textures cook; the kill feed's glyphs are in chunk 984).

Re-check after a game update: re-dump the `.usmap` with UE4SS and compare
again.

## The game's assets from Lua

Our widgets can use the game's own pictures and fonts at runtime, without
copying them:

- A texture or material: `KismetSystemLibrary:LoadAsset_Blocking` on
  `Conv_SoftObjPathToSoftObjRef(MakeSoftObjectPath(path))`, then
  `Image:SetBrushFromTexture` or `SetBrushFromMaterial`. The HUD's weapon
  silhouettes are channel-packed masks, drawn through the game's own icon
  material: `SetBrushFromMaterial(MI_HUDCradleIcon_FragGrenade)`,
  `GetDynamicMaterial()`, `SetTextureParameterValue("InputTexture", tex)`.
  The image's colour multiplies the material's cyan; it cannot recolour it.
- A font: `/Game/Fonts/Font_Oxanium` (the menus' face) and
  `Font_NormativePro`, through `TextBlock:SetFont({ FontObject = font,
  TypefaceFontName = FName("Bold"), Size = block.Font.Size, ... })`.
  Oxanium has Light ... ExtraBold; Normative Pro Light, Regular, Medium,
  Bold and their italics.
- Keep what you find. `StaticFindObject` by path costs ~2 ms in UE4SS (19 ms
  the first call), so a lookup per use adds up: the kill feed's first build
  did half a dozen per line and held the game thread 50-80 ms on every kill
  (two PCs, 2026-10-17). Keep the handle, check it with `IsValid()` before
  each use (an object no engine object holds may be collected), and find it
  again only when that fails.

## Building a widget

The UI Builder plugin (`Plugins/MjolnirUIBuilder`, editor only) does what
Python can't:

- `create_widget_blueprint`
- `add_widget`: a tree widget made a variable, returned so Python can set its
  properties and slot.
- `add_string_function`: a function taking one String. It is empty (an event
  for Lua to hook) or sets a text block.
- `bind_event_to_function`: a widget's delegate, such as a Button's
  `OnClicked`, calls a function with a fixed argument.
- `compile_widget`

The graphs it places use only engine functions (`Conv_StringToText`,
`TextBlock.SetText`), so the cooked widget never references the plugin.

```powershell
# once, and after changing the plugin (a short -Package path: the default
# scratch path is past MAX_PATH)
& "C:\Program Files\Epic Games\UE_5.5\Engine\Build\BatchFiles\RunUAT.bat" BuildPlugin `
    -Plugin="$PWD\unreal\MJOLNIRMaterials\Plugins\MjolnirUIBuilder\MjolnirUIBuilder.uplugin" `
    -Package="C:\mjb\MjolnirUIBuilderBuild" -TargetPlatforms=Win64 -Rocket
Copy-Item C:\mjb\MjolnirUIBuilderBuild\Binaries unreal\MJOLNIRMaterials\Plugins\MjolnirUIBuilder -Recurse -Force

powershell -File tools/ue/editor_cmd.ps1 -Script Scripts/build_podium_stage.py   # once, and after a change to it
powershell -File tools/ue/editor_cmd.ps1 -Script Scripts/build_mjolnir_ui.py
powershell -File tools/ue/cook.ps1     # also writes pakchunk984-Windows
```

Every Unreal Engine on a PC shares one cache server (Zen), and an engine of
another version restarts it. When another one is at work, first set
`$env:MJ_DDC = "InstalledNoZenLocalFallback"`: these commands then leave the
server alone.

`PAL_MJOLNIR_UI` puts `/Game/MJOLNIR/UI` in chunk 984. The CE runtime pack
carries the staged `pakchunk984-Windows` as `pakchunk984-MJOLNIRUI-Windows`.
To try a cook, install it with `mjolnir dev install --name MJOLNIRUI`
([chunk_numbering.md](chunk_numbering.md)): a copy put into Paks by hand loses
to the launcher's.

The MJOLNIR CORE emblem at the top right of every menu screen
(`screen_header`) is `Art/Brand/Logo.png`, made from the hub's own logo by
`python tools/ue/brand_logo.py` (cropped, centred, 256 pixels). It is
imported with mips, since 720p draws it at about a third of that. It sits
in `LogoButton`, whose click `finish_screen` binds to `MJ_Event("logo")` on
every menu screen.

The UNSC glass panel chrome (`Art/UIChrome/*.png`, generated by
`python tools/ue/draw_ui_chrome.py`, imported as `T_MJChrome_*` under
`/Game/MJOLNIR/UI/Chrome`) ships in the same chunk 984 container. At runtime
`mods/MJOLNIRLobby/Scripts/ui_polish.lua` applies the game's `Font_Oxanium`
and `Font_NormativePro` typography, plays the game's own native menu Wwise UI
sounds (`/Game/Audio/Audio_FI/UI/Menu/UI_*` `HaloAudioUISound` assets via
`HaloUISoundBase:Play`, following the player's UI volume slider) for hover,
click, confirm, back/Escape, steppers, tabs and votes, and drives time-based
micro-motion (screen entrance sweeps, button label glides, vote timer drain
and preview crossfades) while degrading cleanly when paired with an older
container.

The lobby service record includes a native `PlayerCardVoice` button.
Its `pcard_voice` event and the V and Y shortcuts share the
[same voice action](fireteam_voice.md#mute-someone). On older containers
the card instead shows that shortcut in its status line. The button is
separate from host controls so guests can use it too.

The Forge HUD (`WBP_MJOLNIRForge`, [forge.md](forge.md)) is built by the same
script but lives in `/Game/MJOLNIR/ForgeUI` with its own glyphs
(`Art/ForgeIcons`, `T_MJForge_*`) and its own label, `PAL_MJOLNIR_ForgeUI`,
which puts it in chunk 980. It ships as `pakchunk980-MJOLNIRFORGEUI-Windows`
beside the CE runtime's monitor fix, without touching chunk 984.

Before installing, list the container:
`find_files <StagedBuilds Paks dir> MJOLNIR/UI EngineFonts`. It must hold our
widgets, their pictures and [the podium's set](#the-podiums-set) only. The
engine assets a widget imports (Roboto) cook into chunk 0, which we don't ship,
so the import resolves to the game's own copy.

## Driving it from Lua

### Class lifetime during map travel

UE4SS build `c838a8ac` can retain a reflected-property pointer after a UI
Blueprint class is collected. A 2026-11-01 crash while loading Forge Canvas
after Crossline and the lobby failed in `FFieldClassVariant::GetFName`:
the Lua lookup key was `Watermark`, and the cached field's class pointer was
invalid. The HUD had already created a new kill-feed widget; checking that
widget with `IsValid()` does not repair stale reflection metadata.

HUD, Lobby, Forge and the Level Loader (its sound mixer) therefore run their loaded classes through
`Scripts/class_lifetime.lua` before creating a visible widget. An explicit
allowlist permits one named, inactive instance per UI class in
`/Engine/Transient`, constructed with `RF_Transient` and internal `RootSet`.
These instances retain the classes for the process lifetime without a world,
player controller or viewport. They are reused across script reloads; failed
retention delays UI creation and logs the reason. Start a fresh game process
when installing this mitigation, because it cannot repair an already stale
UE4SS cache. The four self-contained helper copies must remain identical.

The reserved `MJOLNIR_UI_ClassPin_` instances are not screens: `UI.liveWidget`
and Forge's chat lookup exclude them. Any new widget enumeration must also
exclude class defaults and pins, and require the appropriate active or
in-viewport state. `tools/tests/test_ui_class_lifetime.lua` covers class
retention, map-widget release, reload reuse, failures and discovery filtering.

UE4SS's `LoadAsset` only finds what the game's asset registry lists. Load
through a soft class path instead:

```lua
local ksl = StaticFindObject("/Script/Engine.Default__KismetSystemLibrary")
local cls = ksl:LoadClassAsset_Blocking(ksl:Conv_SoftClassPathToSoftClassRef(
    ksl:MakeSoftClassPath("/Game/MJOLNIR/UI/WBP_MJOLNIRHello.WBP_MJOLNIRHello_C")))
local wbl = StaticFindObject("/Script/UMG.Default__WidgetBlueprintLibrary")
local w = wbl:Create(pc, cls, pc)
w:AddToViewport(50)
w:SetMessage("hello")                       -- a Blueprint function, called with a Lua string
RegisterHook("/Game/MJOLNIR/UI/WBP_MJOLNIRHello.WBP_MJOLNIRHello_C:MJ_Event",
    function(self, name) print(name:get():ToString()) end)
w:SetVisibility(1)                          -- Collapsed; never RemoveFromParent (it hung the game once)
```

- Widgets are variables, so Lua reaches them by name (`w.Ok`, `w.Message`).
- `PlayerController:SetMouseLocation` places the cursor in viewport pixels
  (3840×2160 here), which is how the click was tested.
- Text input: chat's `ChatInput` is an `EditableTextBox` that Lua focuses
  (`SetKeyboardFocus`); a UE4SS `RegisterKeyBind` on ENTER reads it with
  `GetText()`, so no delegate binding is needed. UE4SS runs that callback on
  its own thread: do the work in `ExecuteInGameThread`. An actor or widget
  made on another thread is never collected, keeps its level loaded, and the
  next load of that map crashes (`tools/tests/test_key_binds.lua` checks every
  mod). Keys the box does not use
  bubble up to the game viewport, which feeds the simulation, so while the
  box is open the game is in UI-only input (`SetInputMode_UIOnlyEx`;
  `mods/MJOLNIRHud/Scripts/chat.lua`).
- A delegate with parameters binds like `OnClicked`: the map select's
  search box sends `MJ_Event("search")` from `OnTextChanged` and
  `MJ_Event("searched")` from `OnTextCommitted` (`bind_event_to_function`
  drops the parameters), and Lua reads `GetText()`. On a menu screen the
  frontend has no simulation to feed, so the box needs no input mode of its
  own; Escape still pops the screen while it has focus.

## Screens on the game's menu stack

A widget whose parent is `CommonActivatableWidget` (the project enables
CommonUI for it) can be pushed onto the game's own menu stack with
`WBP_MeteoriteUILayout_C.ContentStack:BP_AddWidget(cls)`. That gives it
everything a shipped screen has:
- the screen beneath is hidden;
- Back (Escape, the gamepad's B) pops it, with `bIsBackHandler` set on the
  class defaults (`finish_screen`);
- `DeactivateWidget()` pops it from Lua.

`WBP_MJOLNIRLobby`, `WBP_MJOLNIRMapSelect`, `WBP_MJOLNIRFindGames`,
`WBP_MJOLNIRGameSettings`, `WBP_MJOLNIRPostGame`,
`WBP_MJOLNIRMapDownload` and `WBP_MJOLNIRArmory` work this way
([multiplayer_menu.md](multiplayer_menu.md)). Their buttons use stock
`Button` styling (tinted brushes): the game's own CommonUI buttons can't be
cooked.

The main menu's MULTIPLAYER button is not one of ours: it is the shipped
`WBP_MainMenu` with a button added, rewritten into chunk 985
(`pakchunk985-MJOLNIRMENU_P`, `mjolnir ue menu-button`). MJOLNIRLobby injects
a button only when that container is missing.

The [MJOLNIR panel](mod_menu.md) lives in a separate child of the main
menu's root Overlay. Lobby creates the UMG layout and CommonUI buttons at
runtime, so adding a mod action needs no new cooked widget or menu chunk.
The panel waits for the shader progress bar to clear. Its small fixed row
pool is reused across pages and released when the main menu is replaced.

## The Armory screen

`WBP_MJOLNIRArmory` ([armory.md](armory.md)) is the one screen with a picture
of its own behind it. `Stage`, the first widget of the 2560x1440 design, is an
`Image` that Lua gives a render target; there is no `Shade` over it, and only
the two side panels darken it. The figure has the room between them, x 894 to
1766, down to the key bar at y 1374. Past the design's edges, on an ultrawide
screen, `StageBack` is black.

| Part | Widgets |
| --- | --- |
| Turn and zoom | `Zoom`, a scroll box without a bar over `Stage` and under every panel, and in it `Grab`, an unseen button |
| Tabs | `TabArmor`, `TabHelmet`, `TabWeapons`, `TabLooks`, `TabHub`; `<tab>Mark` is the gold bar under the open one |
| List | `ListTitle`, `Cell0`-`Cell23` with `CellImage<i>`, `CellName<i>`, `CellLock<i>`, `CellMark<i>` (equipped), `CellPick<i>` (the one shown on the figure); `ListEmpty`; `PagePrev`, `PageText`, `PageNext` |
| Weapons tab | `WeaponBar`: `WeaponPrev`, `WeaponName`, `WeaponNext` |
| Hub tab | `HubBar`: `SearchBox`, `SortNew`, `SortLiked` |
| Details | `ItemName`, `ItemState`, `ItemText`; `Equip`, `GetItem` or `ApplyLook`; `SaveLook`, `ShareLook`, `DeleteLook` |
| Colors | `ColorPanel`: `Swatch0`-`Swatch23` with `SwatchFill<i>` and `SwatchMark<i>`, `ColorName`. Under them `CustomPanel`, for a color of the player's own: for each of `Hue`, `Sat` and `Light` a slider `<key>Bar` between `<key>Down` and `<key>Up`, and `HexBox` |
| Naming a look | `NamePanel`: `NameBox`, `NameOk`, `NameCancel` |
| Sharing | `SharePanel`: `ShareImage`, `ShareName`, `SharePublic`, `ShareUnlisted`, `ShareText`, `ShareState`, `SharePost`, `ShareCancel` |
| Questions | `ConfirmPanel`: `ConfirmText`, `ConfirmYes`, `ConfirmNo` |
| Footer | `Status`; `Hint0`-`Hint5`, each with `HintKey<i>` and `HintAct<i>`, the last four spare |

- A button's text is `<button>Text`, and its click sends the button's own name
  to `MJ_Event`, with `btn_hover:<name>` and `btn_unhover:<name>` around it. A
  text box sends `<name>:changed` and `<name>:committed`.
- `Grab` sends `TurnGrab` and `TurnDrop`: it keeps the mouse from the press to
  the release, wherever the mouse goes. The wheel moves `Zoom`, which sends
  `Zoom:changed`; its offset is 0 all the way in and at its end all the way out.
- `SortNewMark`, `SortLikedMark`, `SharePublicMark` and `ShareUnlistedMark`
  are gold bars like the tabs'. Use them, and `CellPick<i>`, to show a choice:
  in an editor render, brightening these glass buttons with
  `SetBackgroundColor` (3, 3.5, 3.5) changed nothing.
- Both bars, `NamePanel`, `SharePanel`, `ConfirmPanel`, `ListEmpty`, `GetItem`,
  `ApplyLook` and `DeleteLook` start collapsed. The two dialogs hold their own
  shade, so one `SetVisibility` shows or hides all of it.
- `ItemText` has all the room the details panel has left, about 17 lines for a
  look's pieces, and ends in an ellipsis when there are more. A look's name can
  be 60 characters with no space, so the text blocks that show one, or a
  server's answer, break long words. `Status` holds two lines.
- An `Image` with no texture draws a white block. The pictures start with
  `T_MJArmory_Clear`, which draws nothing, so setting the brush's resource is
  all Lua has to do. `SwatchFill<i>` has no texture on purpose: its color is
  `SetColorAndOpacity`.
- A cell's picture box is 160x80, the shape of the game's own 2048x1024
  previews. `CellImage<i>Size:SetWidthOverride(142)` makes it 16:9.
- The lock, the check and `Clear` are drawn by `build_mjolnir_ui.py` itself
  (`armory_icons`) and imported under `/Game/MJOLNIR/UI/Armory`.

## The podium's overlay

`WBP_MJOLNIRPodium` ([multiplayer_postgame.md](multiplayer_postgame.md)) is
layout only. The set and the Spartans are in the world behind it, and
MJOLNIRHud's `Scripts/podium.lua` fills it, moves its parts and fades it. Its
pictures come from `python tools/ue/draw_podium_art.py` (`Art/Podium/*.png`,
imported as `T_MJPodiumUI_*`).

| Part | Widgets |
| --- | --- |
| Whole screen | `Fade`, black, over everything, for as long as the camera has the picture black. `Root` is the rest |
| Brand | `BrandLogo`, `BrandTitle`, `BrandSub`, `BrandKind` (the map), on `BrandPanel`; `BrandPanelWide` takes its place on a screen wider than 16:9 |
| Header | `Over`, `Title`, `Sub`; `Chip` with `ChipText`, collapsed when empty |
| Nameplates | `Plate1` in the middle, `Plate2` left, `Plate3` right, each with `Place<i>`, `Avatar<i>`, `Tag<i>`, `Name<i>`. Collapse the ones without a player: the others stay |
| Footer | `Skip` with `SkipKey` and `SkipText`, `Votes`; `Count` and `CountBar`; `Scores` with `ScoresKey` |

- `TitleFrame`, `ChipBack`, `PlateArt<i>` and `Line<i>` are drawn in white and
  take a color. The light on them (`TitleFrameHot`, `LineHot<i>`) is a picture
  of its own and stays white.
- The plates stand under the figures because both keep their size with the
  screen's height. A shape narrower than 16:9 shrinks both.
- **On a wider screen the game keeps every widget within 16:9**, in the middle,
  and cuts off what reaches past it, while the view behind fills the screen
  (21:9 and 32:9 windows, 2026-12-24). So the camera does the fades to black,
  `Fade` only comes in once the picture is black, and `BrandPanelWide` ends in
  a fade where `BrandPanel` would be cut.
- A text that is too long is drawn smaller, never cut. Slate then rounds each
  letter to whole pixels, which can make the line a tenth wider than its box,
  so a plate's boxes end short of its edge.
- `CountBar` is our only `ProgressBar`. Set all the brushes of its style: the
  engine's own point at textures the game does not have.

## The podium's set

The deck, the space behind it, the sun's glare and the band behind the figures
are four meshes in `/Game/MJOLNIR/UI/Podium`, in the same container.
MJOLNIRHud's `Scripts/podium_stage.lua` stands them high above the map, with
the lamps and the camera.

- `python assets/podium/make.py` makes them: the planet and the ring rendered
  in Blender, the picture of space put together from them, and the deck worked
  out as plain geometry with its shading baked in. `Scripts/build_podium_stage.py`
  brings them into Unreal with their materials. Run it before
  `build_mjolnir_ui.py`, whose label puts everything under `/Game/MJOLNIR/UI`
  into chunk 984.
- `assets/podium/preview.py` shows the stage in Blender as the game will, with
  the same material arithmetic.
- The picture of space, the glare, the band and the light on the deck's floor
  are in the materials, divided by the camera's exposure: they look as drawn
  whatever it is. Only the figures and the railings follow it.
- The meshes are cooked like everything of ours, and need the retarget: an
  Unreal mesh in the stock layout is misread by the game.
