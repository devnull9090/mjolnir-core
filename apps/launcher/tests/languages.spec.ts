import { expect, test } from "@playwright/test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { selectPlural } from "../src/i18n/plurals";
import { button, calls, nav, open, snapshot } from "./helpers";

test.beforeEach(({page}) => {
  page.on("pageerror", e => { throw e; });
});

test("launcher plurals use the selected language and keep English grammar on fallback", () => {
  const forms = { one: "single", other: "multiple" };
  const extended = { ...forms, few: "few", many: "many" };
  expect(selectPlural("es-419", 0, forms, "map", "maps")).toBe("multiple");
  expect(selectPlural("es-419", 1, forms, "map", "maps")).toBe("single");
  expect(selectPlural("pt-BR", 0, forms, "map", "maps")).toBe("single");
  expect(selectPlural("pl", 2, extended, "map", "maps")).toBe("few");
  expect(selectPlural("pl", 5, extended, "map", "maps")).toBe("many");
  expect(selectPlural("pl", 5, forms, "map", "maps")).toBe("multiple");
  expect(selectPlural("pt-BR", 0, undefined, "map", "maps")).toBe("maps");
});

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

test("language search works across languages and from other settings tabs", async ({page}) => {
  await page.setViewportSize({width: 720, height: 480});
  await open(page, "uiLanguage=es-MX");
  await nav(page, "Ajustes del iniciador").click();
  await button(page, "Instalación").click();
  await button(page, "🗑 Desinstalar mods").click();
  await page.keyboard.press("Control+k");
  const search = page.getByRole("combobox", {name: "Buscar"});
  for (const term of ["language", "english"]) {
    await search.fill(term);
    await expect(page.getByRole("option", {name: /Ajustes del iniciador/})).toBeVisible();
  }
  await search.press("Enter");
  await expect(page.getByLabel("Idioma del iniciador")).toBeInViewport({ratio: 1});
  await page.getByLabel("Idioma del iniciador").selectOption("en");
  await button(page, "Installation").click();
  await expect(button(page, "🗑 Uninstall Mods")).toBeVisible();
  await nav(page, "Home").click();
  await page.keyboard.press("Control+k");
  const english = page.getByRole("combobox", {name: "Search"});
  for (const term of ["idioma", "espanol"]) {
    await english.fill(term);
    await expect(page.getByRole("option", {name: /Launcher settings/})).toBeVisible();
  }
  await english.press("Enter");
  const selector = page.getByLabel("Launcher language");
  await expect(selector).toBeInViewport({ratio: 1});
  await page.locator("main").evaluate(main => main.scrollTo(0, main.scrollHeight));
  await expect(selector).not.toBeInViewport();
  await page.keyboard.press("Control+k");
  await english.fill("idioma");
  await english.press("Enter");
  await expect(selector).toBeInViewport({ratio: 1});
  expect(await calls(page, "uninstall_modpack")).toEqual([]);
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
