import { expect, type Page } from "@playwright/test";
import { resolve } from "node:path";

export const open = async (page: Page, query = "", heading = /Halo/) => {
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

export const nav = (page: Page, name: string) => page.getByRole("navigation").getByRole("button", { name, exact: true });
export const snapshot = async (page: Page, name: string) => {
  if (!process.env.LAUNCHER_PREVIEWS) return;
  await page.evaluate(async () => {
    await document.fonts.ready;
    await Promise.all([...document.images].map((img) => img.decode().catch(() => {})));
  });
  await page.mouse.move(0, 0);
  await page.screenshot({ path: resolve(process.env.LAUNCHER_PREVIEWS, name + ".png"), animations: "disabled" });
};

export const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
export type Command = { cmd: string; args: unknown };
export const calls = (page: Page, command: string) =>
  page.evaluate((cmd) => (window as Window & { calls?: Command[] }).calls?.filter((c) => c.cmd === cmd) ?? [], command);
