import { expect, test, type Page } from "@playwright/test";
import { installWorkspaceFixture } from "./workspaceFixture";
import type {
  ProjectRuntimeStatus,
  RuntimeAction,
} from "../../src/services/runtime";

async function openWorkspace(page: Page) {
  await page.goto("/");
  await expect(
    page.getByRole("button", { name: "Run All", exact: true }),
  ).toBeEnabled();
  await expect
    .poll(() =>
      page.evaluate(() => window.workspaceFixture.runtimeListeners.length),
    )
    .toBe(1);
}

async function publish(
  page: Page,
  patch: Partial<ProjectRuntimeStatus>,
  service?: {
    id: string;
    state: "stopped" | "starting" | "running" | "stopping" | "failed";
    processId?: number | null;
  },
) {
  await page.evaluate(
    async ({ patch, service }) => {
      const status = window.workspaceFixture.runtimes.atlas;
      Object.assign(status, patch);
      status.revision = (BigInt(status.revision) + 1n).toString();
      if (service) {
        const row = status.services.find(
          (item) => item.serviceId === service.id,
        )!;
        Object.assign(row, {
          state: service.state,
          processId: service.processId ?? null,
          canStart: service.state === "stopped" || service.state === "failed",
          canStop: service.state !== "stopped",
          canRestart: service.state === "running" || service.state === "failed",
        });
      }
      await window.emitRuntimeChange(status.revision);
    },
    { patch, service },
  );
}

async function controls(page: Page) {
  await page.getByRole("button", { name: "View service Database" }).click();
  return page.getByRole("region", { name: "Service details" });
}

test("individual controls send registered IDs without inventing state or duplicating pending requests", async ({
  page,
}) => {
  await installWorkspaceFixture(page, { delays: { control_project: 400 } });
  await openWorkspace(page);
  const detail = await controls(page);
  const start = detail.getByRole("button", { name: "Start", exact: true });
  await expect(start).toBeEnabled();
  await expect(
    detail.getByRole("button", { name: "Stop", exact: true }),
  ).toBeDisabled();
  await expect(
    detail.getByRole("button", { name: "Restart", exact: true }),
  ).toBeDisabled();
  await start.click();
  await expect(start).toBeDisabled();
  await page.keyboard.press("Enter");
  await expect(detail.getByText("Stopped", { exact: true })).toBeVisible();
  await expect(start).toBeEnabled();
  const calls = await page.evaluate(() =>
    window.workspaceFixture.calls.filter(
      (call) => call.command === "control_project",
    ),
  );
  expect(calls).toEqual([
    {
      command: "control_project",
      args: { projectId: "atlas", action: "start", serviceId: "database" },
    },
  ]);
});

test("runtime events update process state, PID, controls, and failed counts while keeping readiness separate", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  await publish(
    page,
    { canRunAll: false, canStopAll: true, canEditConfiguration: false },
    { id: "database", state: "running", processId: 4210 },
  );
  await expect(
    page
      .locator(".workspace-metrics > div")
      .filter({ hasText: "Active services" })
      .locator("dd"),
  ).toHaveText("1");
  const detail = await controls(page);
  await expect(detail.getByText("Running", { exact: true })).toBeVisible();
  await expect(detail.getByText("4210", { exact: true })).toBeVisible();
  await expect(detail.getByText("Not checked", { exact: true })).toBeVisible();
  await expect(
    detail.getByRole("button", { name: "Start", exact: true }),
  ).toBeDisabled();
  await expect(
    detail.getByRole("button", { name: "Stop", exact: true }),
  ).toBeEnabled();
  await expect(
    detail.getByRole("button", { name: "Edit service", exact: true }),
  ).toBeDisabled();
  await page.evaluate(() => {
    const service = window.workspaceFixture.runtimes.atlas.services[0];
    service.lastExit = { code: 7, success: false };
    service.lastError = {
      serviceId: "database",
      code: "process_failed",
      message: "Process failed safely.",
    };
  });
  await publish(page, { canRunAll: true }, { id: "database", state: "failed" });
  await expect(detail.getByText("Failed", { exact: true })).toBeVisible();
  await expect(
    detail.getByText("Failed (code 7)", { exact: true }),
  ).toBeVisible();
  await expect(detail.getByText("4210", { exact: true })).toHaveCount(0);
  await expect(
    detail.getByText("Process failed safely.", { exact: true }),
  ).toBeVisible();
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Dashboard", exact: true })
    .click();
  await expect(
    page
      .locator(".workspace-metrics > div")
      .filter({ hasText: "Failed services" })
      .locator("dd"),
  ).toHaveText("1");
});

test("Run All and Stop All use core capabilities and Stop All remains available during startup", async ({
  page,
}) => {
  await installWorkspaceFixture(page, { delays: { control_project: 350 } });
  await openWorkspace(page);
  await page.getByRole("button", { name: "Run All", exact: true }).click();
  await publish(
    page,
    {
      operation: { action: "run_all", serviceId: null },
      canRunAll: false,
      canStopAll: true,
      canEditConfiguration: false,
    },
    { id: "database", state: "starting" },
  );
  await expect(
    page.getByText("Run All in progress…", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Run All", exact: true }),
  ).toBeDisabled();
  await page.getByRole("button", { name: "Stop All", exact: true }).click();
  await publish(
    page,
    {
      operation: null,
      canRunAll: true,
      canStopAll: false,
      canEditConfiguration: true,
      lastResult: { action: "stop_all", outcome: "succeeded", issues: [] },
    },
    { id: "database", state: "stopped" },
  );
  await expect(
    page.getByText("Stop All completed", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Run All", exact: true }),
  ).toBeEnabled();
  const calls = await page.evaluate(() =>
    window.workspaceFixture.calls
      .filter((call) => call.command === "control_project")
      .map((call) => call.args),
  );
  expect(calls).toEqual([
    { projectId: "atlas", action: "run_all", serviceId: null },
    { projectId: "atlas", action: "stop_all", serviceId: null },
  ]);
});

test("backend capabilities can disable start even for stopped services", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  await page.evaluate(() => {
    window.workspaceFixture.runtimes.atlas.services[0].canStart = false;
  });
  await publish(page, { canRunAll: false });
  const detail = await controls(page);
  await expect(detail.getByText("Stopped", { exact: true })).toBeVisible();
  await expect(
    detail.getByRole("button", { name: "Start", exact: true }),
  ).toBeDisabled();
  await expect(
    page.getByRole("button", { name: "Run All", exact: true }),
  ).toBeDisabled();
});

test("partial shutdown preserves retry controls and displays affected service errors as text", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  await publish(
    page,
    {
      canRunAll: false,
      canStopAll: true,
      canEditConfiguration: false,
      lastResult: {
        action: "stop_all",
        outcome: "partial",
        issues: [
          {
            serviceId: "database",
            code: "timeout",
            message: "<script>untrusted</script> cleanup timed out",
          },
        ],
      },
    },
    { id: "database", state: "failed" },
  );
  await expect(page.getByRole("alert")).toContainText(
    "Stop All partially completed",
  );
  await expect(page.getByRole("alert")).toContainText(
    "Database: <script>untrusted</script> cleanup timed out",
  );
  await expect(
    page.getByRole("button", { name: "Stop All", exact: true }),
  ).toBeEnabled();
  await expect(
    page.locator("script").filter({ hasText: "untrusted" }),
  ).toHaveCount(0);
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Projects", exact: true })
    .click();
  await expect(
    page.getByRole("button", { name: "Edit project", exact: true }),
  ).toBeDisabled();
  await expect(
    page.getByRole("button", { name: "Remove project", exact: true }),
  ).toBeDisabled();
});

test("operation failures keep real state and permit a safe retry", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    failures: { control_project: { remaining: 1, code: "runtime_busy" } },
  });
  await openWorkspace(page);
  const detail = await controls(page);
  await detail.getByRole("button", { name: "Start", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText("already running");
  await expect(detail.getByText("Stopped", { exact: true })).toBeVisible();
  await expect(
    detail.getByRole("button", { name: "Start", exact: true }),
  ).toBeEnabled();
  await detail.getByRole("button", { name: "Start", exact: true }).click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          window.workspaceFixture.calls.filter(
            (call) => call.command === "control_project",
          ).length,
      ),
    )
    .toBe(2);
});

test("switching projects ignores a late runtime response from the previous project", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    delays: { "get_project_runtime:atlas": 500 },
  });
  await page.goto("/");
  await expect
    .poll(() =>
      page.evaluate(() =>
        window.workspaceFixture.calls.some(
          (call) => call.command === "get_project_runtime",
        ),
      ),
    )
    .toBe(true);
  await page
    .getByRole("combobox", { name: "Project", exact: true })
    .selectOption("beacon");
  await expect(
    page.getByRole("heading", { name: "Beacon workspace", exact: true }),
  ).toBeVisible();
  await page.waitForTimeout(650);
  await expect(
    page.getByRole("button", { name: "Run All", exact: true }),
  ).toBeDisabled();
  await expect(
    page.getByRole("heading", { name: "Atlas workspace", exact: true }),
  ).toHaveCount(0);
});

test("failed state loading disables execution until authoritative state can be refreshed", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    failures: {
      get_project_runtime: { remaining: 10, code: "persistence_failure" },
    },
  });
  await page.goto("/");
  await expect(
    page.getByText("Service state or operation unavailable", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Run All", exact: true }),
  ).toBeDisabled();
  await page.evaluate(() => {
    window.workspaceFixture.failures.get_project_runtime.remaining = 0;
  });
  await page.getByRole("button", { name: "Refresh service state" }).click();
  await expect(
    page.getByRole("button", { name: "Run All", exact: true }),
  ).toBeEnabled();
});

for (const action of ["stop", "restart"] as RuntimeAction[]) {
  test(`${action} sends the selected service ID through the typed boundary`, async ({
    page,
  }) => {
    await installWorkspaceFixture(page);
    await openWorkspace(page);
    await publish(
      page,
      { canStopAll: true, canEditConfiguration: false },
      { id: "database", state: "running", processId: 888 },
    );
    const detail = await controls(page);
    await detail
      .getByRole("button", {
        name: action === "stop" ? "Stop" : "Restart",
        exact: true,
      })
      .click();
    await expect
      .poll(() =>
        page.evaluate(() =>
          window.workspaceFixture.calls
            .filter((call) => call.command === "control_project")
            .map((call) => call.args),
        ),
      )
      .toEqual([{ projectId: "atlas", action, serviceId: "database" }]);
  });
}

test("a delayed old snapshot cannot replace a newer control result", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  const detail = await controls(page);
  const before = await page.evaluate(
    () =>
      window.workspaceFixture.calls.filter(
        (call) => call.command === "get_project_runtime",
      ).length,
  );
  await page.evaluate(async () => {
    window.workspaceFixture.delays["get_project_runtime:atlas"] = 450;
    await window.emitRuntimeChange("0");
  });
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          window.workspaceFixture.calls.filter(
            (call) => call.command === "get_project_runtime",
          ).length,
      ),
    )
    .toBeGreaterThan(before);
  await page.evaluate(() => {
    const status = window.workspaceFixture.runtimes.atlas;
    status.revision = "10";
    status.canStopAll = true;
    status.canEditConfiguration = false;
    Object.assign(status.services[0], {
      state: "running",
      processId: 9541,
      canStart: false,
      canStop: true,
      canRestart: true,
    });
  });
  await detail.getByRole("button", { name: "Start", exact: true }).click();
  await expect(detail.getByText("Running", { exact: true })).toBeVisible();
  await page.waitForTimeout(550);
  await expect(detail.getByText("Running", { exact: true })).toBeVisible();
  await expect(detail.getByText("9541", { exact: true })).toBeVisible();
  await expect(
    detail.getByRole("button", { name: "Start", exact: true }),
  ).toBeDisabled();
});

test("runtime event registration can reconnect without leaking listeners", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    failures: {
      "plugin:event|listen:devdeck://runtime-changed": {
        remaining: 5,
        code: "persistence_failure",
      },
    },
  });
  await page.goto("/");
  await expect(
    page.getByText("Live service updates unavailable", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Run All", exact: true }),
  ).toBeEnabled();
  await page.evaluate(() => {
    window.workspaceFixture.failures[
      "plugin:event|listen:devdeck://runtime-changed"
    ].remaining = 0;
  });
  await page.getByRole("button", { name: "Reconnect service updates" }).click();
  await expect(
    page.getByText("Live service updates unavailable", { exact: true }),
  ).toHaveCount(0);
  await expect
    .poll(() =>
      page.evaluate(() => window.workspaceFixture.runtimeListeners.length),
    )
    .toBe(1);
  await page
    .getByRole("combobox", { name: "Project", exact: true })
    .selectOption("beacon");
  await expect(
    page.getByRole("heading", { name: "Beacon workspace", exact: true }),
  ).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(() => window.workspaceFixture.runtimeListeners.length),
    )
    .toBe(1);
});

for (const width of [1280, 800, 360]) {
  test(`running controls and partial errors remain usable at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 640 });
    await installWorkspaceFixture(page);
    await openWorkspace(page);
    await publish(
      page,
      {
        canStopAll: true,
        canEditConfiguration: false,
        lastResult: {
          action: "run_all",
          outcome: "partial",
          issues: [
            {
              serviceId: "api",
              code: "unsupported",
              message:
                "Credential references require a provider that is not available yet.",
            },
          ],
        },
      },
      { id: "database", state: "running", processId: 4210 },
    );
    const detail = await controls(page);
    const restart = detail.getByRole("button", {
      name: "Restart",
      exact: true,
    });
    await expect(restart).toBeEnabled();
    await restart.focus();
    await expect(restart).toBeFocused();
    for (const selector of [".workspace-content", ".service-detail"]) {
      expect(
        await page
          .locator(selector)
          .evaluate((element) => element.scrollWidth <= element.clientWidth),
      ).toBe(true);
    }
  });
}
