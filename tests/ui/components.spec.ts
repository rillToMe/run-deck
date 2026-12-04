import { expect, test, type Page } from "@playwright/test";

async function expectNoHorizontalOverflow(page: Page) {
  const sizes = await page.evaluate(() => ({
    viewport: document.documentElement.clientWidth,
    content: document.documentElement.scrollWidth,
  }));
  expect(sizes.content).toBeLessThanOrEqual(sizes.viewport);
}

test.beforeEach(async ({ page }) => {
  await page.goto("/?components");
  await expect(
    page.getByRole("heading", { name: "Interface foundations" }),
  ).toBeVisible();
});

test("fields connect labels, descriptions, validation errors, and refs", async ({
  page,
}) => {
  const name = page.getByRole("textbox", { name: "Project name", exact: true });
  await expect(name).toHaveAccessibleDescription(
    "Use a name you can recognize in the project list.",
  );
  await page.getByRole("button", { name: "Save preview" }).click();
  await expect(name).toBeFocused();
  await expect(name).toHaveAttribute("aria-invalid", "true");
  await expect(name).toHaveAccessibleDescription(
    /Enter a project name before saving the preview/,
  );
  await name.fill("Local example");
  await expect(name).not.toHaveAttribute("aria-invalid", "true");
  await page
    .getByRole("combobox", { name: "Adapter" })
    .selectOption("ssh_tunnel");
  await page.getByRole("textbox", { name: "Notes" }).fill("Preview notes");
  await page.getByRole("button", { name: "Save preview" }).click();
  await expect(page.getByRole("status")).toHaveText(
    "Preview saved for Local example.",
  );
  await expect(
    page.getByRole("textbox", { name: "Disabled field" }),
  ).toBeDisabled();
  await expect(
    page.getByRole("textbox", { name: "Example directory" }),
  ).toHaveAttribute("readonly", "");
  await page.getByRole("button", { name: "Clear fields", exact: true }).click();
  await expect(name).toHaveValue("");
  await expect(page.getByRole("status")).toHaveText("Preview fields reset.");
});

test("disabled and loading buttons expose state and keyboard focus stays visible", async ({
  page,
}) => {
  await expect(
    page.getByRole("button", { name: "Unavailable", exact: true }),
  ).toBeDisabled();
  const loading = page.getByRole("button", { name: "Saving example" });
  await expect(loading).toBeDisabled();
  await expect(loading).toHaveAttribute("aria-busy", "true");
  await page.getByRole("button", { name: "Primary action" }).focus();
  await page.keyboard.press("Tab");
  const secondary = page.getByRole("button", { name: "Secondary action" });
  await expect(secondary).toBeFocused();
  await expect(secondary).toHaveCSS("outline-style", "solid");
  await expect(secondary).toHaveCSS("outline-width", "2px");
});

test("dialog traps focus, closes with Escape, and restores its trigger", async ({
  page,
}) => {
  const trigger = page.getByRole("button", {
    name: "Open dialog",
    exact: true,
  });
  await trigger.click();
  const dialog = page.getByRole("dialog", { name: "Preview details" });
  await expect(dialog).toHaveAccessibleDescription(
    /shared modal layout and focus behavior/,
  );
  await expect(
    dialog.getByRole("button", { name: "Close dialog" }),
  ).toBeFocused();
  await dialog.getByRole("button", { name: "Done" }).focus();
  await page.keyboard.press("Tab");
  await expect(
    dialog.getByRole("button", { name: "Close dialog" }),
  ).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(dialog.getByRole("button", { name: "Done" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(dialog).not.toBeVisible();
  await expect(trigger).toBeFocused();
});

test("confirmation focuses Cancel and changes data only after confirmation", async ({
  page,
}) => {
  const name = page.getByRole("textbox", { name: "Project name", exact: true });
  await name.fill("Keep this example");
  const trigger = page.getByRole("button", {
    name: "Reset preview",
    exact: true,
  });
  await trigger.click();
  let dialog = page.getByRole("dialog", { name: "Reset preview fields?" });
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(trigger).toBeFocused();
  await expect(name).toHaveValue("Keep this example");
  await trigger.click();
  dialog = page.getByRole("dialog", { name: "Reset preview fields?" });
  await dialog
    .getByRole("button", { name: "Reset fields", exact: true })
    .click();
  await expect(dialog).not.toBeVisible();
  await expect(name).toHaveValue("");
  await expect(trigger).toBeFocused();
});

test("busy dialogs prevent Escape and close actions until the operation finishes", async ({
  page,
}) => {
  await page.getByRole("button", { name: "Open busy state" }).click();
  const dialog = page.getByRole("dialog", { name: "Operation state example" });
  await dialog.getByRole("button", { name: "Begin example" }).click();
  await expect(dialog).toHaveAttribute("aria-busy", "true");
  await expect(
    dialog.getByRole("button", { name: "Close dialog" }),
  ).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Finish example" }).click();
  await page.keyboard.press("Escape");
  await expect(dialog).not.toBeVisible();
});

test("dropdown supports keyboard navigation, disabled items, and focus restoration", async ({
  page,
}) => {
  const trigger = page.getByRole("button", { name: "More actions" });
  await trigger.focus();
  await page.keyboard.press("ArrowDown");
  const menu = page.getByRole("menu", { name: "Preview actions" });
  await expect(menu).toBeVisible();
  await expect(
    menu.getByRole("menuitem", { name: "Fill example" }),
  ).toBeFocused();
  await expect(
    menu.getByRole("menuitem", { name: "Unavailable action" }),
  ).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("ArrowDown");
  await expect(
    menu.getByRole("menuitem", { name: "Reset fields" }),
  ).toBeFocused();
  await page.keyboard.press("Home");
  await page.keyboard.press("Enter");
  await expect(menu).not.toBeVisible();
  await expect(trigger).toBeFocused();
  await expect(
    page.getByRole("textbox", { name: "Project name", exact: true }),
  ).toHaveValue("Example project");
});

test("tabs separate keyboard focus from activation and skip disabled tabs", async ({
  page,
}) => {
  const controls = page.getByRole("tab", { name: "Controls", exact: true });
  const feedback = page.getByRole("tab", { name: "Feedback", exact: true });
  await controls.focus();
  await page.keyboard.press("ArrowRight");
  await expect(feedback).toBeFocused();
  await expect(controls).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Enter");
  await expect(feedback).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("tabpanel", { name: "Feedback" })).toBeVisible();
  await expect(page.getByText("Running", { exact: true })).toBeVisible();
  await expect(page.getByText("Ready", { exact: true })).toBeVisible();
  await page.keyboard.press("End");
  await expect(feedback).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("Enter");
  await expect(
    page.getByRole("textbox", { name: "Project name", exact: true }),
  ).toBeVisible();
});

test("icon tooltip works with keyboard focus and Escape", async ({ page }) => {
  const help = page.getByRole("button", { name: "Keyboard help" });
  await help.focus();
  await expect(page.getByRole("tooltip")).toHaveText(
    "Move between controls with Tab and Shift+Tab.",
  );
  await page.keyboard.press("Escape");
  await expect(page.getByRole("tooltip")).not.toBeVisible();
  await expect(help).toBeFocused();
});

test("messages render untrusted text without interpreting HTML", async ({
  page,
}) => {
  const value = '<img src=x onerror="window.previewExecuted=true">';
  await page
    .getByRole("textbox", { name: "Project name", exact: true })
    .fill(value);
  await page.getByRole("button", { name: "Save preview" }).click();
  await expect(page.getByRole("status")).toHaveText(
    `Preview saved for ${value}.`,
  );
  await expect(page.locator("img")).toHaveCount(0);
  expect(await page.evaluate(() => "previewExecuted" in window)).toBe(false);
});

test("reduced motion stops loading animations", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect(
    page.getByRole("button", { name: "Saving example" }).locator("svg"),
  ).toHaveCSS("animation-name", "none");
});

test("theme follows system preferences and an explicit choice overrides them", async ({
  page,
}) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await expect(page.locator("html")).toHaveCSS(
    "background-color",
    "rgb(17, 17, 17)",
  );
  await page.getByRole("combobox", { name: "Theme" }).selectOption("light");
  await expect(page.locator("html")).toHaveCSS(
    "background-color",
    "rgb(245, 245, 245)",
  );
  await page.getByRole("combobox", { name: "Theme" }).selectOption("system");
  await expect(page.locator("html")).toHaveCSS(
    "background-color",
    "rgb(17, 17, 17)",
  );
});

for (const theme of ["light", "dark"]) {
  for (const viewport of [
    { width: 1280, height: 800 },
    { width: 800, height: 600 },
    { width: 360, height: 640 },
  ]) {
    test(`${theme} theme fits ${viewport.width}×${viewport.height}, including overlays and long content`, async ({
      page,
    }) => {
      await page.setViewportSize(viewport);
      await page.getByRole("combobox", { name: "Theme" }).selectOption(theme);
      await expectNoHorizontalOverflow(page);
      await page
        .getByRole("button", { name: "Open dialog", exact: true })
        .click();
      const dialog = page.getByRole("dialog", { name: "Preview details" });
      const bounds = await dialog.boundingBox();
      expect(bounds).not.toBeNull();
      expect(bounds!.x).toBeGreaterThanOrEqual(0);
      expect(bounds!.y).toBeGreaterThanOrEqual(0);
      expect(bounds!.x + bounds!.width).toBeLessThanOrEqual(viewport.width);
      expect(bounds!.y + bounds!.height).toBeLessThanOrEqual(viewport.height);
      await expectNoHorizontalOverflow(page);
      await page.keyboard.press("Escape");
      await page.getByRole("tab", { name: "Feedback", exact: true }).click();
      await expect(
        page.getByRole("heading", { name: "No preview items" }),
      ).toBeVisible();
      await expectNoHorizontalOverflow(page);
    });
  }

  test(`${theme} text and error colors meet normal-text contrast`, async ({
    page,
  }) => {
    await page.getByRole("combobox", { name: "Theme" }).selectOption(theme);
    await page.getByRole("button", { name: "Save preview" }).click();
    const ratios = await page.evaluate(() => {
      function luminance(color: string) {
        const channels = (color.match(/[\d.]+/g) ?? [])
          .slice(0, 3)
          .map(Number)
          .map((channel) => {
            const value = channel / 255;
            return value <= 0.04045
              ? value / 12.92
              : ((value + 0.055) / 1.055) ** 2.4;
          });
        return (
          channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722
        );
      }
      return [
        ".preview-header p",
        ".dd-field-label",
        ".dd-field-description",
        ".dd-field-error",
        '.dd-button[data-variant="primary"]',
      ].map((selector) => {
        const element = document.querySelector(selector)!;
        let backgroundElement: Element | null = element;
        let background = "rgba(0, 0, 0, 0)";
        while (backgroundElement && background === "rgba(0, 0, 0, 0)") {
          background = getComputedStyle(backgroundElement).backgroundColor;
          backgroundElement = backgroundElement.parentElement;
        }
        const foregroundLuminance = luminance(getComputedStyle(element).color);
        const backgroundLuminance = luminance(background);
        return {
          selector,
          ratio:
            (Math.max(foregroundLuminance, backgroundLuminance) + 0.05) /
            (Math.min(foregroundLuminance, backgroundLuminance) + 0.05),
        };
      });
    });
    for (const { selector, ratio } of ratios)
      expect(ratio, selector).toBeGreaterThanOrEqual(4.5);
  });
}

test("workspace reports unavailable desktop IPC without an unhandled error", async ({
  page,
}) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto("/");
  await expect(page.getByRole("alert")).toContainText(
    "Try again from the DevDeck desktop app.",
  );
  await expect(
    page.getByRole("button", { name: "Retry loading projects", exact: true }),
  ).toBeEnabled();
  expect(errors).toEqual([]);
});
