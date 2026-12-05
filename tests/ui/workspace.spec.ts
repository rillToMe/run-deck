import { expect, test, type Page } from "@playwright/test";
import { fixtureProjects, installWorkspaceFixture } from "./workspaceFixture";

async function openWorkspace(page: Page) {
  await page.goto("/");
  await expect(
    page.getByRole("heading", { name: "Atlas workspace", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Refresh workspace" }),
  ).toBeEnabled();
}

async function servicesPage(page: Page) {
  await page
    .getByRole("navigation", { name: "Main navigation" })
    .getByRole("button", { name: "Services", exact: true })
    .click();
  await expect(
    page.getByRole("heading", { name: "Services", exact: true }),
  ).toBeVisible();
}

test("dashboard uses configured counts and authoritative stopped runtime state", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  await expect(
    page.getByRole("table", { name: "Configured services" }).getByRole("row"),
  ).toHaveCount(4);
  await expect(
    page.getByRole("button", { name: "Run All", exact: true }),
  ).toBeEnabled();
  await expect(
    page.getByRole("button", { name: "Stop All", exact: true }),
  ).toBeDisabled();
  await expect(
    page
      .locator(".workspace-metrics > div")
      .filter({ hasText: "Active services" })
      .locator("dd"),
  ).toHaveText("0");
  await expect(
    page
      .locator(".workspace-metrics > div")
      .filter({ hasText: "Services" })
      .first()
      .locator("dd"),
  ).toHaveText("3");
  await expect(
    page.getByRole("heading", { name: "No activity data" }),
  ).toBeVisible();
  const commands = await page.evaluate(() =>
    window.workspaceFixture.calls.map((call) => call.command),
  );
  expect(
    commands.every((command) =>
      ["list_projects", "select_project", "get_project_runtime"].includes(
        command,
      ),
    ),
  ).toBe(true);
});

test("services show exact configuration, search, keyboard detail focus, and masked environment values", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  await servicesPage(page);
  await page.getByRole("textbox", { name: "Search services" }).fill("node");
  await expect(page.getByRole("table").getByRole("row")).toHaveCount(2);
  const trigger = page.getByRole("button", { name: "View service API server" });
  await trigger.focus();
  await page.keyboard.press("Enter");
  const detail = page.getByRole("region", { name: "Service details" });
  await expect(
    detail.getByRole("heading", { name: "API server", exact: true }),
  ).toBeFocused();
  await expect(
    detail.getByRole("list", { name: "Command arguments" }).locator("li"),
  ).toHaveText([
    "server.js",
    "--label",
    "a value with spaces",
    "(empty argument)",
    "literal;echo nothing",
  ]);
  await expect(detail).toContainText("Database");
  await expect(detail).toContainText("API_TOKEN");
  await expect(detail).not.toContainText("vault/atlas-api");
  await expect(detail).not.toContainText("development");
  await page.getByRole("button", { name: "Close service details" }).click();
  await expect(trigger).toBeFocused();
  await page
    .getByRole("textbox", { name: "Search services" })
    .fill("does not exist");
  await expect(
    page.getByRole("heading", { name: "No matching services" }),
  ).toBeVisible();
});

test("create project validates required fields and stores only one request while busy", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    projects: [],
    delays: { create_project: 300 },
  });
  await page.goto("/");
  await expect(
    page.getByRole("heading", { name: "Set up your first project" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "New project", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "New project", exact: true });
  await dialog
    .getByRole("button", { name: "Create project", exact: true })
    .click();
  await expect(
    dialog.getByRole("textbox", { name: "Project name" }),
  ).toHaveAttribute("aria-invalid", "true");
  await expect(
    dialog.getByRole("textbox", { name: "Root directory" }),
  ).toHaveAttribute("aria-invalid", "true");
  expect(
    await page.evaluate(
      () =>
        window.workspaceFixture.calls.filter(
          (call) => call.command === "create_project",
        ).length,
    ),
  ).toBe(0);
  await dialog
    .getByRole("textbox", { name: "Project name" })
    .fill("New workspace");
  await dialog
    .getByRole("button", { name: "Create project", exact: true })
    .click();
  await expect(
    dialog.getByRole("textbox", { name: "Root directory" }),
  ).toBeFocused();
  await dialog
    .getByRole("textbox", { name: "Root directory" })
    .fill("/workspaces/new workspace");
  await dialog
    .getByRole("button", { name: "Create project", exact: true })
    .click();
  await expect(
    dialog.getByRole("button", { name: "Create project", exact: true }),
  ).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeVisible();
  await expect(dialog).not.toBeVisible();
  await expect(
    page.getByRole("heading", { name: "New workspace", exact: true }),
  ).toBeVisible();
  const calls = await page.evaluate(() =>
    window.workspaceFixture.calls.filter(
      (call) => call.command === "create_project",
    ),
  );
  expect(calls).toHaveLength(1);
  expect(calls[0].args.project).toMatchObject({
    name: "New workspace",
    rootDirectory: "/workspaces/new workspace",
    services: [],
  });
});

test("editing a project keeps service configuration and IDs intact", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Projects", exact: true })
    .click();
  await page.getByRole("button", { name: "Edit project", exact: true }).click();
  const dialog = page.getByRole("dialog", {
    name: "Edit project",
    exact: true,
  });
  await expect(
    dialog.getByRole("textbox", { name: "Root directory" }),
  ).toHaveValue("/workspaces/atlas");
  await dialog
    .getByRole("textbox", { name: "Project name" })
    .fill("Renamed workspace");
  await dialog
    .getByRole("button", { name: "Save project", exact: true })
    .click();
  await expect(dialog).not.toBeVisible();
  await expect(
    page.getByRole("region", { name: "Selected project settings" }),
  ).toContainText("Renamed workspace");
  const updated = await page.evaluate(() =>
    window.workspaceFixture.projects.find((project) => project.id === "atlas"),
  );
  expect(updated?.services).toEqual(fixtureProjects[0].services);
  expect(updated?.rootDirectory).toBe(fixtureProjects[0].rootDirectory);
});

test("save errors keep the form open and preserve user values for retry", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    failures: { create_project: { remaining: 1, code: "persistence_failure" } },
  });
  await openWorkspace(page);
  await page.getByRole("button", { name: "New project", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "New project", exact: true });
  await dialog
    .getByRole("textbox", { name: "Project name" })
    .fill("Retry workspace");
  await dialog
    .getByRole("textbox", { name: "Root directory" })
    .fill("/workspaces/retry");
  await dialog
    .getByRole("button", { name: "Create project", exact: true })
    .click();
  await expect(dialog.getByRole("alert")).toContainText(
    "storage operation failed",
  );
  await expect(
    dialog.getByRole("textbox", { name: "Project name" }),
  ).toHaveValue("Retry workspace");
  await dialog
    .getByRole("button", { name: "Create project", exact: true })
    .click();
  await expect(dialog).not.toBeVisible();
  await expect(
    page.getByRole("heading", { name: "Retry workspace", exact: true }),
  ).toBeVisible();
});

test("adding a service preserves exact arguments, environment types, and selected dependencies", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  await servicesPage(page);
  await page.getByRole("button", { name: "Add service", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Add service", exact: true });
  await dialog.getByRole("textbox", { name: "Service name" }).fill("New API");
  await dialog
    .getByRole("textbox", { name: "Executable", exact: true })
    .fill("/tools/node runtime");
  await dialog
    .getByRole("button", { name: "Add argument", exact: true })
    .click();
  await dialog
    .getByRole("textbox", { name: "Argument 1", exact: true })
    .fill("a value with spaces; no shell");
  await dialog
    .getByRole("button", { name: "Add argument", exact: true })
    .click();
  await dialog.getByRole("checkbox", { name: "Database", exact: true }).check();
  await dialog
    .getByRole("button", { name: "Add variable", exact: true })
    .click();
  await dialog
    .getByRole("textbox", { name: "Variable 1", exact: true })
    .fill("PORT");
  await dialog
    .getByRole("textbox", { name: "Value 1", exact: true })
    .fill("8080");
  await dialog
    .getByRole("button", { name: "Add variable", exact: true })
    .click();
  await dialog
    .getByRole("textbox", { name: "Variable 2", exact: true })
    .fill("API_TOKEN");
  await dialog
    .getByRole("combobox", { name: "Value type 2", exact: true })
    .selectOption("secret_ref");
  await dialog
    .getByRole("textbox", { name: "Secret reference 2", exact: true })
    .fill("vault/new-api");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(dialog).not.toBeVisible();
  await expect(
    page.getByRole("region", { name: "Service details" }),
  ).toContainText("New API");
  const project = await page.evaluate(() =>
    window.workspaceFixture.projects.find((item) => item.id === "atlas"),
  );
  expect(project?.services).toHaveLength(4);
  expect(project?.services.slice(0, 3)).toEqual(fixtureProjects[0].services);
  expect(project?.services[3]).toMatchObject({
    name: "New API",
    command: {
      executable: "/tools/node runtime",
      arguments: ["a value with spaces; no shell", ""],
    },
    workingDirectory: null,
    dependencies: ["database"],
    environment: {
      PORT: { type: "literal", value: "8080" },
      API_TOKEN: { type: "secret_ref", value: "vault/new-api" },
    },
  });
});

test("service validation rejects duplicate environment names and sensitive literals", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  await servicesPage(page);
  await page.getByRole("button", { name: "Add service", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Add service", exact: true });
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(
    dialog.getByRole("textbox", { name: "Service name" }),
  ).toBeFocused();
  await dialog
    .getByRole("textbox", { name: "Service name" })
    .fill("Invalid settings");
  await dialog
    .getByRole("textbox", { name: "Executable", exact: true })
    .fill("node");
  await dialog
    .getByRole("button", { name: "Add variable", exact: true })
    .click();
  await dialog
    .getByRole("textbox", { name: "Variable 1", exact: true })
    .fill("API_TOKEN");
  await dialog
    .getByRole("button", { name: "Add variable", exact: true })
    .click();
  await dialog
    .getByRole("textbox", { name: "Variable 2", exact: true })
    .fill("api_token");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(
    dialog.getByText("Each environment variable must have a unique name."),
  ).toBeVisible();
  await expect(
    dialog.getByText("Use a secret reference for this credential variable."),
  ).toHaveCount(2);
  expect(
    await page.evaluate(
      () =>
        window.workspaceFixture.calls.filter(
          (call) => call.command === "update_project",
        ).length,
    ),
  ).toBe(0);
});

test("backend configuration rejection retains service edits without inventing new state", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    failures: { update_project: { remaining: 1, code: "invalid_project" } },
  });
  await openWorkspace(page);
  await page.getByRole("button", { name: "View service API server" }).click();
  await page.getByRole("button", { name: "Edit service", exact: true }).click();
  const dialog = page.getByRole("dialog", {
    name: "Edit service",
    exact: true,
  });
  await dialog
    .getByRole("textbox", { name: "Service name" })
    .fill("Edited API");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(dialog.getByRole("alert")).toContainText(
    "Configuration was rejected",
  );
  await expect(
    dialog.getByRole("textbox", { name: "Service name" }),
  ).toHaveValue("Edited API");
  await dialog
    .getByRole("button", { name: "Save service", exact: true })
    .click();
  await expect(dialog).not.toBeVisible();
  await expect(
    page.getByRole("region", { name: "Service details" }),
  ).toContainText("Edited API");
  const services = await page.evaluate(
    () => window.workspaceFixture.projects[0].services,
  );
  expect(services[1]).toEqual({
    ...fixtureProjects[0].services[1],
    name: "Edited API",
  });
});

test("dependent services block removal, and confirmed removal preserves other configuration", async ({
  page,
}) => {
  await installWorkspaceFixture(page);
  await openWorkspace(page);
  await page.getByRole("button", { name: "View service Database" }).click();
  await expect(
    page.getByRole("button", { name: "Remove service", exact: true }),
  ).toBeDisabled();
  await expect(
    page.getByText("Required by API server. Remove those dependencies first."),
  ).toBeVisible();
  await page
    .getByRole("button", { name: "View service Background worker" })
    .click();
  await page
    .getByRole("button", { name: "Remove service", exact: true })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Remove Background worker?",
  });
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await dialog
    .getByRole("button", { name: "Remove service", exact: true })
    .click();
  await expect(dialog).not.toBeVisible();
  await expect(
    page.getByRole("button", { name: "View service Background worker" }),
  ).toHaveCount(0);
  expect(
    await page.evaluate(() => window.workspaceFixture.projects[0].services),
  ).toEqual(fixtureProjects[0].services.slice(0, 2));
});

test("project removal needs confirmation, keeps errors visible, and sends no filesystem command", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    failures: { remove_project: { remaining: 1, code: "persistence_failure" } },
  });
  await openWorkspace(page);
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Projects", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Remove project", exact: true })
    .click();
  const dialog = page.getByRole("dialog", { name: "Remove Atlas workspace?" });
  await expect(dialog).toContainText("Source files and directories are kept.");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(
    page.getByRole("button", { name: "Remove project", exact: true }),
  ).toBeFocused();
  expect(
    await page.evaluate(
      () =>
        window.workspaceFixture.calls.filter(
          (call) => call.command === "remove_project",
        ).length,
    ),
  ).toBe(0);
  await page
    .getByRole("button", { name: "Remove project", exact: true })
    .click();
  await dialog
    .getByRole("button", { name: "Remove project", exact: true })
    .click();
  await expect(dialog.getByRole("alert")).toContainText(
    "storage operation failed",
  );
  await dialog
    .getByRole("button", { name: "Remove project", exact: true })
    .click();
  await expect(dialog).not.toBeVisible();
  await expect(
    page.getByRole("combobox", { name: "Project", exact: true }),
  ).toHaveValue("beacon");
  await expect(
    page.getByRole("heading", { name: "Projects", exact: true }),
  ).toBeFocused();
  const calls = await page.evaluate(() =>
    window.workspaceFixture.calls.filter(
      (call) => call.command === "remove_project",
    ),
  );
  expect(calls).toEqual([
    { command: "remove_project", args: { id: "atlas" } },
    { command: "remove_project", args: { id: "atlas" } },
  ]);
});

test("late project selection cannot replace the currently selected project", async ({
  page,
}) => {
  await installWorkspaceFixture(page, {
    delays: { "select_project:atlas": 500 },
  });
  await page.goto("/");
  const selector = page.getByRole("combobox", { name: "Project", exact: true });
  await expect(selector).toBeEnabled();
  await expect
    .poll(() =>
      page.evaluate(() =>
        window.workspaceFixture.calls.some(
          (call) =>
            call.command === "select_project" && call.args.id === "atlas",
        ),
      ),
    )
    .toBe(true);
  await selector.selectOption("beacon");
  await expect(
    page.getByRole("heading", { name: "Beacon workspace", exact: true }),
  ).toBeVisible();
  await page.waitForTimeout(600);
  await expect(selector).toHaveValue("beacon");
  await expect(
    page.getByRole("heading", { name: "Atlas workspace", exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("heading", { name: "No services configured" }),
  ).toBeVisible();
});

test("selection errors and list errors can be retried", async ({ page }) => {
  await installWorkspaceFixture(page, {
    failures: {
      list_projects: { remaining: 10, code: "persistence_failure" },
      "select_project:atlas": { remaining: 1, code: "project_not_found" },
    },
  });
  await page.goto("/");
  await expect(
    page.getByText("Could not load projects", { exact: true }),
  ).toBeVisible();
  await page.evaluate(() => {
    window.workspaceFixture.failures.list_projects.remaining = 0;
  });
  await page.getByRole("button", { name: "Retry loading projects" }).click();
  await expect(
    page.getByText("Could not load selected project", { exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Retry selected project" }).click();
  await expect(
    page.getByRole("heading", { name: "Atlas workspace", exact: true }),
  ).toBeVisible();
});

for (const width of [1280, 800, 360]) {
  test(`sidebar, service details, and service form fit a ${width}px window`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 640 });
    await installWorkspaceFixture(page);
    await openWorkspace(page);
    await page.getByRole("button", { name: "View service API server" }).click();
    await page
      .getByRole("button", { name: "Edit service", exact: true })
      .click();
    const dialog = page.getByRole("dialog", {
      name: "Edit service",
      exact: true,
    });
    const bounds = await dialog.boundingBox();
    expect(bounds).not.toBeNull();
    expect(bounds!.x).toBeGreaterThanOrEqual(0);
    expect(bounds!.x + bounds!.width).toBeLessThanOrEqual(width);
    expect(
      await dialog.evaluate(
        (element) => element.scrollWidth <= element.clientWidth,
      ),
    ).toBe(true);
    await page.keyboard.press("Escape");
    const sizes = await page.evaluate(() => ({
      viewport: document.documentElement.clientWidth,
      content: document.documentElement.scrollWidth,
    }));
    expect(sizes.content).toBeLessThanOrEqual(sizes.viewport);
    const toggle = page.getByRole("button", {
      name: width <= 720 ? "Expand navigation" : "Collapse navigation",
    });
    await toggle.click();
    await expect(
      page
        .getByRole("navigation")
        .getByRole("button", { name: "Services", exact: true }),
    ).toHaveAttribute("aria-current", "page");
  });
}
