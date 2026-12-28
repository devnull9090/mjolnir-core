import { expect, test, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const open = async (page: Page, query = "", heading = /Halo/) => {
  await page.route("https://**/*", (route) => {
    const { pathname } = new URL(route.request().url());
    if (!pathname.startsWith("/fixtures/")) return route.abort();
    const file = pathname.split("/").pop()!;
    const folder = file === "crossline-overview.webp" ? "docs-images/forge-showcase"
      : file === "valley.webp" ? "blog-images/pelican-warfare" : "blog-images/ce-maps-remastered";
    return route.fulfill({ path: resolve("../../hub/public", folder, file) });
  });
  await page.goto("/tests/fixture.html?" + query);
  await expect(page.getByRole("heading", { name: heading })).toBeVisible({ timeout: 15_000 });
};

const nav = (page: Page, name: string) => page.getByRole("navigation").getByRole("button", { name, exact: true });
const snapshot = async (page: Page, name: string) => {
  if (!process.env.LAUNCHER_PREVIEWS) return;
  await page.evaluate(async () => {
    await document.fonts.ready;
    await Promise.all([...document.images].map((img) => img.decode().catch(() => {})));
  });
  await page.mouse.move(0, 0);
  await page.screenshot({ path: resolve(process.env.LAUNCHER_PREVIEWS, name + ".png"), animations: "disabled" });
};

test.beforeEach(({page}) => {
  page.on("pageerror", e => { throw e; });
});
test("desktop layout", async ({page}) => {
  await open(page, "updates");
  await expect(page.getByText("Modded play")).toBeVisible();
  await expect(page.getByText("Pelican Warfare")).toBeVisible();
  await snapshot(page, "Home");
  for (const view of ["Theater", "Game settings", "My Mods", "Launcher settings", "Browse Hub", "Multiplayer", "Updates", "Tools"]) {
    await nav(page, view).click();
    await expect(page.locator("main h1, main h2").first()).toBeVisible();
    await snapshot(page, view);
  }
});

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
type Command = { cmd: string; args: unknown };
const calls = (page: Page, command: string) =>
  page.evaluate((cmd) => (window as Window & { calls?: Command[] }).calls?.filter((c) => c.cmd === cmd) ?? [], command);

test("launcher language follows Windows, can be pinned and returns to automatic", async ({page}) => {
  await open(page, "uiLanguage=es-MX");
  await expect(page.locator("html")).toHaveAttribute("lang", "es-419");
  await expect(page).toHaveTitle("Iniciador de MJOLNIR Core");
  await nav(page, "Ajustes del iniciador").click();
  const choice = page.locator("#launcher-language");
  await expect(choice).toHaveValue("auto");
  await choice.selectOption("en");
  await expect(page.getByLabel("Launcher language")).toHaveValue("en");
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await page.reload();
  await nav(page, "Launcher settings").click();
  await expect(choice).toHaveValue("en");
  await choice.selectOption("auto");
  await expect(page.getByLabel("Idioma del iniciador")).toHaveValue("auto");
  await expect(page.locator("html")).toHaveAttribute("lang", "es-419");
  await page.goto("/tests/fixture.html?uiLanguage=qaa-QM");
  await expect(nav(page, "Launcher settings")).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await nav(page, "Launcher settings").click();
  await choice.selectOption("es-419");
  await page.reload();
  await expect(nav(page, "Ajustes del iniciador")).toBeVisible();
  expect(await calls(page, "save_mod_settings")).toEqual([]);
});

test.describe("WebView fallback", () => {
  test.use({ locale: "es-AR" });
  test("Spanish browser fallback yields to a different Windows display language", async ({page}) => {
    await open(page);
    await expect(nav(page, "Inicio")).toBeVisible();
    await page.goto("/tests/fixture.html?uiLanguage=en-US");
    await expect(nav(page, "Home")).toBeVisible();
  });
});

test("the language of the game stays separate and uses the published Core setting", async ({page}) => {
  const manifest = JSON.parse(readFileSync(resolve("../../mods/MJOLNIRCore/mod.json"), "utf8"));
  await page.addInitScript((coreSettings) => { Object.assign(window, { coreSettings }); }, manifest.settings);
  await open(page, "uiLanguage=es");
  await nav(page, "Mis mods").click();
  await page.getByRole("button", { name: /Ajustes de mods/ }).click();
  await expect(page.getByLabel("Configurar mod")).toHaveValue("MJOLNIRCore");
  const control = page.getByLabel("Idioma del juego", { exact: true });
  await expect(control).toContainText("Usar el idioma del juego");
  await control.click();
  await page.getByRole("option", {name: "English"}).click();
  await button(page, "Guardar ajustes").click();
  await expect(page.getByText("Guardado", { exact: true })).toBeVisible();
  expect((await calls(page, "save_mod_settings"))[0].args).toMatchObject({
    modId: "MJOLNIRCore", values: { language: "en" },
  });
  await expect(page.locator("html")).toHaveAttribute("lang", "es-419");
});

test("Spanish search, install status and safety prompts retain values and require intent", async ({page}) => {
  await open(page, "uiLanguage=es-ES");
  await button(page, "Jugar con mods").click();
  await expect(button(page, "Apartar mods para el juego protegido")).toBeVisible();
  await expect(page.getByText(/Easy Anti-Cheat/).first()).toBeVisible();
  expect(await calls(page, "eac_set_aside_all_mods")).toEqual([]);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+k");
  const search = page.getByRole("combobox", {name:"Buscar"});
  await search.fill("graficos");
  await expect(page.getByRole("option", {name:/Ajustes del juego/})).toBeVisible();
  await search.fill("idioma");
  await page.keyboard.press("Enter");
  await expect(page.getByLabel("Idioma del iniciador")).toBeVisible();
  await button(page, "Instalación").click();
  const folder = page.getByPlaceholder(/Steam.*steamapps/);
  await folder.fill("D:\\Juegos\\Prueba {name} 100%\\Halo");
  await expect(page.getByText(/Se usará la carpeta principal/)).toContainText("D:\\Juegos\\Prueba {name} 100%\\Halo");
  await button(page, "🔍 Verificar instalación").click();
  await expect(page.getByText("Se encontró 1 problema")).toBeVisible();
  await expect(page.getByText(/test\.dll/)).toBeVisible();
  await button(page, "🗑 Desinstalar mods").click();
  await expect(button(page, "Sí, desinstalar")).toBeVisible();
  await button(page, "Cancelar").click();
  expect(await calls(page, "uninstall_modpack")).toEqual([]);
});

test("Spanish layouts fit the minimum, standard and wide launcher windows", async ({page}) => {
  await open(page, "uiLanguage=es-419&updates");
  for (const [width, height] of [[720, 480], [1000, 680], [1440, 900]]) {
    await page.setViewportSize({width, height});
    for (const view of ["Inicio", "Multijugador", "Repeticiones", "Mis mods", "Explorar el Hub", "Herramientas",
      "Ajustes del juego", "Actualizaciones", "Ajustes del iniciador"]) {
      const link = nav(page, view);
      await link.click();
      await expect(link).toHaveAttribute("aria-current", "page");
      await expect(page.locator("main h1, main h2").first()).toBeVisible();
      await page.evaluate(async () => { await document.fonts.ready; });
      const overflow = await page.evaluate(() => {
        const elements = document.querySelectorAll("html, .sidebar, .destination, .top-bar, main, .setting-row, .sections button");
        return [...elements].filter(el => el.clientWidth && el.scrollWidth > el.clientWidth + 1)
          .map(el => el.tagName + "." + el.className + " +" + (el.scrollWidth - el.clientWidth));
      });
      expect(overflow, view + " at " + width).toEqual([]);
      await snapshot(page, "es-" + width + "-" + view);
    }
  }
});

test("Spanish map and mode stay readable across the two-column lobby breakpoint", async ({page}) => {
  await open(page, "uiLanguage=es-419&publicLobby");
  for (const view of ["Inicio", "Multijugador"]) {
    await nav(page, view).click();
    const mode = page.getByText("Blood Gulch · Capturar la bandera", {exact: true});
    await expect(mode).toBeVisible();
    for (const width of [1023, 1024, 1152, 1366]) {
      await page.setViewportSize({ width, height: 720 });
      await mode.scrollIntoViewIfNeeded();
      const clipped = await mode.evaluate(el => [el, el.closest("article")!].some(
        node => node.scrollWidth > node.clientWidth + 1 || node.scrollHeight > node.clientHeight + 1));
      expect(clipped, view + " at " + width).toBe(false);
      await expect(button(page, "Unirse")).toBeVisible();
    }
  }
});

test("long community translations grow their own sidebar targets and stay reachable", async ({page}) => {
  await open(page, "uiLanguage=es-419&updates");
  const settings = nav(page, "Ajustes del iniciador");
  const text = settings.locator(".nav-label");
  // Simulate a future pack without shipping a third language in the fixture.
  await text.evaluate(el => { el.textContent = "Configurações da ferramenta de inicialização do aplicativo"; });
  for (const height of [480, 610, 750]) {
    await page.setViewportSize({ width: 930, height });
    await settings.scrollIntoViewIfNeeded();
    const bounds = await settings.boundingBox();
    const label = await text.boundingBox();
    expect(label!.height).toBeGreaterThan(40);
    expect(label!.y).toBeGreaterThanOrEqual(bounds!.y - 1);
    expect(label!.y + label!.height).toBeLessThanOrEqual(bounds!.y + bounds!.height + 1);
    await expect(settings).toBeInViewport({ ratio: 0.99 });
  }
  await settings.click();
  await expect(page.getByLabel("Idioma del iniciador")).toBeVisible();
});

test("Spanish setup errors keep the profile draft, switch state and recovery advice", async ({page}) => {
  await open(page, "uiLanguage=es-MX&localizedErrors");
  await nav(page, "Mis mods").click();
  const toggle = page.getByRole("switch", { name: "UE4SS", exact: true });
  await toggle.click();
  await expect(page.getByText("Cierra Halo antes de cambiar el ajuste de UE4SS.")).toBeVisible();
  await expect(toggle).toBeChecked();
  await button(page, "Nuevo perfil").click();
  const input = page.getByLabel("Nombre del perfil", {exact: true});
  const draft = "Pruebas de Ñandú en español";
  await input.fill(draft);
  await input.press("Enter");
  await expect(page.getByText("Ya existe un perfil con ese nombre.")).toBeVisible();
  await expect(input).toHaveValue(draft);
  await nav(page, "Ajustes del iniciador").click();
  await button(page, "Instalación").click();
  await button(page, "🔍 Verificar instalación").click();
  await expect(page.getByText(/No se encontró el manifiesto\. Instala o reinstala/)).toBeVisible();
});

for (const [state, expected] of [
  ["denied", "La solicitud se rechazó en el sitio web."],
  ["expired", "El código venció. Inicia el proceso de nuevo para obtener otro."],
  ["failed", "HTTP 503"],
]) {
  test("Spanish sign-in dialog stays usable after " + state, async ({page}) => {
    await page.setViewportSize({width: 720, height: 480});
    await open(page, "uiLanguage=es-MX&signedout&pair=" + state);
    await button(page, "Iniciar sesión en el Hub").click();
    const dialog = page.getByRole("dialog", {name: "Iniciar sesión en el Hub"});
    if (state !== "failed") await expect(dialog.getByText("ABCD")).toBeVisible();
    await expect(dialog.getByRole("alert")).toContainText(expected);
    await expect(dialog.getByText("ABCD")).not.toBeVisible();
    await expect(dialog.getByText("Esperando aprobación…")).not.toBeVisible();
    await expect(dialog.getByRole("button", {name: "Reintentar"})).toBeVisible();
    await expect(dialog.getByRole("button", {name: "Cancelar"})).toBeVisible();
    expect(await dialog.evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
    await page.keyboard.press("Escape");
    await expect(dialog).not.toBeVisible();
  });
}

test("one launch action, crash report behind the bell, no automatic report", async ({page}) => {
  await open(page);
  await expect(button(page, "Launch Game")).toHaveCount(1);
  await expect(button(page, "Send report")).not.toBeVisible();
  await button(page, "Notifications").click();
  await expect(button(page, "Send report")).toBeVisible();
  await button(page, "What's sent?").click();
  await snapshot(page, "Notifications");
  await page.keyboard.press("Escape");
  expect(await calls(page, "crash_send")).toHaveLength(0);
  await button(page, "Launch Game").click();
  await expect.poll(() => calls(page, "launch_game")).toHaveLength(1);
  expect(await calls(page, "preflight_verify")).toHaveLength(1);
});

test("Install multiplayer sets up a clean game in one operation", async ({page}) => {
  await open(page, "fresh");
  await nav(page, "Multiplayer").click();
  await expect(page.getByText(/Also installs UE4SS/)).toBeVisible();
  await button(page, "Install multiplayer").click();
  await expect(page.getByText(/All 5 maps are installed/)).toBeVisible();
  expect(await calls(page, "hub_install_multiplayer")).toHaveLength(1);
  expect(await calls(page, "hub_install_halo2_maps")).toHaveLength(0);
  await nav(page, "Updates").click();
  await expect(page.getByText("Everything is up to date")).toBeVisible();
});

test("installed maps still offer a repair when the required scripts are gone", async ({page}) => {
  await open(page, "coreOnly");
  await nav(page, "Multiplayer").click();
  await expect(button(page, "Repair multiplayer")).toBeVisible();
  await expect(page.getByText(/All 5 maps are installed/)).toHaveCount(0);
  await nav(page, "Updates").click();
  await expect(page.getByText("Multiplayer requirements")).toBeVisible();
  await button(page, "Update all (1)").click();
  await expect(page.getByText("Everything is up to date")).toBeVisible();
  expect(await calls(page, "repair_multiplayer")).toHaveLength(1);
  expect(await calls(page, "launch_game")).toHaveLength(0);
});

test("an Update all handed over by the previous launcher restores the entire multiplayer install", async ({page}) => {
  await open(page, "resumeCore", /Everything is up to date/);
  await expect.poll(() => calls(page, "repair_multiplayer")).toHaveLength(1);
  await expect(page.getByText("Everything is up to date")).toBeVisible();
  expect(await calls(page, "install_modpack")).toHaveLength(0);
  expect(await calls(page, "launch_game")).toHaveLength(0);
});

test("failed setup and failed checks never show a clean bill of health", async ({page}) => {
  await open(page, "fresh&installError");
  await nav(page, "Multiplayer").click();
  await button(page, "Install multiplayer").click();
  await expect(page.getByText(/Cannot download the signed set/)).toBeVisible();
  await expect(button(page, "Install multiplayer")).toBeEnabled();
  await open(page, "statusError");
  await nav(page, "Updates").click();
  await expect(page.getByText("Could not check every source")).toBeVisible();
});

test("protected play offers to restore existing maps without redownloading", async ({page}) => {
  await open(page, "aside&updates");
  await nav(page, "Updates").click();
  await expect(button(page, "Restore Mods")).toBeVisible();
  await expect(page.getByText(/Update all/)).toHaveCount(0);
  await nav(page, "Multiplayer").click();
  await expect(button(page, "Install multiplayer")).toHaveCount(0);
  await expect(page.getByText("Files missing")).toHaveCount(0);
  expect(await calls(page, "eac_restore_mods")).toHaveLength(0);
  await button(page, "Restore Mods").click();
  await expect(page.getByText(/All 5 maps are installed/)).toBeVisible();
  expect(await calls(page, "eac_restore_mods")).toHaveLength(1);
  expect(await calls(page, "hub_install_multiplayer")).toHaveLength(0);
});

test("the pause is explicit and resuming still checks files without reinstalling", async ({page}) => {
  await open(page, "paused");
  await expect(page.getByText("Modded play")).toHaveCount(0);
  await expect(page.getByText("Scripts paused")).toBeVisible();
  await button(page, "Launch Game").click();
  await expect(page.getByText("UE4SS is paused")).toBeVisible();
  await button(page, "Cancel").click();
  expect(await calls(page, "set_modpack_enabled")).toHaveLength(0);
  await button(page, "Launch Game").click();
  await button(page, "Enable UE4SS and continue").click();
  await expect.poll(() => calls(page, "launch_game")).toHaveLength(1);
  await expect(page.getByText("Modded play")).toBeVisible();
  expect(await calls(page, "set_modpack_enabled")).toHaveLength(1);
  expect(await calls(page, "preflight_verify")).toHaveLength(1);
  expect(await calls(page, "install_modpack")).toHaveLength(0);
});

test("keeping scripts paused checks the game without changing the switch", async ({page}) => {
  await open(page, "paused");
  await button(page, "Launch Game").click();
  await button(page, "Continue without scripts").click();
  await expect.poll(() => calls(page, "launch_game")).toHaveLength(1);
  expect(await calls(page, "preflight_verify")).toHaveLength(1);
  expect(await calls(page, "set_modpack_enabled")).toHaveLength(0);
});

test("single-player mods stay in place on cancel or an explicit solo launch", async ({page}) => {
  await open(page, "soloMods");
  await button(page, "Launch Game").click();
  await expect(page.getByText("Single-player mods (1)")).toBeVisible();
  await expect(page.getByText("Training", { exact: true })).toBeVisible();
  const consent = page.getByRole("checkbox", { name: /Set these mods aside/ });
  await expect(consent).toBeChecked();
  await button(page, "Cancel").click();
  expect(await calls(page, "launch_game")).toHaveLength(0);
  await button(page, "Launch Game").click();
  await consent.uncheck();
  await button(page, "Play single-player").click();
  await expect.poll(() => calls(page, "launch_game")).toHaveLength(1);
  expect((await calls(page, "launch_game"))[0].args).not.toHaveProperty("setAside", true);
  expect(await calls(page, "unsupported_set_aside")).toHaveLength(0);
});

test("the launcher passes consent for temporary moves only after a successful repair", async ({page}) => {
  await open(page, "soloMods&coreOnly");
  await button(page, "Launch Game").click();
  await button(page, "Repair and launch").click();
  await expect.poll(() => calls(page, "launch_game")).toHaveLength(1);
  expect((await calls(page, "launch_game"))[0].args).toEqual({ setAside: true });
  expect(await calls(page, "preflight_verify")).toHaveLength(2);
  expect(await calls(page, "unsupported_set_aside")).toHaveLength(0);
});

test("Discord multiplayer requests require setting aside single-player mods", async ({page}) => {
  await open(page, "soloMods&discord");
  await expect(page.getByRole("checkbox", { name: /Set these mods aside/ })).toBeDisabled();
  await expect(button(page, "Play single-player")).toHaveCount(0);
  await button(page, "Launch").click();
  await expect.poll(() => calls(page, "discord_launch_game")).toHaveLength(1);
  expect((await calls(page, "discord_launch_game"))[0].args).toEqual({ setAside: true });
});

test("a private website link asks before handing the join to Halo", async ({page}) => {
  await open(page, "join&soloMods");
  await expect(page.getByRole("checkbox", { name: /Set these mods aside/ })).toBeDisabled();
  expect(await calls(page, "hub_join_lobby")).toHaveLength(0);
  await button(page, "Launch").click();
  await expect(page.getByText(/Starting Halo.*joins Test host/)).toBeVisible();
  const handoff = await calls(page, "hub_join_lobby");
  expect(handoff.map(c => c.args)).toEqual([{ lobby: "private-lobby", setAside: true }]);
});

test("a running solo session cannot take a join or change its files", async ({page}) => {
  await open(page, "join&running&dirtySession");
  await expect(page.getByText(/Could not join.*Single-player mods are active/)).toBeVisible();
  expect(await calls(page, "preflight_check")).toHaveLength(0);
  expect(await calls(page, "unsupported_restore")).toHaveLength(0);
  expect(await calls(page, "launch_game")).toHaveLength(0);
});

test("an unreadable profile blocks joining but allows explicit single-player", async ({page}) => {
  await open(page, "discord&scanError");
  await expect(page.getByText("Cannot read the active profile.")).toBeVisible();
  expect(await calls(page, "discord_launch_game")).toHaveLength(0);
  await open(page, "scanError");
  await button(page, "Launch Game").click();
  await expect(page.getByText(/Multiplayer verification failed/)).toBeVisible();
  await button(page, "Play single-player").click();
  await expect.poll(() => calls(page, "launch_game")).toHaveLength(1);
});

test("Launch Game repairs a Core-only install, rechecks, then starts once", async ({page}) => {
  await open(page, "coreOnly");
  await button(page, "Launch Game").click();
  await expect(page.getByText(/Install MJOLNIRLevelLoader, MJOLNIRLobby, MJOLNIRHud, CE runtime/)).toBeVisible();
  await snapshot(page, "Multiplayer repair");
  await button(page, "Cancel").click();
  expect(await calls(page, "repair_multiplayer")).toHaveLength(0);
  expect(await calls(page, "launch_game")).toHaveLength(0);
  await nav(page, "My Mods").click();
  await button(page, "Launch Game").click();
  await button(page, "Repair and launch").click();
  await expect.poll(() => calls(page, "launch_game")).toHaveLength(1);
  const order = await page.evaluate(() => (window as Window & { calls?: Command[] }).calls?.map(c => c.cmd));
  expect(order?.filter(c => ["repair_multiplayer", "preflight_verify", "launch_game"].includes(c))).toEqual(
    ["preflight_verify", "preflight_verify", "repair_multiplayer", "preflight_verify", "launch_game"]);
  expect(await calls(page, "hub_install_multiplayer")).toHaveLength(0);
});

test("failed, incomplete or unverifiable multiplayer repairs never launch", async ({page}) => {
  for (const [param, message] of [
    ["offline", "Cannot download the signed set."],
    ["partial", "Some files still differ"],
    ["verifyError", "Could not verify the repair."],
  ]) {
    await open(page, "coreOnly&" + param);
    await button(page, "Launch Game").click();
    await button(page, "Repair and launch").click();
    await expect(page.getByText(message, { exact: false })).toBeVisible();
    expect(await calls(page, "launch_game")).toHaveLength(0);
  }
});

test("protected and already running games skip multiplayer changes", async ({page}) => {
  for (const param of ["aside", "running"]) {
    await open(page, "coreOnly&" + param);
    await button(page, "Launch Game").click();
    await expect.poll(() => calls(page, "launch_game")).toHaveLength(1);
    expect(await calls(page, "preflight_verify")).toHaveLength(0);
    expect(await calls(page, "repair_multiplayer")).toHaveLength(0);
  }
});

test("Theater keeps older films visible and prevents an incompatible launch", async ({page}) => {
  await open(page, "mixedBuilds");
  await nav(page, "Theater").click();
  await expect(page.getByText("Playback requires CU4")).toBeVisible();
  await expect(page.getByRole("button", { name: /Play Timberland from/ })).toBeDisabled();
  await button(page, "Recording details for Timberland").click();
  await expect(page.getByText(/This CU4 recording needs/)).toBeVisible();
  await expect(button(page, "Play")).toBeDisabled();
  await page.keyboard.press("Escape");
  await page.getByLabel("Filter recordings").selectOption("compatible");
  await expect(page.getByRole("button", { name: /Play Timberland from/ })).toHaveCount(0);
  expect(await calls(page, "play_local_replay")).toHaveLength(0);
  await page.getByRole("button", { name: /Play Blood Gulch from/ }).click();
  await expect.poll(() => calls(page, "play_local_replay")).toHaveLength(1);
  expect((await calls(page, "play_local_replay"))[0].args).toMatchObject({
    selection: {film_name: "blood-gulch.filmhce", profile: null},
  });
});

test("protected play actions require intent, list appears only on request", async ({page}) => {
  await open(page);
  await button(page, "Modded play").click();
  await expect(page.getByText(/2,460 mod files/)).toBeVisible();
  const file = page.getByText("Meteorite/Content/Paks/packchunk-17.pak", {exact:true});
  await expect(file).toHaveCount(0);
  await snapshot(page, "Play options");
  await page.getByText("Review affected files").click();
  await expect(file).toHaveCount(1);
  expect(await calls(page, "eac_set_aside_all_mods")).toHaveLength(0);
  await button(page, "Set Aside Mods for Protected Play").click();
  await expect(button(page, "Restore Mods")).toBeVisible();
  await button(page, "Restore Mods").click();
  await expect(page.getByText(/Restored 2462 items/)).toBeVisible();
  await button(page, "Launch method").click();
  await expect(page.getByRole("radio", {name:/Steam/})).toBeVisible();
});

test("search by shortcut or topic with keyboard navigation", async ({page}) => {
  await open(page);
  await page.keyboard.press("Control+k");
  const search = page.getByRole("combobox", { name: "Search" });
  await expect(search).toBeFocused();
  await search.fill("blood");
  await expect(page.getByRole("option", {name:/Blood Gulch/})).toHaveCount(1);
  await search.fill("settings");
  await page.keyboard.press("ArrowDown");
  await expect(page.getByRole("option", { selected: true })).toContainText("Launcher settings");
  await snapshot(page, "Search");
  await search.fill("resolution");
  await page.keyboard.press("Enter");
  await expect(page.getByLabel("Resolution", { exact: true })).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(await calls(page, "launch_game")).toHaveLength(0);
});

test("display draft survives navigation, validates dimensions and only writes edits", async ({page}) => {
  await open(page);
  await nav(page, "Game settings").click();
  await page.getByLabel("Resolution", {exact:true}).selectOption("custom");
  const width = page.getByLabel("Width in pixels");
  await width.fill("64");
  await expect(button(page, "Save changes")).toBeDisabled();
  await width.fill("2200");
  await page.getByLabel("Height in pixels").fill("1100");
  await page.getByLabel("Frame rate limit").selectOption("custom");
  await page.getByLabel("Custom FPS").fill("0");
  await expect(button(page, "Save changes")).toBeDisabled();
  await page.getByLabel("Custom FPS").fill("72");
  await snapshot(page, "Custom size");
  await nav(page, "Home").click();
  await button(page, "Edit game settings").click();
  await expect(width).toHaveValue("2200");
  await expect(page.getByLabel("Game edition")).toBeDisabled();
  expect(await calls(page, "save_game_settings")).toHaveLength(0);
  await button(page, "Save changes").click();
  await expect(page.getByText("Saved for next launch")).toBeVisible();
  expect((await calls(page, "save_game_settings"))[0].args).toEqual({
    edition: "Windows", revision: "r1", changes: { ResolutionSizeX: "2200", ResolutionSizeY: "1100", FrameRateLimit: "72" },
  });
  await button(page, "Restore previous").click();
  await expect(page.getByRole("dialog")).toBeVisible();
  expect(await calls(page, "restore_game_settings")).toHaveLength(0);
  await button(page, "Restore settings").click();
  await expect(page.getByLabel("Resolution", {exact:true})).toHaveValue("1920x1080");
});

test("graphics preset, per-field override, audio and discard", async ({page}) => {
  await open(page);
  await nav(page, "Game settings").click();
  await page.getByLabel("Game edition").selectOption("WinGDK");
  await button(page, "Graphics").click();
  await page.getByLabel("Quality preset").selectOption("2");
  await page.getByLabel("Textures").selectOption("3");
  await expect(page.getByLabel("Quality preset")).toHaveValue("custom");
  await snapshot(page, "Graphics");
  await button(page, "Audio").click();
  await page.getByLabel("Master volume").fill("35");
  await snapshot(page, "Audio");
  await expect(page.getByText("11 unsaved changes")).toBeVisible();
  await button(page, "Discard").click();
  await expect(page.getByLabel("Master volume")).toHaveValue("72");
  expect(await calls(page, "save_game_settings")).toHaveLength(0);
  await button(page, "Display").click();
  await page.getByRole("switch", { name: "VSync" }).click();
  await button(page, "Reload settings").click();
  await button(page, "Discard and reload").click();
  await expect(page.getByRole("switch", { name: "VSync" })).not.toBeChecked();
});

test("running game and stale revision do not allow silent settings changes", async ({page}) => {
  await open(page, "running");
  await nav(page, "Game settings").click();
  await page.getByRole("switch", {name:"VSync"}).click();
  await expect(button(page, "Save changes")).toBeDisabled();
  await expect(page.getByText(/Close Halo/)).toBeVisible();
  await open(page, "stale");
  await nav(page, "Game settings").click();
  await page.getByRole("switch", {name:"VSync"}).click();
  await button(page, "Save changes").click();
  await expect(page.getByText(/changed on disk/)).toBeVisible();
  await expect(page.getByText("1 unsaved change")).toBeVisible();
});

test("Theater distinguishes matching filenames in different save folders", async ({page}) => {
  await open(page, "profiles");
  await nav(page, "Theater").click();
  const folders = page.getByLabel("Save folder", { exact: true });
  await expect(page.getByRole("article")).toHaveCount(8);
  await snapshot(page, "Save folders");
  await folders.selectOption("Saved__mj2");
  await expect(page.getByRole("article")).toHaveCount(1);
  await button(page, "Recording details for Blood Gulch").click();
  await expect(page.getByRole("dialog")).toContainText("Saved__mj2");
  await expect(page.getByRole("dialog")).toContainText("Double kill");
  const expected = { filmName: "asq_megalo--1_bgl.film", profile: "Saved__mj2" };
  expect((await calls(page, "local_replay_bookmarks"))[0].args).toEqual(expected);
  await page.getByRole("dialog").getByRole("button", { name: "Upload to Hub" }).click();
  await expect(page.getByRole("dialog")).toContainText("Local save folder · Saved__mj2");
  expect((await calls(page, "prepare_replay_upload"))[0].args).toEqual(expected);
  await button(page, "Cancel").click();
  expect(await calls(page, "upload_local_replay")).toHaveLength(0);
  await page.setViewportSize({width:720, height:480});
  await folders.selectOption("Saved_TestSessionWithLongName");
  await expect(page.getByRole("article")).toHaveCount(1);
  expect(await page.locator("main").evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
  await snapshot(page, "Save folders 720");
  await page.getByLabel("Search recordings").fill("absent");
  await button(page, "Clear filters").click();
  await expect(page.getByRole("article")).toHaveCount(8);
});

test("Theater search, local-only review, cancellation, bookmark choice and publish", async ({page}) => {
  await open(page);
  await nav(page, "Theater").click();
  await page.getByLabel("Search recordings").fill("Timber");
  await expect(page.getByLabel("Save folder", {exact:true})).toHaveCount(0);
  await expect(page.getByRole("article")).toHaveCount(1);
  await expect(button(page, "View on Hub")).toBeVisible();
  await page.getByLabel("Search recordings").clear();
  await page.getByLabel("Filter recordings").selectOption("bookmarks");
  await expect(page.getByRole("article")).toHaveCount(3);
  const upload = button(page, "Upload to Hub").first();
  await upload.click();
  await expect(page.getByRole("dialog")).toContainText("Anyone can download");
  await expect(page.getByRole("checkbox")).not.toBeChecked();
  await page.getByText("Review bookmark labels").click();
  await expect(page.getByText(/Double kill/)).toBeVisible();
  await snapshot(page, "Review upload");
  await button(page, "Cancel").click();
  expect(await calls(page, "upload_local_replay")).toHaveLength(0);
  await expect.poll(() => calls(page, "discard_replay_upload")).toHaveLength(1);
  await upload.click();
  await page.getByRole("checkbox").check();
  await button(page, "Publish recording").click();
  await expect(page.getByText("Recording shared", {exact:true})).toBeVisible();
  expect((await calls(page, "upload_local_replay")).map(c => c.args)).toEqual([
    { account: "pilot", ticket: 123, includeBookmarks: true },
  ]);
  await button(page, "Done").click();
  await expect(page.getByRole("article").first()).toContainText("View on Hub");
});

test("Theater never uploads in the background, including offline or failed shares", async ({page}) => {
  await open(page, "signedout");
  await nav(page, "Theater").click();
  await expect(button(page, "Sign in to upload").first()).toBeVisible();
  expect(await calls(page, "prepare_replay_upload")).toHaveLength(0);
  await open(page, "fail");
  await nav(page, "Theater").click();
  await button(page, "Upload to Hub").first().click();
  await button(page, "Publish recording").click();
  await expect(page.getByRole("dialog")).toContainText("Hub unavailable");
  expect((await calls(page, "upload_local_replay"))[0].args).toMatchObject({ includeBookmarks: false });
  await button(page, "Review again").click();
  await expect(button(page, "Publish recording")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(await calls(page, "upload_local_replay")).toHaveLength(1);
});

test("Theater discovery and explicit installation without launching", async ({page}) => {
  await open(page, "empty");
  await nav(page, "Theater").click();
  await expect(page.getByText("No recordings yet")).toBeVisible();
  await button(page, "Browse community films").click();
  await expect(page.getByText(/Blood Gulch · Capture the Flag/)).toBeVisible();
  await snapshot(page, "Community films");
  await page.getByText("View film").click();
  await expect(page.getByRole("dialog")).toContainText("Double kill");
  expect(await calls(page, "install_hub_replay")).toHaveLength(0);
  await snapshot(page, "Install recording");
  await button(page, "Install in Theater").click();
  await expect(page.getByRole("dialog")).toContainText(/Installed .*\.film/);
  expect(await calls(page, "install_hub_replay")).toHaveLength(1);
  expect(await calls(page, "launch_game")).toHaveLength(0);
  expect(await calls(page, "play_local_replay")).toHaveLength(0);
});

test("Theater Play confirms first setup, targets the selected save and cancels a queued film", async ({page}) => {
  await open(page, "profiles&needsHelper&player=waiting");
  await nav(page, "Theater").click();
  await page.getByLabel("Save folder", { exact: true }).selectOption("Saved__mj2");
  const play = page.getByRole("button", { name: /^Play Blood Gulch from Saved__mj2/ });
  await play.click();
  await expect(page.getByRole("dialog")).toContainText("MJOLNIRReplay");
  await snapshot(page, "Enable Play");
  await button(page, "Cancel").click();
  expect(await calls(page, "play_local_replay")).toHaveLength(0);
  expect(await calls(page, "preflight_verify")).toHaveLength(0);
  await play.click();
  await button(page, "Enable & play").click();
  await expect(page.getByText(/Starting Halo\. Finish/)).toBeVisible();
  await expect(play).toBeDisabled();
  const selection = { film_name: "asq_megalo--1_bgl.film", profile: "Saved__mj2", revision: "other-2" };
  expect((await calls(page, "check_replay_playback"))[0].args).toEqual({ selection });
  expect((await calls(page, "play_local_replay")).map(c => c.args)).toEqual([{ selection, enableHelper: true }]);
  expect(await calls(page, "preflight_verify")).toHaveLength(1);
  expect(await calls(page, "launch_game")).toHaveLength(0);
  expect(await calls(page, "upload_local_replay")).toHaveLength(0);
  await snapshot(page, "Play pending");
  await nav(page, "Home").click();
  await button(page, "Cancel").click();
  await expect(page.getByText(/Starting Halo\. Finish/)).toHaveCount(0);
  expect((await calls(page, "cancel_replay_playback"))[0].args).toEqual({id: "request-1"});
  await nav(page, "Theater").click();
  await expect(play).toBeEnabled();
});

test("Theater details can play in the current game without restarting it", async ({page}) => {
  await open(page, "running&player=waiting_menu");
  await nav(page, "Theater").click();
  await button(page, "Recording details for Blood Gulch").click();
  await button(page, "Play").click();
  await expect(page.getByText(/Return to Halo’s main menu to begin/)).toBeVisible();
  expect((await calls(page, "play_local_replay"))[0].args).toEqual({
    selection: { film_name: "asq_megalo--1_bgl.film", profile: null, revision: "clip-0" }, enableHelper: false,
  });
  expect(await calls(page, "launch_game")).toHaveLength(0);
  expect(await calls(page, "preflight_verify")).toHaveLength(0);
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("Theater community Play uses the actual filename returned by the installer", async ({page}) => {
  await open(page, "empty");
  await nav(page, "Theater").click();
  await button(page, "Browse community films").click();
  await page.getByText("View film").click();
  await button(page, "Install & play").click();
  await expect(page.getByText("Playing in Halo")).toBeVisible();
  expect(await calls(page, "install_hub_replay")).toHaveLength(1);
  expect((await calls(page, "play_local_replay"))[0].args).toEqual({
    selection: { film_name: "replay-downloaded.film", profile: null, revision: "downloaded" }, enableHelper: false,
  });
  expect(await calls(page, "launch_game")).toHaveLength(0);
  await button(page, "Dismiss playback status").click();
  await expect(page.getByText("Playing in Halo")).toHaveCount(0);
});

test("Theater explains pre-launch and game-side playback failures", async ({page}) => {
  for (const [params, message] of [
    ["blocked", "Playback needs modded play"], ["gone", "Recording not found"],
    ["player=missing_map", "This map is unavailable"], ["player=incompatible", "different game build"],
  ]) {
    await open(page, params);
    await nav(page, "Theater").click();
    const play = page.getByRole("button", { name: /^Play Blood Gulch/ });
    await play.click();
    await expect(page.getByRole("dialog")).toContainText(message);
    expect(await calls(page, "play_local_replay")).toHaveLength(params.startsWith("player=") ? 1 : 0);
    expect(await calls(page, "launch_game")).toHaveLength(0);
    await button(page, "Done").click();
    await expect(play).toBeEnabled();
  }
});

test("moving a mod requires seeing its neighbors, configurable scripts are easy to reach", async ({page}) => {
  await open(page, "updates");
  await nav(page, "My Mods").click();
  await page.getByLabel("Search content mods").fill("Sidewinder");
  const move = button(page, "Move sidewinder-ring up");
  await expect(move).toBeDisabled();
  await expect(page.getByText(/1 of 5 shown/)).toBeVisible();
  await button(page, "Clear filters").click();
  await expect(move).toBeEnabled();
  await page.getByLabel("Filter content mods").selectOption("updates");
  await expect(page.getByText(/2 of 5 shown/)).toBeVisible();
  await page.getByRole("button", {name:/Script mods/}).click();
  await page.getByLabel("Search scripts").fill("theater");
  await button(page, "Settings").click();
  await expect(page.getByLabel("Configure mod")).toHaveValue("MJOLNIRTheater");
  await expect(page.getByRole("switch", {name:"Record matches automatically"})).toBeChecked();
  await expect(page.getByRole("switch", {name:"Auto-attach small replays to the Hub"})).not.toBeChecked();
  await snapshot(page, "Mod settings");
  await nav(page, "Theater").click();
  await button(page, "Recording settings").click();
  await page.getByRole("switch", {name:"Bookmark kills and multikills"}).click();
  await button(page, "Save settings").click();
  expect((await calls(page, "save_mod_settings"))[0].args).toMatchObject({
    modId: "MJOLNIRTheater", values: { bookmark_kills: false, share_public_replays: false },
  });
});

test("offline and missing-game states preserve local access", async ({page}) => {
  await open(page, "offline");
  await expect(page.getByText("Hub offline", {exact:true})).toBeVisible();
  await expect(button(page, "Launch Game")).toBeEnabled();
  await snapshot(page, "Offline");
  await nav(page, "Theater").click();
  await expect(page.getByRole("article")).toHaveCount(5);
  await button(page, "Review 3 bookmarks for Blood Gulch").click();
  await expect(page.getByRole("dialog")).toContainText("Flag captured");
  expect(await calls(page, "prepare_replay_upload")).toHaveLength(0);
  await open(page, "missing");
  await expect(button(page, "Find game")).toBeVisible();
  await nav(page, "Game settings").click();
  await expect(page.getByText("No settings file yet")).toBeVisible();
  await expect(button(page, "Save changes")).toHaveCount(0);
});

for (const [width, height] of [[720, 480], [891, 552], [1000, 680], [1440, 900]]) {
  test(`layout at ${width} × ${height} keeps navigation and actions in reach`, async ({page}) => {
    await page.setViewportSize({width, height});
    await open(page, "updates");
    await expect(page.getByText("Modded play")).toBeVisible();
    for (const view of ["Home", "Theater", "Game settings", "My Mods", "Launcher settings", "Browse Hub", "Multiplayer", "Updates", "Tools"]) {
      await nav(page, view).click();
      await expect(nav(page, view)).toHaveAttribute("aria-current", "page");
      await expect(page.locator("main h1, main h2").first()).toBeVisible();
      await expect(button(page, "Launch Game")).toHaveCount(1);
      if ((width === 720 || width === 1440) && ["Home", "Theater", "Game settings"].includes(view)) {
        await snapshot(page, `${view} ${width}`);
      }
      const sizes = await page.evaluate(() => [...document.querySelectorAll("nav,header,main")].map(el =>
        [el.tagName, el.scrollWidth - el.clientWidth, el.scrollHeight - el.clientHeight] as const));
      for (const [tag, horizontal, vertical] of sizes) {
        expect(horizontal, `${view} ${tag} horizontal overflow`).toBeLessThanOrEqual(1);
        if (tag === "NAV") expect(vertical, `${view} clipped sidebar`).toBeLessThanOrEqual(1);
      }
    }
  });
}

test("Updates keeps the remote launcher's button and heading contract", async ({page}) => {
  await open(page, "updates");
  const updates = page.locator("nav button").filter({hasText:/^Updates\s*\d*$/});
  await expect(updates).toHaveText("Updates2");
  await updates.click();
  await expect(page.locator("h2").filter({ hasText: /^2 updates available/ })).toBeVisible();
  await expect(page.locator("button").filter({ hasText: /^Update all/ })).toBeEnabled();
});

test("a protected store launch stays blocked and set-aside installs offer restore", async ({page}) => {
  await open(page, "blocked");
  await expect(page.getByText("Launch blocked")).toBeVisible();
  await button(page, "Launch Game").click();
  await expect(page.getByText("Easy Anti-Cheat Safety")).toBeVisible();
  await expect(page.getByText(/Review affected files/)).toBeVisible();
  expect(await calls(page, "launch_game")).toHaveLength(0);
  await button(page, "Cancel").click();
  await open(page, "aside");
  await nav(page, "My Mods").click();
  await expect(page.getByText("Mods set aside for protected play")).toBeVisible();
  await button(page, "Protected play").click();
  await button(page, "Restore Mods").click();
  await expect(page.getByLabel("Search content mods")).toBeVisible();
  expect(await calls(page, "install_modpack")).toHaveLength(0);
});

test("a shared look link checks, starts the game once and says it is a preview", async ({page}) => {
  await open(page, "look=K7QF2M9X");
  await expect(page.getByText(/Starting Halo.*previews the look/)).toBeVisible();
  await snapshot(page, "Shared look");
  expect(await calls(page, "preflight_verify")).toHaveLength(1);
  const handed = await calls(page, "hub_open_look");
  expect(handed.map(c => c.args)).toEqual([{ code: "K7QF2M9X" }]);
  await button(page, "Done").click();
  await expect(page.getByText("K7QF-2M9X")).toHaveCount(0);
});

test("a shared look goes to the running game without a launch check", async ({page}) => {
  await open(page, "look=K7QF2M9X&running");
  await expect(page.getByText(/Halo is already running/)).toBeVisible();
  expect(await calls(page, "hub_open_look")).toHaveLength(1);
  expect(await calls(page, "preflight_verify")).toHaveLength(0);
});

test("a look without the Armory offers the install, and says why when it fails", async ({page}) => {
  await open(page, "look=K7QF2M9X&noArmory");
  await expect(page.getByText("Install MJOLNIRArmory.")).toBeVisible();
  await expect(page.getByRole("dialog", { name: "Before you play" })).toHaveCount(0);
  await button(page, "Install and open").click();
  await expect(page.getByText(/Starting Halo/)).toBeVisible();
  expect(await calls(page, "hub_prepare_look")).toHaveLength(1);

  await open(page, "look=K7QF2M9X&noArmory&running&offline");
  await button(page, "Install and open").click();
  await expect(page.getByText(/MJOLNIRArmory is not in the signed set yet/)).toBeVisible();
  await expect(button(page, "Try again")).toBeVisible();
});

test("a shared look is handed over once, however often the page is opened", async ({page}) => {
  await open(page, "look=K7QF2M9X");
  await expect(page.getByText(/Starting Halo/)).toBeVisible();
  await nav(page, "Home").click();
  await nav(page, "Multiplayer").click();
  await expect(page.getByRole("heading", { name: "Halo CE maps" })).toBeVisible();
  await expect(page.getByText("K7QF-2M9X")).toHaveCount(0);
  expect(await calls(page, "hub_open_look")).toHaveLength(1);
});

test("dismissing a look while its install runs does not start the game", async ({page}) => {
  await open(page, "look=K7QF2M9X&noArmory&slowInstall");
  await button(page, "Install and open").click();
  await expect(page.getByText(/Installing what the Armory needs/)).toBeVisible();
  await button(page, "Dismiss").click();
  const before = (await calls(page, "hub_state")).length;
  await page.evaluate(() => (window as Window & { finishInstall?: () => void }).finishInstall!());
  // The page reads the library again once the install is over.
  await expect.poll(async () => (await calls(page, "hub_state")).length).toBeGreaterThan(before);
  await page.waitForTimeout(300);
  // Only the hand-over that found the Armory missing.
  expect(await calls(page, "hub_open_look")).toHaveLength(1);
  expect(await calls(page, "preflight_verify")).toHaveLength(1);
});

test("signing in again as the same account clears the note about looks", async ({page}) => {
  await open(page, "oldkey&quiet");
  await button(page, "Notifications").click();
  await button(page, "Sign in again").click();
  await expect.poll(() => calls(page, "hub_auth_poll"), { timeout: 10_000 }).not.toHaveLength(0);
  await expect.poll(() => calls(page, "hub_session_check").then(c => c.length)).toBeGreaterThan(1);
  await expect(page.getByText(/from before shared looks/)).toHaveCount(0);
});

test("a sign-in from before shared looks stays signed in and says so once", async ({page}) => {
  await open(page, "oldkey&quiet");
  await button(page, "Notifications").click();
  await expect(page.getByText(/Sign in again to share looks; everything else keeps working/)).toBeVisible();
  await button(page, "Not now").click();
  await expect(page.getByText(/from before shared looks/)).toHaveCount(0);
  await open(page, "oldkey&quiet");
  await expect.poll(() => calls(page, "hub_session_check")).not.toHaveLength(0);
  await button(page, "Notifications").click();
  await expect(page.getByText("You're all caught up.")).toBeVisible();
  expect(await calls(page, "hub_sign_out")).toHaveLength(0);
});

const editProfile = async (page: Page) => {
  await page.getByRole("button", { name: "devnull" }).click();
  await page.getByRole("menuitem", { name: "Your profile" }).click();
  await button(page, "Add a bio and links").click();
};

test("your bio and links are edited on your own profile", async ({page}) => {
  await open(page, "quiet");
  await editProfile(page);
  await page.getByLabel("Bio").fill("Custom maps and late nights.\nSay hi in the lobby.");
  // A pasted address becomes the handle; one from another site is refused.
  await page.getByLabel("YouTube").fill("https://www.youtube.com/@devnullplays/videos");
  await page.getByLabel("TikTok").fill("https://evil.example/@devnull");
  await button(page, "Save").click();
  await expect(page.getByText(/That is not the address of a TikTok profile/)).toBeVisible();
  await expect(page.getByLabel("TikTok")).toBeFocused();
  await expect(page.getByLabel("YouTube")).toHaveValue("devnullplays");
  const saves = async () =>
    (await calls(page, "hub_api")).map((c) => c.args as { method: string; body: unknown }).filter((a) => a.method === "PATCH");
  expect(await saves()).toHaveLength(0);

  await page.getByLabel("TikTok").fill("@devnull");
  await snapshot(page, "profile-edit");
  await button(page, "Save").click();
  await expect(page.getByText("Say hi in the lobby.")).toBeVisible();
  expect((await saves())[0].body).toEqual({
    bio: "Custom maps and late nights.\nSay hi in the lobby.", links: { youtube: "devnullplays", tiktok: "devnull" },
  });
  await snapshot(page, "profile");

  // Opens in the browser: an anchor would navigate the launcher itself.
  await expect(page.getByRole("link", { name: /YouTube/ })).toHaveCount(0);
  await button(page, "YouTube: @devnullplays").click();
  await expect.poll(async () => JSON.stringify(await calls(page, "plugin:opener|open_url"))).toContain("https://www.youtube.com/@devnullplays");

  await button(page, "Edit profile").click();
  await page.getByLabel("TikTok").fill("");
  await button(page, "Save").click();
  await expect(button(page, "Edit profile")).toBeFocused();
  await expect(page.getByText("Say hi in the lobby.")).toBeVisible();
  // The bio was not touched, so it is not sent.
  expect((await saves())[1].body).toEqual({ links: { tiktok: null } });
  await expect(button(page, "TikTok: @devnull")).toHaveCount(0);
  await expect(button(page, "YouTube: @devnullplays")).toBeVisible();
});

test("a sign-in that cannot edit a profile offers a new one and keeps the draft", async ({page}) => {
  await open(page, "oldkey&quiet");
  await editProfile(page);
  await page.getByLabel("Bio").fill("Still here");
  await button(page, "Save").click();
  await expect(page.getByText("Your sign-in cannot edit your profile. Sign in again, then save.")).toBeVisible();
  await button(page, "Sign in again").click();
  await expect(page.getByRole("dialog", { name: "Sign in to the hub" })).toBeVisible();
  await expect(page.getByLabel("Bio")).toHaveValue("Still here");
});

test("launcher preferences, setup and diagnostics are reachable", async ({page}) => {
  await open(page);
  await nav(page, "Launcher settings").click();
  await expect(page.getByRole("radio", {name:/Steam/})).toBeChecked();
  const shaders = page.getByRole("switch", {name:"Keep shaders between launches"});
  await expect(shaders).toBeChecked();
  await shaders.click();
  await expect(shaders).not.toBeChecked();
  expect((await calls(page, "set_keep_shader_cache"))[0].args).toEqual({ keep: false });
  await button(page, "Installation").click();
  await expect(page.getByText("Install folder", {exact:true})).toBeVisible();
  await button(page, "Support").click();
  await expect(page.getByRole("switch", {name:"Show UE4SS console"})).toBeVisible();
  await button(page, "About").click();
  await page.getByText("Font and icon licenses").click();
  await expect(page.getByText("Lucide", {exact:true})).toBeVisible();
  expect(await calls(page, "set_launch_method")).toHaveLength(0);
});

test("choosing a store or an EXE saves at once and says how the game starts", async ({page}) => {
  await open(page);
  await nav(page, "Launcher settings").click();
  const steam = page.getByRole("radio", {name:/Steam/});
  const gamepass = page.getByRole("radio", {name:/Game Pass/});
  await expect(steam).toBeChecked();
  await expect(page.getByText(/starts this copy with Easy Anti-Cheat off/)).toBeVisible();
  await snapshot(page, "Launch method");
  await gamepass.click();
  await expect(gamepass).toBeChecked();
  expect((await calls(page, "set_launch_method"))[0].args).toEqual({ method: "gamepass", exe: null });
  await page.getByText("Use a specific EXE").click();
  await button(page, "Browse…").click();
  await expect(page.getByText("D:\\Builds\\HaloCampaignEvolved.exe")).toBeVisible();
  await expect(gamepass).not.toBeChecked();
  expect((await calls(page, "set_launch_method"))[1].args).toEqual({ method: "exe", exe: "D:\\Builds\\HaloCampaignEvolved.exe" });
  await steam.click();
  await expect(steam).toBeChecked();
});

test("a store without the game cannot be chosen, and no game leads to the folder", async ({page}) => {
  await open(page, "xboxOnly");
  await nav(page, "Launcher settings").click();
  await expect(page.getByRole("radio", {name:/Steam/})).toBeDisabled();
  await expect(page.getByRole("radio", {name:/Game Pass/})).toBeChecked();
  await open(page, "noGame");
  await nav(page, "Launcher settings").click();
  await expect(page.getByText("Halo: Campaign Evolved was not found on this PC.")).toBeVisible();
  await button(page, "Choose game folder").click();
  await expect(page.getByText("Install folder", {exact:true})).toBeVisible();
});
