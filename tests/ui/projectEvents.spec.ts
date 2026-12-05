import { expect, test, type Page } from "@playwright/test";
import { installWorkspaceFixture } from "./workspaceFixture";

async function openWorkspace(page: Page) {
  await page.goto("/");
  await expect(
    page.getByRole("heading", { name: "Atlas workspace", exact: true }),
  ).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => window.workspaceFixture.listeners.length))
    .toBe(1);
  await expect(
    page.getByRole("button", { name: "Run All", exact: true }),
  ).toBeEnabled();
}

test("project loading remains available while event registration is pending", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    delays: { "plugin:event|listen": 10_000 },
  });
  await page.goto("/");
  await expect(
    page.getByRole("heading", { name: "Atlas workspace", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "New project", exact: true }),
  ).toBeEnabled();
  const calls = await page.evaluate(() =>
    window.workspaceFixture.eventCalls
      .filter((call) => call.args.event === "devdeck://project-changed")
      .map((call) => call.command),
  );
  expect(
    calls.filter((command) => command === "plugin:event|unlisten"),
  ).toHaveLength(0);
});

test("project changes refresh canonical configuration and keep the selected project", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  await page.evaluate(async () => {
    window.workspaceFixture.projects[0].name = "Changed in core";
    await window.emitProjectChange({
      version: 1,
      projectId: "atlas",
      kind: "updated",
    });
  });
  await expect(
    page.getByRole("heading", { name: "Changed in core", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("combobox", { name: "Project", exact: true }),
  ).toHaveValue("atlas");
  await expect(
    page.getByRole("button", { name: "View service API server" }),
  ).toBeVisible();
});

test("removing a selected project through a core event selects a remaining project", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  await page.evaluate(async () => {
    window.workspaceFixture.projects = window.workspaceFixture.projects.filter(
      (project) => project.id !== "atlas",
    );
    await window.emitProjectChange({
      version: 1,
      projectId: "atlas",
      kind: "removed",
    });
  });
  await expect(
    page.getByRole("heading", { name: "Beacon workspace", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("combobox", { name: "Project", exact: true }),
  ).toHaveValue("beacon");
  await expect(
    page.getByRole("heading", { name: "Atlas workspace", exact: true }),
  ).toHaveCount(0);
});

test("changes received during a write are refreshed after the write completes", async ({
  page,
}) => {
  await installWorkspaceFixture(page, { delays: { create_project: 400 } });
  await openWorkspace(page);
  await page.getByRole("button", { name: "New project", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "New project", exact: true });
  await dialog
    .getByRole("textbox", { name: "Project name" })
    .fill("New project");
  await dialog
    .getByRole("textbox", { name: "Root directory" })
    .fill("/workspaces/new");
  await dialog
    .getByRole("button", { name: "Create project", exact: true })
    .click();
  await expect(
    dialog.getByRole("button", { name: "Create project", exact: true }),
  ).toBeDisabled();
  await page.evaluate(async () => {
    window.workspaceFixture.projects.find(
      (project) => project.id === "beacon",
    )!.name = "Changed during save";
    await window.emitProjectChange({
      version: 1,
      projectId: "beacon",
      kind: "updated",
    });
  });
  await expect(dialog).not.toBeVisible();
  await expect(
    page.getByRole("heading", { name: "New project", exact: true }),
  ).toBeVisible();
  await expect(
    page
      .getByRole("combobox", { name: "Project", exact: true })
      .getByRole("option", { name: "Changed during save" }),
  ).toHaveCount(1);
});

test("failed event registration leaves CRUD available and can reconnect without duplicate listeners", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    failures: {
      "plugin:event|listen": { remaining: 2, code: "persistence_failure" },
    },
  });
  await page.goto("/");
  await expect(
    page.getByText("Automatic project updates unavailable", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("heading", { name: "Atlas workspace", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "New project", exact: true }),
  ).toBeEnabled();
  await page.getByRole("button", { name: "Reconnect updates" }).click();
  await expect(
    page.getByText("Automatic project updates unavailable", { exact: true }),
  ).toHaveCount(0);
  await expect
    .poll(() => page.evaluate(() => window.workspaceFixture.listeners.length))
    .toBe(1);
  await page.evaluate(async () => {
    window.workspaceFixture.projects[0].name = "After reconnect";
    await window.emitProjectChange({
      version: 1,
      projectId: "atlas",
      kind: "updated",
    });
  });
  await expect(
    page.getByRole("heading", { name: "After reconnect", exact: true }),
  ).toBeVisible();
});

test("unsupported event payloads do not change configuration or expose payload text", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  const before = await page.evaluate(
    () => window.workspaceFixture.calls.length,
  );
  await page.evaluate(async () => {
    for (const payload of [
      null,
      {},
      { version: 2, projectId: "atlas", kind: "updated" },
      { version: 1, projectId: "", kind: "updated" },
      { version: 1, projectId: "atlas", kind: "<script>secret-value</script>" },
    ]) {
      await window.emitProjectChange(payload);
    }
  });
  await expect(
    page.getByText("Automatic project updates unavailable", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("heading", { name: "Atlas workspace", exact: true }),
  ).toBeVisible();
  await expect(page.getByText("secret-value", { exact: false })).toHaveCount(0);
  expect(await page.evaluate(() => window.workspaceFixture.calls.length)).toBe(
    before,
  );
  await page.evaluate(() =>
    window.emitProjectChange({
      version: 1,
      projectId: "atlas",
      kind: "updated",
    }),
  );
  await expect(
    page.getByText("Automatic project updates unavailable", { exact: true }),
  ).toHaveCount(0);
});

test("Strict Mode removes its old listener even when registration resolves late", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    delays: { "plugin:event|listen": 150 },
  });
  await openWorkspace(page);
  const calls = await page.evaluate(() =>
    window.workspaceFixture.eventCalls
      .filter((call) => call.args.event === "devdeck://project-changed")
      .map((call) => call.command),
  );
  expect(
    calls.filter((command) => command === "plugin:event|listen"),
  ).toHaveLength(2);
  expect(
    calls.filter((command) => command === "plugin:event|unlisten"),
  ).toHaveLength(1);
});

test("cleanup before registration completes suppresses callbacks and removes the late listener", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    delays: { "plugin:event|listen": 150 },
  });
  await page.goto("/?components");
  const result = await page.evaluate(async () => {
    const path = "/src/services/projectEvents.ts";
    const { subscribeProjectChanges } = (await import(
      path
    )) as typeof import("../../src/services/projectEvents");
    const calls = { changes: 0, ready: 0, errors: 0 };
    const stop = subscribeProjectChanges({
      onChange: () => {
        calls.changes++;
      },
      onReady: () => {
        calls.ready++;
      },
      onError: () => {
        calls.errors++;
      },
    });
    stop();
    stop();
    await window.emitProjectChange({
      version: 1,
      projectId: "atlas",
      kind: "updated",
    });
    await new Promise((resolve) => setTimeout(resolve, 250));
    return {
      calls,
      listeners: window.workspaceFixture.listeners.length,
      events: window.workspaceFixture.eventCalls.map((call) => call.command),
    };
  });
  expect(result.calls).toEqual({ changes: 0, ready: 0, errors: 0 });
  expect(result.listeners).toBe(0);
  expect(
    result.events.filter((command) => command === "plugin:event|unlisten"),
  ).toHaveLength(1);
});

test("cleanup after registration removes the listener and prevents later notifications", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await page.goto("/?components");
  const result = await page.evaluate(async () => {
    const path = "/src/services/projectEvents.ts";
    const { subscribeProjectChanges } = (await import(
      path
    )) as typeof import("../../src/services/projectEvents");
    let changes = 0;
    let stop: () => void = () => {};
    await new Promise<void>((resolve, reject) => {
      stop = subscribeProjectChanges({
        onChange: () => {
          changes++;
        },
        onReady: resolve,
        onError: () => reject(new Error("Unexpected subscription error")),
      });
    });
    await window.emitProjectChange({
      version: 1,
      projectId: "atlas",
      kind: "updated",
    });
    stop();
    await window.emitProjectChange({
      version: 1,
      projectId: "atlas",
      kind: "updated",
    });
    return { changes, listeners: window.workspaceFixture.listeners.length };
  });
  expect(result).toEqual({ changes: 1, listeners: 0 });
});

test("a failed cleanup reports a fixed diagnostic without an unhandled rejection", async ({
  page,
}) => {
  const errors: string[] = [];
  const diagnostics: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  page.on("console", (message) => {
    if (message.type() === "error") diagnostics.push(message.text());
  });
  await installWorkspaceFixture(page, {
    failures: {
      "plugin:event|unlisten": { remaining: 1, code: "persistence_failure" },
    },
  });
  await page.goto("/?components");
  await page.evaluate(async () => {
    const path = "/src/services/projectEvents.ts";
    const { subscribeProjectChanges } = (await import(
      path
    )) as typeof import("../../src/services/projectEvents");
    let stop: () => void = () => {};
    await new Promise<void>((resolve, reject) => {
      stop = subscribeProjectChanges({
        onChange: () => {},
        onReady: resolve,
        onError: () => reject(new Error("Unexpected subscription error")),
      });
    });
    stop();
  });
  await expect
    .poll(() => diagnostics)
    .toContain("Could not remove the project update listener.");
  expect(errors).toEqual([]);
});
