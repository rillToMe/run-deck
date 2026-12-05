import { expect, test, type Page } from "@playwright/test";
import { fixtureProjects, installWorkspaceFixture } from "./workspaceFixture";
import type { ReadinessPolicy } from "../../src/services/tauri";
import type { ServiceRuntimeStatus } from "../../src/services/runtime";

function projects(policy: ReadinessPolicy = "health_check") {
  const values = structuredClone(fixtureProjects);
  values[0].services[1].healthCheck = {
    probe: { type: "tcp", host: "127.0.0.1", port: 8080 },
    intervalMs: 1000,
    timeoutMs: 500,
    retries: 1,
  };
  values[0].services[1].ports = [
    { host: "127.0.0.1", port: 8080 },
    { host: "::1", port: 9090 },
  ];
  values[0].services[1].readinessPolicy = policy;
  return values;
}

async function openDetail(page: Page) {
  await page.goto("/");
  await expect(
    page.getByRole("button", { name: "Refresh workspace" }),
  ).toBeEnabled();
  await expect
    .poll(() =>
      page.evaluate(() => window.workspaceFixture.runtimeListeners.length),
    )
    .toBe(1);
  await page.getByRole("button", { name: "View service API server" }).click();
  return page.getByRole("region", { name: "Service details" });
}

async function edit(page: Page) {
  await page.getByRole("button", { name: "Edit service", exact: true }).click();
  return page.getByRole("dialog", { name: "Edit service", exact: true });
}

async function publish(page: Page, patch: Partial<ServiceRuntimeStatus>) {
  await page.evaluate(async (patch) => {
    const runtime = window.workspaceFixture.runtimes.atlas;
    const service = runtime.services.find(
      (service) => service.serviceId === "api",
    )!;
    Object.assign(service, patch);
    service.canStart =
      service.state === "stopped" || service.state === "failed";
    service.canStop = service.state !== "stopped";
    service.canRestart =
      service.state === "running" || service.state === "failed";
    runtime.canEditConfiguration = service.state === "stopped";
    runtime.canStopAll = service.state !== "stopped";
    runtime.revision = (BigInt(runtime.revision) + 1n).toString();
    await window.emitRuntimeChange(runtime.revision);
  }, patch);
}

for (const policy of ["process_running", "health_check"] as const) {
  test(`configure ${policy} readiness, preserve declared ports on edit, and clear startup settings`, async ({
    page,
  }) => {
    await installWorkspaceFixture(page, { projects: projects(policy) });
    await openDetail(page);
    let dialog = await edit(page);
    await expect(
      dialog.getByRole("combobox", { name: "Readiness policy" }),
    ).toHaveValue(policy);
    await expect(
      dialog.getByRole("textbox", { name: "Listen address 1" }),
    ).toHaveValue("127.0.0.1");
    await expect(
      dialog.getByRole("textbox", { name: "Listen address 2" }),
    ).toHaveValue("::1");
    await dialog
      .getByRole("textbox", { name: "Service name" })
      .fill("Renamed API");
    await dialog
      .getByRole("button", { name: "Save service", exact: true })
      .click();
    await expect(dialog).not.toBeVisible();
    const saved = await page.evaluate(
      () => window.workspaceFixture.projects[0].services[1],
    );
    expect(saved.ports).toEqual(projects(policy)[0].services[1].ports);
    expect(saved.readinessPolicy).toBe(policy);
    dialog = await edit(page);
    await dialog
      .getByRole("button", { name: "Remove TCP port 2", exact: true })
      .click();
    await dialog
      .getByRole("button", { name: "Remove TCP port 1", exact: true })
      .click();
    await dialog
      .getByRole("combobox", { name: "Readiness policy" })
      .selectOption("not_checked");
    await dialog
      .getByRole("button", { name: "Save service", exact: true })
      .click();
    await expect(dialog).not.toBeVisible();
    const cleared = await page.evaluate(
      () => window.workspaceFixture.projects[0].services[1],
    );
    expect(cleared.ports).toBeUndefined();
    expect(cleared.readinessPolicy).toBeUndefined();
    expect(cleared.healthCheck).toEqual(saved.healthCheck);
    expect(
      await page.evaluate(() =>
        window.workspaceFixture.calls.filter(
          (call) => call.command === "control_project",
        ),
      ),
    ).toEqual([]);
  });
}

test("TCP port fields reject invalid addresses, zero ports, and duplicate declarations before writing", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openDetail(page);
  const dialog = await edit(page);
  await dialog
    .getByRole("button", { name: "Add TCP port", exact: true })
    .click();
  await dialog
    .getByRole("textbox", { name: "Listen address 1" })
    .fill("localhost");
  await dialog
    .getByRole("spinbutton", { name: "TCP port 1", exact: true })
    .fill("0");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(
    dialog.getByRole("textbox", { name: "Listen address 1" }),
  ).toBeFocused();
  await expect(dialog.locator("[aria-invalid='true']")).toHaveCount(2);
  await dialog
    .getByRole("textbox", { name: "Listen address 1" })
    .fill("127.0.0.1");
  await dialog
    .getByRole("spinbutton", { name: "TCP port 1", exact: true })
    .fill("8080");
  await dialog
    .getByRole("button", { name: "Add TCP port", exact: true })
    .click();
  await dialog
    .getByRole("spinbutton", { name: "TCP port 2", exact: true })
    .fill("8080");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(
    dialog.getByText("Declare each TCP address only once."),
  ).toBeVisible();
  expect(
    await page.evaluate(() =>
      window.workspaceFixture.calls.filter(
        (call) => call.command === "update_project",
      ),
    ),
  ).toEqual([]);
  await dialog
    .getByRole("spinbutton", { name: "TCP port 2", exact: true })
    .fill("9090");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(dialog).not.toBeVisible();
});

test("removing a health check requires an explicit replacement readiness policy", async ({
  page,
}) => {
  await installWorkspaceFixture(page, { projects: projects() });
  await openDetail(page);
  const dialog = await edit(page);
  await dialog
    .getByRole("combobox", { name: "Health check", exact: true })
    .selectOption("none");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(
    dialog.getByRole("combobox", { name: "Readiness policy" }),
  ).toBeFocused();
  await expect(
    dialog.getByText("Choose a health check or use another readiness policy."),
  ).toBeVisible();
  expect(
    await page.evaluate(() =>
      window.workspaceFixture.calls.filter(
        (call) => call.command === "update_project",
      ),
    ),
  ).toEqual([]);
  await dialog
    .getByRole("combobox", { name: "Readiness policy" })
    .selectOption("process_running");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(dialog).not.toBeVisible();
});

test("readiness follows core events independently of process and health without moving focus", async ({
  page,
}) => {
  await installWorkspaceFixture(page, { projects: projects() });
  const detail = await openDetail(page);
  const property = detail
    .locator(".service-properties > div")
    .filter({ has: page.locator("dt", { hasText: /^Readiness$/ }) });
  const close = detail.getByRole("button", { name: "Close service details" });
  await close.focus();
  for (const [readiness, label] of [
    ["waiting", "Waiting for readiness"],
    ["ready", "Ready"],
    ["not_ready", "Not ready"],
    ["ready", "Ready"],
  ] as const) {
    await publish(page, {
      state: "running",
      readiness,
      processId: 4210,
      health: {
        state: "healthy",
        checkedAtUnixMs: 1735689600000,
        consecutiveFailures: 0,
        issue: null,
      },
    });
    await expect(property.getByText(label, { exact: true })).toBeVisible();
    await expect(detail.getByText("Running", { exact: true })).toBeVisible();
    await expect(detail.getByText("Healthy", { exact: true })).toBeVisible();
    await expect(close).toBeFocused();
  }
  await publish(page, {
    state: "stopped",
    readiness: "not_ready",
    processId: null,
  });
  await expect(property.getByText("Not ready", { exact: true })).toBeVisible();
  await expect(detail.getByText("Stopped", { exact: true })).toBeVisible();
});

test("port conflict identifies the address and waits for user action before retrying", async ({
  page,
}) => {
  await installWorkspaceFixture(page, { projects: projects() });
  const detail = await openDetail(page);
  await publish(page, {
    state: "failed",
    readiness: "not_ready",
    portConflict: { host: "::1", port: 9090 },
    lastError: {
      serviceId: "api",
      code: "port_conflict",
      message: "A configured port is already in use.",
    },
  });
  await expect(
    detail.getByText("Conflicting TCP address:", { exact: false }),
  ).toContainText("[::1]:9090");
  await expect(detail).toContainText("A configured port is already in use.");
  expect(
    await page.evaluate(() =>
      window.workspaceFixture.calls.filter(
        (call) => call.command === "control_project",
      ),
    ),
  ).toEqual([]);
  await publish(page, {
    state: "running",
    readiness: "ready",
    portConflict: null,
    lastError: null,
  });
  await expect(
    detail.getByText("Conflicting TCP address:", { exact: false }),
  ).toHaveCount(0);
});

test("failed save keeps declared ports and readiness values available for retry", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    projects: projects(),
    failures: { update_project: { remaining: 1, code: "persistence_failure" } },
  });
  await openDetail(page);
  const dialog = await edit(page);
  await dialog
    .getByRole("spinbutton", { name: "TCP port 1", exact: true })
    .fill("8181");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(dialog.getByRole("alert")).toContainText(
    "Could not save service",
  );
  await expect(
    dialog.getByRole("spinbutton", { name: "TCP port 1", exact: true }),
  ).toHaveValue("8181");
  await expect(
    dialog.getByRole("combobox", { name: "Readiness policy" }),
  ).toHaveValue("health_check");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(dialog).not.toBeVisible();
});

for (const theme of ["light", "dark"] as const) {
  for (const size of [
    { width: 1280, height: 800 },
    { width: 800, height: 600 },
    { width: 360, height: 640 },
  ]) {
    test(`startup settings and port errors fit ${size.width}px in ${theme}`, async ({
      page,
    }) => {
      await page.setViewportSize(size);
      await page.emulateMedia({ colorScheme: theme });
      await installWorkspaceFixture(page, { projects: projects() });
      const detail = await openDetail(page);
      await publish(page, {
        state: "failed",
        readiness: "not_ready",
        portConflict: { host: "::1", port: 9090 },
        lastError: {
          serviceId: "api",
          code: "port_conflict",
          message: "A configured port is already in use.",
        },
      });
      await detail
        .getByText("Conflicting TCP address:", { exact: false })
        .scrollIntoViewIfNeeded();
      expect(
        await detail.evaluate((node) => node.scrollWidth <= node.clientWidth),
      ).toBe(true);
      await page.screenshot({
        path: `.impeccable/review/startup-error-${theme}-${size.width}.png`,
      });
      await publish(page, {
        state: "stopped",
        readiness: "not_ready",
        portConflict: null,
        lastError: null,
      });
      const dialog = await edit(page);
      await dialog
        .getByRole("combobox", { name: "Readiness policy" })
        .scrollIntoViewIfNeeded();
      expect(
        await dialog.evaluate((node) => node.scrollWidth <= node.clientWidth),
      ).toBe(true);
      await page.screenshot({
        path: `.impeccable/review/startup-form-${theme}-${size.width}.png`,
      });
      await dialog
        .getByRole("button", { name: "Add TCP port", exact: true })
        .focus();
      await page.keyboard.press("Tab");
      await expect(
        dialog.getByRole("button", { name: "Cancel", exact: true }),
      ).toBeFocused();
      await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
      await expect(
        page.getByRole("button", { name: "Edit service", exact: true }),
      ).toBeFocused();
    });
  }
}
