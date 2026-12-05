import { expect, test, type Page } from "@playwright/test";
import { fixtureProjects, installWorkspaceFixture } from "./workspaceFixture";
import type { HealthCheck } from "../../src/services/tauri";
import type { HealthSnapshot } from "../../src/services/runtime";

const httpCheck: HealthCheck = {
  probe: {
    type: "http",
    host: "::1",
    port: 9090,
    path: "/health/live",
    https: true,
    expectedStatus: 204,
  },
  intervalMs: 1000,
  timeoutMs: 500,
  retries: 1,
};

function configuredProjects() {
  const projects = structuredClone(fixtureProjects);
  projects[0].services[1].healthCheck = structuredClone(httpCheck);
  return projects;
}

async function openDetail(page: Page) {
  await page.goto("/");
  await expect(
    page.getByRole("button", { name: "Refresh workspace" }),
  ).toBeEnabled();
  await page.getByRole("button", { name: "View service API server" }).click();
  return page.getByRole("region", { name: "Service details" });
}

async function editService(page: Page) {
  await page.getByRole("button", { name: "Edit service", exact: true }).click();
  return page.getByRole("dialog", { name: "Edit service", exact: true });
}

for (const type of ["process_alive", "tcp", "http"] as const) {
  test(`configure ${type}, preserve it during edits, and remove it without executing a service`, async ({
    page,
  }) => {
    await installWorkspaceFixture(page);
    await openDetail(page);
    let dialog = await editService(page);
    await dialog
      .getByRole("combobox", { name: "Health check", exact: true })
      .selectOption(type);
    await dialog
      .getByRole("spinbutton", { name: "Check interval (ms)" })
      .fill("1000");
    await dialog
      .getByRole("spinbutton", { name: "Check timeout (ms)" })
      .fill("500");
    await dialog.getByRole("spinbutton", { name: "Failure retries" }).fill("1");
    if (type !== "process_alive") {
      await dialog.getByRole("textbox", { name: "Health host" }).fill("::1");
      await dialog
        .getByRole("spinbutton", { name: "Health port" })
        .fill("9090");
    }
    if (type === "http") {
      await dialog
        .getByRole("textbox", { name: "Health path" })
        .fill("/health/live");
      await dialog
        .getByRole("combobox", { name: "Health protocol" })
        .selectOption("https");
      await dialog
        .getByRole("spinbutton", { name: "Expected HTTP status" })
        .fill("204");
    }
    await dialog
      .getByRole("button", { name: "Save service", exact: true })
      .click();
    await expect(dialog).not.toBeVisible();
    const check: HealthCheck = {
      ...httpCheck,
      probe:
        type === "process_alive"
          ? { type }
          : type === "tcp"
            ? { type, host: "::1", port: 9090 }
            : httpCheck.probe,
    };
    expect(
      await page.evaluate(
        () => window.workspaceFixture.projects[0].services[1].healthCheck,
      ),
    ).toEqual(check);
    dialog = await editService(page);
    await expect(
      dialog.getByRole("combobox", { name: "Health check", exact: true }),
    ).toHaveValue(type);
    await expect(
      dialog.getByRole("spinbutton", { name: "Check interval (ms)" }),
    ).toHaveValue("1000");
    await dialog
      .getByRole("textbox", { name: "Service name" })
      .fill("Renamed API");
    await dialog
      .getByRole("button", { name: "Save service", exact: true })
      .click();
    await expect(dialog).not.toBeVisible();
    expect(
      await page.evaluate(
        () => window.workspaceFixture.projects[0].services[1].healthCheck,
      ),
    ).toEqual(check);
    dialog = await editService(page);
    await dialog
      .getByRole("combobox", { name: "Health check", exact: true })
      .selectOption("none");
    await expect(
      dialog.getByRole("spinbutton", { name: "Check interval (ms)" }),
    ).toHaveCount(0);
    await dialog
      .getByRole("button", { name: "Save service", exact: true })
      .click();
    await expect(dialog).not.toBeVisible();
    expect(
      await page.evaluate(
        () => window.workspaceFixture.projects[0].services[1].healthCheck,
      ),
    ).toBeUndefined();
    expect(
      await page.evaluate(() =>
        window.workspaceFixture.calls.filter(
          (call) => call.command === "control_project",
        ),
      ),
    ).toEqual([]);
  });
}

test("invalid health targets and limits block writes and focus the first invalid field", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openDetail(page);
  const dialog = await editService(page);
  await dialog
    .getByRole("combobox", { name: "Health check", exact: true })
    .selectOption("http");
  await dialog
    .getByRole("textbox", { name: "Health host" })
    .fill("http://user:secret@localhost");
  await dialog.getByRole("spinbutton", { name: "Health port" }).fill("0");
  await dialog
    .getByRole("textbox", { name: "Health path" })
    .fill("/health?token=private");
  await dialog
    .getByRole("spinbutton", { name: "Expected HTTP status" })
    .fill("199");
  await dialog
    .getByRole("spinbutton", { name: "Check interval (ms)" })
    .fill("99");
  await dialog
    .getByRole("spinbutton", { name: "Check timeout (ms)" })
    .fill("0");
  await dialog.getByRole("spinbutton", { name: "Failure retries" }).fill("11");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(
    dialog.getByRole("textbox", { name: "Health host" }),
  ).toBeFocused();
  await expect(dialog.locator("[aria-invalid='true']")).toHaveCount(7);
  expect(
    await page.evaluate(() =>
      window.workspaceFixture.calls.filter(
        (call) => call.command === "update_project",
      ),
    ),
  ).toEqual([]);
  await dialog.getByRole("textbox", { name: "Health host" }).fill("127.0.0.1");
  await dialog.getByRole("spinbutton", { name: "Health port" }).fill("8080");
  await dialog.getByRole("textbox", { name: "Health path" }).fill("/health");
  await dialog
    .getByRole("spinbutton", { name: "Expected HTTP status" })
    .fill("200");
  await dialog
    .getByRole("spinbutton", { name: "Check interval (ms)" })
    .fill("100");
  await dialog
    .getByRole("spinbutton", { name: "Check timeout (ms)" })
    .fill("10");
  await dialog.getByRole("spinbutton", { name: "Failure retries" }).fill("0");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(dialog).not.toBeVisible();
});

async function publishHealth(page: Page, health: HealthSnapshot) {
  await page.evaluate(async (health) => {
    const runtime = window.workspaceFixture.runtimes.atlas;
    const service = runtime.services.find(
      (service) => service.serviceId === "api",
    )!;
    Object.assign(service, { state: "running", processId: 4210, health });
    runtime.revision = (BigInt(runtime.revision) + 1n).toString();
    await window.emitRuntimeChange(runtime.revision);
  }, health);
}

test("core health updates keep process state, readiness, and keyboard focus separate", async ({
  page,
}) => {
  await installWorkspaceFixture(page, { projects: configuredProjects() });
  const detail = await openDetail(page);
  await expect(detail.getByText("Unknown", { exact: true })).toBeVisible();
  await expect(
    detail.getByText("Checks run while the service is running.", {
      exact: true,
    }),
  ).toBeVisible();
  const close = detail.getByRole("button", { name: "Close service details" });
  await close.focus();
  for (const state of ["degraded", "unhealthy", "healthy"] as const) {
    await publishHealth(page, {
      state,
      checkedAtUnixMs: 1735689600000,
      consecutiveFailures:
        state === "healthy" ? 0 : state === "degraded" ? 1 : 2,
      issue: state === "healthy" ? null : "unexpected_http_status",
    });
    await expect(
      detail.getByText(state[0].toUpperCase() + state.slice(1), {
        exact: true,
      }),
    ).toBeVisible();
    await expect(detail.getByText("Running", { exact: true })).toBeVisible();
    await expect(
      detail.getByText("Not checked", { exact: true }),
    ).toBeVisible();
    await expect(detail.getByText("4210", { exact: true })).toBeVisible();
    await expect(close).toBeFocused();
  }
  await expect(
    detail.getByRole("region", { name: "Health monitoring" }),
  ).not.toContainText("unexpected HTTP status");
  await expect(detail.locator("time")).toHaveAttribute(
    "datetime",
    "2025-01-01T00:00:00.000Z",
  );
});

for (const theme of ["light", "dark"] as const) {
  for (const size of [
    { width: 1280, height: 800 },
    { width: 800, height: 600 },
    { width: 360, height: 640 },
  ]) {
    test(`health form and details fit ${size.width}px in ${theme} theme`, async ({
      page,
    }) => {
      await page.setViewportSize(size);
      await page.emulateMedia({ colorScheme: theme });
      await installWorkspaceFixture(page, { projects: configuredProjects() });
      const detail = await openDetail(page);
      await publishHealth(page, {
        state: "unhealthy",
        checkedAtUnixMs: 1735689600000,
        consecutiveFailures: 3,
        issue: "timeout",
      });
      await expect(
        detail.getByText("Unhealthy", { exact: true }),
      ).toBeVisible();
      await detail
        .getByRole("region", { name: "Health monitoring" })
        .scrollIntoViewIfNeeded();
      expect(
        await detail.evaluate((node) => node.scrollWidth <= node.clientWidth),
      ).toBe(true);
      await page.screenshot({
        path: `.impeccable/review/health-details-${theme}-${size.width}.png`,
      });
      const dialog = await editService(page);
      const health = dialog.getByRole("group", { name: "Health monitoring" });
      await health
        .getByRole("combobox", { name: "Health check", exact: true })
        .scrollIntoViewIfNeeded();
      expect(
        await dialog.evaluate((node) => node.scrollWidth <= node.clientWidth),
      ).toBe(true);
      await page.screenshot({
        path: `.impeccable/review/health-form-${theme}-${size.width}.png`,
      });
      await dialog.getByRole("spinbutton", { name: "Failure retries" }).focus();
      await page.keyboard.press("Tab");
      await expect(dialog).toBeVisible();
      await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
      await expect(
        page.getByRole("button", { name: "Edit service", exact: true }),
      ).toBeFocused();
    });
  }
}
