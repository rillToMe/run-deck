# DevDeck UI foundations

The shared UI follows `spec/DESIGN.md`. Import components from `src/components/ui`; import global CSS once through `src/App.css`.

## Tokens and themes

`src/styles/tokens.css` defines the light and dark palettes, semantic state colors, typography, spacing, control sizes, radii, focus rings, motion, and overlay layers. The seven monochrome palette values match the design specification.

The default theme follows `prefers-color-scheme`. Set `data-theme="light"` or `data-theme="dark"` on the document root to override it. Remove the attribute to follow the operating system again. Theme persistence belongs to the settings flow.

| Role                      | CSS token             | Tailwind utility       |
| ------------------------- | --------------------- | ---------------------- |
| Application background    | `--background`        | `bg-background`        |
| Panel background          | `--surface`           | `bg-surface`           |
| Secondary surface         | `--surface-secondary` | `bg-surface-secondary` |
| Main text                 | `--foreground`        | `text-foreground`      |
| Accessible secondary text | `--text-secondary`    | `text-secondary`       |
| Structural divider        | `--border`            | `border-border`        |
| Input/control boundary    | `--control-border`    | Use shared controls    |
| Disabled content          | `--muted`             | `text-muted`           |
| Technical content         | `--font-code`         | `font-mono`            |

`--foreground-secondary` preserves the specified palette value. Use `--text-secondary` for normal secondary text: the light-theme value has sufficient contrast on the application background. Muted text is for disabled content. Input boundaries use a stronger border than structural dividers. Semantic colors identify a system state or a destructive action; they are not decorative accents.

## Components

| Component                                   | Contract                                                                                                                                                            |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Button`                                    | Native button props and React 19 refs; `primary`, `secondary`, `ghost`, `danger`; default type is `button`. `loading` sets `aria-busy` and disables repeat actions. |
| `IconButton`                                | Requires a text `label` and a Lucide `icon`. Decorative SVG stays hidden from assistive technology.                                                                 |
| `TextField`, `TextAreaField`, `SelectField` | Require a visible `label`; generate unique IDs; connect `description` and `error` through ARIA. Native props and refs pass to the control.                          |
| `Dialog`                                    | Controlled `open`/`onOpenChange`; requires a trigger, title, and description. Focus is trapped and restored by Radix. `busy` prevents accidental dismissal.         |
| `ConfirmationDialog`                        | Focuses Cancel first. Caller owns confirmation, errors, busy state, and when to close the dialog. Use `destructive` only for destructive actions.                   |
| `DropdownMenu`                              | Typed action items with disabled and destructive states; arrow keys, typeahead, Escape, and focus restoration come from Radix.                                      |
| `Tabs`                                      | Controlled selection; arrow keys move focus, Enter/Space activates a panel. Disabled tabs are skipped.                                                              |
| `Tooltip`                                   | Supplements an already labeled, focusable trigger. Appears on hover or focus; Escape dismisses it. Essential instructions belong in visible text.                   |
| `StatusIndicator`                           | Caller supplies a label and semantic tone. Always renders both text and an icon. Does not create or change lifecycle state.                                         |
| `Message`                                   | Visible title and optional detail. Danger messages use `role="alert"`; other tones use `role="status"`. Render untrusted detail as React text.                      |
| `EmptyState`, `LoadingState`                | Clear description/action or a labeled live loading state. Loading motion stops under `prefers-reduced-motion`.                                                      |

Service rows, log panels, and diagnostics views compose these foundations in their respective implementation tasks. Process state and readiness remain separate inputs from the application core.

```tsx
import { Button, TextField } from "./components/ui";

<TextField
  label="Project name"
  value={name}
  onChange={(event) => setName(event.currentTarget.value)}
  description="Choose a name you can recognize."
  error={nameError}
  required
/>
<Button type="submit" variant="primary" loading={saving}>
  Save project
</Button>
```

## Preview and verification

Run `npm run dev`, then open `http://localhost:1420/?components`. The development-only catalog demonstrates controls, overlays, status examples, validation, empty states, and loading states. `&theme=light`, `&theme=dark`, and `&tab=feedback` open a specific view. Example values stay in local preview state; the catalog calls no IPC and is excluded from the production build.

Run `npm run test:ui` for browser regression tests and `npm run build` for TypeScript and the production bundle. Tests use installed Microsoft Edge on Windows; other platforms use Playwright Chromium after `npx playwright install chromium`.

Radix's individual dialog, dropdown, tabs, and tooltip packages provide keyboard and focus behavior under the MIT license. Lucide supplies consistent, tree-shaken icons under the ISC license. Playwright is a development-only dependency under Apache-2.0. Versions are constrained and recorded in `package-lock.json`.
