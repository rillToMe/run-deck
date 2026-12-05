import { expect, test, type Page } from "@playwright/test";
import { installWorkspaceFixture } from "./workspaceFixture";
import type { LogEntry, ServiceLogSnapshot } from "../../src/services/logs";

declare global {
  interface Window {
    copiedLogText: string;
  }
}

function entry(
  index: number,
  content: string,
  stream: "stdout" | "stderr" = "stdout",
  serviceId = "database",
): LogEntry {
  return {
    eventId: `event-${serviceId}-${index}`,
    projectId: "atlas",
    serviceId,
    timestampUnixMs: 1700000000000 + index,
    stream,
    content,
    ansiSequencesRemoved: false,
    originalByteLength: content.length,
    storedByteLength: content.length,
    redacted: false,
    truncated: false,
  };
}
function snapshot(
  entries: LogEntry[],
  serviceId = "database",
): ServiceLogSnapshot {
  return {
    version: 1,
    revision: "1",
    projectId: "atlas",
    serviceId,
    entries,
    limited: false,
    skippedEntries: 0,
  };
}
const sample = () =>
  snapshot([
    entry(1, "Database connected\n"),
    entry(2, "Retry [connection] failed\n", "stderr"),
    entry(3, "<script>untrusted()</script>\n"),
  ]);
async function openLogs(page: Page) {
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Logs", exact: true })
    .click();
  await expect(
    page.getByRole("region", { name: "Database log output", exact: true }),
  ).toBeVisible();
  await expect(page.getByText(/loaded entries ·/)).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(() => window.workspaceFixture.logListeners.length),
    )
    .toBe(1);
  await expect(
    page.getByRole("button", { name: "Refresh logs", exact: true }),
  ).toBeEnabled();
}
async function append(page: Page, value: LogEntry) {
  await page.evaluate(async (value) => {
    const status = window.workspaceFixture.logs["atlas/database"];
    status.entries.push(value);
    status.revision = (BigInt(status.revision) + 1n).toString();
    await window.emitLogChange({ version: 1, revision: status.revision });
  }, value);
}

test("logs load on demand with registered IDs and render untrusted output as text", async ({
  page,
}) => {
  await installWorkspaceFixture(page, { logs: { "atlas/database": sample() } });
  await page.goto("/");
  expect(
    await page.evaluate(() =>
      window.workspaceFixture.calls.filter(
        (call) => call.command === "get_service_logs",
      ),
    ),
  ).toEqual([]);
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Logs", exact: true })
    .click();
  const output = page.getByRole("region", {
    name: "Database log output",
    exact: true,
  });
  await expect(output).toContainText("Database connected");
  await expect(output).toContainText("<script>untrusted()</script>");
  await expect(output.locator("script, a, input, textarea")).toHaveCount(0);
  await expect(output.locator("time").first()).toHaveText(
    "2023-11-14T22:13:20.001Z",
  );
  const requests = await page.evaluate(() =>
    window.workspaceFixture.calls.filter(
      (call) => call.command === "get_service_logs",
    ),
  );
  expect(requests.length).toBeGreaterThan(0);
  expect(
    requests.every(
      (call) =>
        JSON.stringify(call.args) ===
        JSON.stringify({ projectId: "atlas", serviceId: "database" }),
    ),
  ).toBe(true);
});

test("View logs opens the selected service console", async ({ page }) => {
  await installWorkspaceFixture(page, {
    logs: {
      "atlas/api": snapshot([entry(1, "API output", "stderr", "api")], "api"),
    },
  });
  await page.goto("/");
  await page.getByRole("button", { name: "View service API server" }).click();
  await page.getByRole("button", { name: "View logs", exact: true }).click();
  await expect(
    page.getByRole("combobox", { name: "Log service", exact: true }),
  ).toHaveValue("api");
  await expect(
    page.getByRole("region", { name: "API server log output", exact: true }),
  ).toContainText("API output");
});

test("stream filters and literal case-insensitive search combine without changing saved logs", async ({
  page,
}) => {
  await installWorkspaceFixture(page, { logs: { "atlas/database": sample() } });
  await openLogs(page);
  const output = page.getByRole("region", {
    name: "Database log output",
    exact: true,
  });
  await page
    .getByRole("combobox", { name: "Log stream", exact: true })
    .selectOption("stderr");
  await expect(output.locator(".log-entry")).toHaveCount(1);
  await page
    .getByRole("searchbox", { name: "Search logs", exact: true })
    .fill("[CONNECTION]");
  await expect(output).toContainText("Retry [connection] failed");
  await page
    .getByRole("searchbox", { name: "Search logs", exact: true })
    .fill("database");
  await expect(output).toContainText("No loaded entries match these filters.");
  await page
    .getByRole("combobox", { name: "Log stream", exact: true })
    .selectOption("all");
  await expect(output.locator(".log-entry")).toHaveCount(1);
  await expect(output).toContainText("Database connected");
});

test("Copy visible copies filtered text with timestamps and stream labels", async ({
  page,
}) => {
  await page.addInitScript(() =>
    Object.defineProperty(navigator, "clipboard", {
      value: {
        writeText: async (text: string) => {
          window.copiedLogText = text;
        },
      },
    }),
  );
  await installWorkspaceFixture(page, { logs: { "atlas/database": sample() } });
  await openLogs(page);
  await page
    .getByRole("combobox", { name: "Log stream", exact: true })
    .selectOption("stderr");
  await page.getByRole("button", { name: "Copy visible", exact: true }).click();
  await expect(
    page.getByRole("status").filter({ hasText: "Visible logs copied." }),
  ).toBeVisible();
  expect(await page.evaluate(() => window.copiedLogText)).toBe(
    "2023-11-14T22:13:20.002Z [stderr] Retry [connection] failed\n",
  );
});

test("clipboard denial shows a keyboard fallback without an unhandled rejection", async ({
  page,
}) => {
  await page.addInitScript(() =>
    Object.defineProperty(navigator, "clipboard", {
      value: {
        writeText: async () => {
          throw new Error("denied");
        },
      },
    }),
  );
  await installWorkspaceFixture(page, { logs: { "atlas/database": sample() } });
  await openLogs(page);
  await page.getByRole("button", { name: "Copy visible", exact: true }).click();
  await expect(
    page.getByRole("status").filter({ hasText: "Clipboard unavailable." }),
  ).toBeVisible();
});

test("Clear view keeps saved entries hidden and displays only new output", async ({
  page,
}) => {
  await installWorkspaceFixture(page, { logs: { "atlas/database": sample() } });
  await openLogs(page);
  await page.getByRole("button", { name: "Clear view", exact: true }).click();
  const output = page.getByRole("region", {
    name: "Database log output",
    exact: true,
  });
  await expect(output).toContainText(
    "View cleared. New output will appear here.",
  );
  await expect(
    page.getByRole("button", { name: "Copy visible", exact: true }),
  ).toBeDisabled();
  await page.getByRole("button", { name: "Refresh logs", exact: true }).click();
  await expect(output.locator(".log-entry")).toHaveCount(0);
  await append(page, entry(4, "New output after clear\n"));
  await expect(output.locator(".log-entry")).toHaveCount(1);
  await expect(output).toContainText("New output after clear");
  expect(
    await page.evaluate(
      () => window.workspaceFixture.logs["atlas/database"].entries.length,
    ),
  ).toBe(4);
  expect(
    await page.evaluate(() =>
      window.workspaceFixture.calls.filter(
        (call) =>
          call.command.includes("clear") || call.command === "control_project",
      ),
    ),
  ).toEqual([]);
});

test("auto-scroll follows output, pauses when reading earlier entries, and resumes explicitly", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    logs: {
      "atlas/database": snapshot(
        Array.from({ length: 60 }, (_, index) =>
          entry(index, `Output ${index}\n`),
        ),
      ),
    },
  });
  await openLogs(page);
  const output = page.getByRole("region", {
    name: "Database log output",
    exact: true,
  });
  const auto = page.getByRole("button", { name: "Auto-scroll", exact: true });
  await expect
    .poll(() =>
      output.evaluate((node) =>
        Math.abs(node.scrollHeight - node.clientHeight - node.scrollTop),
      ),
    )
    .toBeLessThan(2);
  await output.evaluate((node) => {
    node.scrollTop = 0;
  });
  await expect(auto).toHaveAttribute("aria-pressed", "false");
  await append(page, entry(61, "Latest output\n"));
  await expect(output.locator(".log-entry")).toHaveCount(61);
  expect(await output.evaluate((node) => node.scrollTop)).toBe(0);
  await auto.click();
  await expect(auto).toHaveAttribute("aria-pressed", "true");
  await expect
    .poll(() =>
      output.evaluate((node) =>
        Math.abs(node.scrollHeight - node.clientHeight - node.scrollTop),
      ),
    )
    .toBeLessThan(2);
});

test("switching service ignores a late response from the previous console", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    delays: { "get_service_logs:atlas:database": 400 },
    logs: {
      "atlas/database": sample(),
      "atlas/api": snapshot(
        [entry(1, "Only API output", "stdout", "api")],
        "api",
      ),
    },
  });
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Logs", exact: true })
    .click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          window.workspaceFixture.calls.filter(
            (call) => call.command === "get_service_logs",
          ).length,
      ),
    )
    .toBeGreaterThan(0);
  await page
    .getByRole("combobox", { name: "Log service", exact: true })
    .selectOption("api");
  await expect(
    page.getByRole("region", { name: "API server log output", exact: true }),
  ).toContainText("Only API output");
  await page.waitForTimeout(500);
  await expect(page.locator(".log-console")).not.toContainText(
    "Database connected",
  );
});

test("log errors expose retry and preserve the last loaded output", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    failures: { get_service_logs: { remaining: 10, code: "log_read_failure" } },
    logs: { "atlas/database": sample() },
  });
  await openLogs(page);
  await expect(page.getByRole("alert")).toContainText(
    "Could not load service logs",
  );
  await page.evaluate(() => {
    window.workspaceFixture.failures.get_service_logs.remaining = 0;
  });
  await page.getByRole("button", { name: "Refresh logs", exact: true }).click();
  await expect(page.locator(".log-console")).toContainText(
    "Database connected",
  );
  await page.evaluate(() => {
    window.workspaceFixture.failures.get_service_logs.remaining = 10;
  });
  await page.getByRole("button", { name: "Refresh logs", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText(
    "Showing the last loaded output.",
  );
  await expect(page.locator(".log-console")).toContainText(
    "Database connected",
  );
});

test("log event failures reconnect and remove listeners when leaving Logs", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    failures: {
      "plugin:event|listen:devdeck://logs-changed": {
        remaining: 10,
        code: "log_read_failure",
      },
    },
    logs: { "atlas/database": sample() },
  });
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Logs", exact: true })
    .click();
  await expect(
    page.getByText("Live log updates unavailable", { exact: true }),
  ).toBeVisible();
  await expect(page.locator(".log-console")).toContainText(
    "Database connected",
  );
  await page.evaluate(() => {
    window.workspaceFixture.failures[
      "plugin:event|listen:devdeck://logs-changed"
    ].remaining = 0;
  });
  await page
    .getByRole("button", { name: "Reconnect log updates", exact: true })
    .click();
  await expect
    .poll(() =>
      page.evaluate(() => window.workspaceFixture.logListeners.length),
    )
    .toBe(1);
  await page.evaluate(async () => {
    await window.emitLogChange({ version: 999, revision: "invalid" });
  });
  await expect(
    page.getByText("Live log updates unavailable", { exact: true }),
  ).toBeVisible();
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Dashboard", exact: true })
    .click();
  await expect
    .poll(() =>
      page.evaluate(() => window.workspaceFixture.logListeners.length),
    )
    .toBe(0);
});

test("burst notifications coalesce while a bounded log request is pending", async ({
  page,
}) => {
  await installWorkspaceFixture(page, { logs: { "atlas/database": sample() } });
  await openLogs(page);
  const before = await page.evaluate(
    () =>
      window.workspaceFixture.calls.filter(
        (call) => call.command === "get_service_logs",
      ).length,
  );
  await page.evaluate(async () => {
    window.workspaceFixture.delays.get_service_logs = 200;
    for (let index = 0; index < 40; index++)
      await window.emitLogChange({ version: 1, revision: String(index) });
  });
  await expect(
    page.getByRole("button", { name: "Refresh logs", exact: true }),
  ).toBeEnabled();
  const after = await page.evaluate(
    () =>
      window.workspaceFixture.calls.filter(
        (call) => call.command === "get_service_logs",
      ).length,
  );
  expect(after - before).toBeLessThanOrEqual(2);
});

test("empty services and bounded history have explicit states", async ({
  page,
}) => {
  const data = sample();
  data.limited = true;
  data.skippedEntries = 2;
  data.entries[0].truncated = true;
  await installWorkspaceFixture(page, { logs: { "atlas/database": data } });
  await openLogs(page);
  await expect(page.getByText(/Showing recent output only/)).toBeVisible();
  await expect(
    page
      .getByRole("status")
      .filter({ hasText: "Some saved entries could not be displayed" }),
  ).toContainText("2 invalid entries were skipped.");
  await expect(page.locator(".log-console")).toContainText("truncated");
  await page
    .getByRole("combobox", { name: "Project", exact: true })
    .selectOption("beacon");
  await expect(
    page.getByText("No service logs yet", { exact: true }),
  ).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(() => window.workspaceFixture.logListeners.length),
    )
    .toBe(0);
});

for (const theme of ["light", "dark"] as const) {
  for (const width of [1280, 800, 360]) {
    test(`logs support wrapping and keyboard focus at ${width}px in ${theme}`, async ({
      page,
    }) => {
      await page.emulateMedia({ colorScheme: theme });
      await page.setViewportSize({ width, height: 800 });
      const data = snapshot([
        entry(1, "Connected to local database.\nWaiting for requests.\n"),
        entry(2, "Retry failed: " + "long-output-".repeat(70), "stderr"),
        entry(3, "Query completed in 12 ms\n"),
      ]);
      await installWorkspaceFixture(page, { logs: { "atlas/database": data } });
      await openLogs(page);
      const output = page.locator(".log-console");
      expect(
        await output.evaluate((node) => node.scrollWidth <= node.clientWidth),
      ).toBe(true);
      await output.focus();
      await expect(output).toBeFocused();
      await page.keyboard.press("ArrowUp");
      await page
        .getByRole("button", { name: "Wrap lines", exact: true })
        .click();
      await expect(output).toHaveAttribute("data-wrap", "false");
      expect(
        await output.evaluate((node) => node.scrollWidth > node.clientWidth),
      ).toBe(true);
      expect(
        await page
          .locator(".workspace-content")
          .evaluate((node) => node.scrollWidth <= node.clientWidth),
      ).toBe(true);
      await page
        .getByRole("button", { name: "Wrap lines", exact: true })
        .click();
      await page.locator(".workspace-content").evaluate((node) => {
        node.scrollTop = 0;
      });
      await page.screenshot({
        path: `.impeccable/review/logs-${theme}-${width}.png`,
        fullPage: true,
      });
    });
  }
}
