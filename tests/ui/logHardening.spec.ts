import { expect, test, type Page } from "@playwright/test";
import type { LogEntry, ServiceLogSnapshot } from "../../src/services/logs";
import { installWorkspaceFixture } from "./workspaceFixture";

function entry(index: number, content = `Output ${index}\n`): LogEntry {
  return {
    eventId: `hardening-${index}`,
    projectId: "atlas",
    serviceId: "database",
    timestampUnixMs: 1700000000000 + index,
    stream: "stdout",
    content,
    ansiSequencesRemoved: true,
    originalByteLength: content.length,
    storedByteLength: content.length,
    redacted: false,
    truncated: false,
  };
}

function snapshot(entries: LogEntry[]): ServiceLogSnapshot {
  return {
    version: 1,
    revision: "1",
    projectId: "atlas",
    serviceId: "database",
    entries,
    limited: false,
    skippedEntries: 0,
  };
}

async function openLogs(page: Page, data = snapshot([entry(1)])) {
  await installWorkspaceFixture(page, { logs: { "atlas/database": data } });
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Logs", exact: true })
    .click();
  await expect(
    page.getByText(
      `${data.entries.length} of ${data.entries.length} loaded entries`,
      { exact: false },
    ),
  ).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(() => window.workspaceFixture.logListeners.length),
    )
    .toBe(1);
}

async function publish(page: Page, entries: LogEntry[]) {
  await page.evaluate(async (entries) => {
    const data = window.workspaceFixture.logs["atlas/database"];
    data.entries = entries;
    data.revision = (BigInt(data.revision) + 1n).toString();
    await window.emitLogChange({ version: 1, revision: data.revision });
  }, entries);
}

test("safe ANSI ranges preserve text, search, and plain clipboard content", async ({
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
  const styled = entry(1, "🙂 red underlined <img src=x onerror=attack()>\n");
  styled.ansiStyles = [
    {
      start: 3,
      end: 17,
      style: { foreground: 1, bold: true, underline: true },
    },
  ];
  await openLogs(page, snapshot([styled]));
  const output = page.locator(".log-console");
  await expect(output.locator("[data-ansi-color='1']")).toHaveText(
    "red underlined",
  );
  await expect(output.locator("[data-ansi-bold]")).toHaveAttribute(
    "data-ansi-underline",
    "true",
  );
  await expect(output.locator("img, script, a, style")).toHaveCount(0);
  await page
    .getByRole("searchbox", { name: "Search logs", exact: true })
    .fill("red underlined");
  await expect(output.locator(".log-entry")).toHaveCount(1);
  await page.getByRole("button", { name: "Copy visible", exact: true }).click();
  expect(await page.evaluate(() => window.copiedLogText)).toBe(
    `2023-11-14T22:13:20.001Z [stdout] ${styled.content}`,
  );
});

test("invalid style ranges fall back to plain text without CSS or HTML injection", async ({
  page,
}) => {
  const styled = entry(1, "🙂 safe text\n");
  styled.ansiStyles = [
    {
      start: 1,
      end: 7,
      style: { foreground: 255, bold: true, underline: false },
    },
  ];
  await openLogs(page, snapshot([styled]));
  await expect(page.locator(".log-console pre")).toHaveText(styled.content);
  await expect(page.locator(".log-console [data-ansi-color]")).toHaveCount(0);
});

for (const scenario of [
  "terminal controls",
  "too many entries",
  "oversized text",
  "duplicate IDs",
] as const) {
  test(`rejects a malformed log response containing ${scenario} and preserves loaded text`, async ({
    page,
  }) => {
    await openLogs(page);
    const values =
      scenario === "terminal controls"
        ? [entry(2, "\x1b]52;c;attack\x07")]
        : scenario === "too many entries"
          ? Array.from({ length: 501 }, (_, index) => entry(index))
          : scenario === "oversized text"
            ? [entry(2, "x".repeat(20 * 1024))]
            : [entry(1), entry(1)];
    await publish(page, values);
    await expect(page.getByRole("alert")).toContainText(
      "Could not load service logs",
    );
    await expect(page.locator(".log-console pre")).toHaveText("Output 1\n");
    await expect(page.locator(".log-console")).not.toContainText("attack");
  });
}

test("keyboard search, escape, scrolling, and tab navigation retain predictable focus", async ({
  page,
}) => {
  await openLogs(
    page,
    snapshot(Array.from({ length: 60 }, (_, index) => entry(index))),
  );
  const output = page.locator(".log-console");
  const search = page.getByRole("searchbox", {
    name: "Search logs",
    exact: true,
  });
  await output.focus();
  await page.keyboard.press("Control+f");
  await expect(search).toBeFocused();
  await search.fill("Output 12");
  await page.keyboard.press("Escape");
  await expect(output).toBeFocused();
  await expect(search).toHaveValue("");
  await page.keyboard.press("Home");
  await expect(
    page.getByRole("button", { name: "Auto-scroll", exact: true }),
  ).toHaveAttribute("aria-pressed", "false");
  await page.keyboard.press("Control+End");
  await expect(
    page.getByRole("button", { name: "Auto-scroll", exact: true }),
  ).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("Shift+Tab");
  await expect(
    page.getByRole("button", { name: "Refresh logs", exact: true }),
  ).toBeFocused();
  await expect(output).not.toBeFocused();
});

test("refresh and service changes retain focus while responses arrive", async ({
  page,
}) => {
  await openLogs(page);
  const refresh = page.getByRole("button", {
    name: "Refresh logs",
    exact: true,
  });
  await page.evaluate(() => {
    window.workspaceFixture.delays.get_service_logs = 200;
  });
  await refresh.focus();
  await page.keyboard.press("Enter");
  await expect(refresh).toHaveAttribute("aria-disabled", "true");
  await expect(refresh).toBeFocused();
  await expect(refresh).toHaveAttribute("aria-disabled", "false");
  await expect(refresh).toBeFocused();
  const service = page.getByRole("combobox", {
    name: "Log service",
    exact: true,
  });
  await service.focus();
  await service.selectOption("api");
  await expect(service).toBeFocused();
  await expect(
    page.getByRole("region", { name: "API server log output", exact: true }),
  ).toBeVisible();
  await expect(service).toBeFocused();
});

test("removing the selected service returns focus to the page heading", async ({
  page,
}) => {
  await openLogs(page);
  await page.locator(".log-console").focus();
  await page.evaluate(async () => {
    window.workspaceFixture.projects[0].services = [];
    await window.emitProjectChange({
      version: 1,
      projectId: "atlas",
      kind: "updated",
    });
  });
  await expect(
    page.getByText("No service logs yet", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("heading", { name: "Logs", exact: true }),
  ).toBeFocused();
});

test("selecting log text pauses following and live append preserves the selection", async ({
  page,
}) => {
  const initial = Array.from({ length: 30 }, (_, index) => entry(index));
  await openLogs(page, snapshot(initial));
  await page
    .locator(".log-console pre")
    .first()
    .evaluate((node) => {
      const selection = window.getSelection();
      const range = document.createRange();
      range.selectNodeContents(node);
      selection?.removeAllRanges();
      selection?.addRange(range);
    });
  await expect(
    page.getByRole("button", { name: "Auto-scroll", exact: true }),
  ).toHaveAttribute("aria-pressed", "false");
  const selected = await page.evaluate(() => window.getSelection()?.toString());
  expect(selected?.trim()).toBe("Output 0");
  await publish(page, [...initial, entry(31)]);
  await expect(page.locator(".log-entry")).toHaveCount(31);
  expect(await page.evaluate(() => window.getSelection()?.toString())).toBe(
    selected,
  );
});

test("a full 500-entry window updates without losing search focus or growing rendered output", async ({
  page,
}) => {
  const initial = Array.from({ length: 500 }, (_, index) =>
    entry(index, `entry-${index} ` + "x".repeat(900) + "\n"),
  );
  await openLogs(page, snapshot(initial));
  const search = page.getByRole("searchbox", {
    name: "Search logs",
    exact: true,
  });
  await search.focus();
  for (let step = 1; step <= 3; step++) {
    await publish(
      page,
      Array.from({ length: 500 }, (_, index) =>
        entry(index + step, `entry-${index + step} ` + "x".repeat(900) + "\n"),
      ),
    );
    await expect(page.locator(".log-entry")).toHaveCount(500);
    await expect(search).toBeFocused();
    await expect(page.locator(".log-console pre").last()).toContainText(
      `entry-${499 + step}`,
    );
  }
  await search.fill("entry-502 ");
  await expect(page.locator(".log-entry")).toHaveCount(1);
  await expect(search).toBeFocused();
});

for (const theme of ["light", "dark"] as const) {
  for (const size of [
    { width: 1280, height: 800 },
    { width: 800, height: 600 },
    { width: 360, height: 640 },
  ]) {
    test(`ANSI output and controls remain accessible at ${size.width}x${size.height} in ${theme}`, async ({
      page,
    }) => {
      await page.emulateMedia({ colorScheme: theme });
      await page.setViewportSize(size);
      const colored = entry(1, "Server connected · فارسی · 日本語 🙂\n");
      colored.ansiStyles = [
        {
          start: 0,
          end: 16,
          style: { foreground: 2, bold: true, underline: false },
        },
      ];
      const error = entry(
        2,
        "Request failed: " + "long-unbroken-output".repeat(40) + "\n",
      );
      error.stream = "stderr";
      error.ansiStyles = [
        {
          start: 0,
          end: 14,
          style: { foreground: 1, bold: false, underline: true },
        },
      ];
      await openLogs(
        page,
        snapshot([colored, error, entry(3, "Read-only output continues.\n")]),
      );
      const output = page.locator(".log-console");
      await output.focus();
      await expect(output).toBeFocused();
      const geometry = await output.boundingBox();
      expect(geometry?.height).toBeGreaterThanOrEqual(160);
      expect(
        await page
          .locator(".workspace-content")
          .evaluate((node) => node.scrollWidth <= node.clientWidth),
      ).toBe(true);
      expect(
        await output.evaluate((node) => node.scrollWidth <= node.clientWidth),
      ).toBe(true);
      await page
        .getByRole("button", { name: "Auto-scroll", exact: true })
        .click();
      await output.evaluate((node) => {
        node.scrollTop = 0;
      });
      await page.locator(".workspace-content").evaluate((node) => {
        node.scrollTop = 0;
      });
      await page.screenshot({
        path: `.impeccable/review/hardened-logs-${theme}-${size.width}.png`,
        fullPage: true,
      });
      await output.scrollIntoViewIfNeeded();
      await page.screenshot({
        path: `.impeccable/review/hardened-console-${theme}-${size.width}.png`,
        fullPage: true,
      });
    });
  }

  test(`ANSI palette keeps readable contrast in ${theme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme });
    const entries = Array.from({ length: 16 }, (_, index) => {
      const value = entry(index, `ANSI color ${index}\n`);
      value.ansiStyles = [
        {
          start: 0,
          end: value.content.length,
          style: { foreground: index, bold: false, underline: false },
        },
      ];
      return value;
    });
    await openLogs(page, snapshot(entries));
    const ratios = await page.locator(".log-console").evaluate((node) => {
      function luminance(color: string) {
        const values = (color.match(/[\d.]+/g) ?? [])
          .slice(0, 3)
          .map(Number)
          .map((channel) => {
            const value = channel / 255;
            return value <= 0.04045
              ? value / 12.92
              : ((value + 0.055) / 1.055) ** 2.4;
          });
        return values[0] * 0.2126 + values[1] * 0.7152 + values[2] * 0.0722;
      }
      const background = luminance(getComputedStyle(node).backgroundColor);
      return [...node.querySelectorAll("[data-ansi-color]")].map((span) => {
        const foreground = luminance(getComputedStyle(span).color);
        return (
          (Math.max(foreground, background) + 0.05) /
          (Math.min(foreground, background) + 0.05)
        );
      });
    });
    expect(ratios).toHaveLength(16);
    for (const ratio of ratios) expect(ratio).toBeGreaterThanOrEqual(4.5);
  });
}
