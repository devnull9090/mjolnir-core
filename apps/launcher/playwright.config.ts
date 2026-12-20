import { defineConfig } from "@playwright/test";

const origin = "http://127.0.0.1:1429";

export default defineConfig({
  testDir: "./tests",
  fullyParallel: true,
  workers: 3,
  outputDir: "node_modules/.playwright",
  use: {
    baseURL: origin,
    channel: process.platform === "win32" ? "msedge" : undefined,
    viewport: { width: 1000, height: 680 },
    deviceScaleFactor: process.env.LAUNCHER_PREVIEWS ? 1.5 : 1,
    locale: "en-US",
    colorScheme: "dark",
    reducedMotion: "reduce",
  },
  webServer: {
    command: "pnpm dev --host 127.0.0.1 --port 1429",
    url: origin + "/tests/fixture.html",
    reuseExistingServer: !process.env.CI,
  },
});
