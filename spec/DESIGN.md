# DevDeck — Design System & UI/UX Guidelines

**Version:** 0.1.0  
**Status:** Initial Design Specification  
**Design Direction:** Minimalist Monochrome

## 1. Design Philosophy

DevDeck should look and feel like a professional desktop developer tool.

The interface must prioritize clarity, precision, information density, and usability.

The visual identity should be minimal, neutral, and technical rather than flashy or decorative.

Core principles:

1. Minimalism over decoration.
2. Functionality over visual complexity.
3. Consistency across all application modules.
4. Clear information hierarchy.
5. High readability.
6. Efficient use of screen space.
7. Subtle interactions and restrained animations.

The application should feel comfortable to use for extended development sessions.

## 2. Color System

Use a monochromatic color palette as the foundation.

### Light Theme

| Token | Value | Usage |
|---|---|---|
| Background | #F5F5F5 | Application background |
| Surface | #FFFFFF | Panels and containers |
| Surface Secondary | #EEEEEE | Secondary surfaces |
| Foreground | #171717 | Primary text |
| Foreground Secondary | #737373 | Secondary text |
| Border | #E0E0E0 | Dividers and borders |
| Muted | #A3A3A3 | Disabled and subdued content |

### Dark Theme

| Token | Value | Usage |
|---|---|---|
| Background | #111111 | Application background |
| Surface | #191919 | Panels and containers |
| Surface Secondary | #242424 | Secondary surfaces |
| Foreground | #F5F5F5 | Primary text |
| Foreground Secondary | #A3A3A3 | Secondary text |
| Border | #303030 | Dividers and borders |
| Muted | #737373 | Disabled and subdued content |

### Semantic Colors

Semantic colors are permitted only when they communicate meaningful system states.

| State | Color |
|---|---|
| Success | Restrained green |
| Warning | Restrained amber |
| Error | Restrained red |
| Information | Muted blue |

Semantic colors must never become decorative accents.

Avoid neon colors, saturated backgrounds, excessive gradients, and colorful visual effects.

## 3. Typography

Typography must prioritize readability and information density.

Recommended fonts:

- UI: Geist Sans or system sans-serif.
- Monospaced content: Geist Mono or JetBrains Mono.

Avoid using oversized typography for ordinary dashboard elements.

Use monospaced typography for:
- Process IDs.
- Ports.
- Commands.
- File paths.
- Logs.
- Environment identifiers.
- Technical metadata.

Use consistent font weights and restrained typography hierarchy.

## 4. Layout System

The application should use a desktop-first layout.

### Main Application Layout

The main interface consists of:

1. Sidebar navigation.
2. Main content area.
3. Optional contextual panels.
4. Persistent application status area.

The layout should remain predictable across all modules.

### Sidebar

The sidebar provides access to:

- Dashboard.
- Projects.
- Services.
- Execution History.
- Diagnostics.
- Settings.

The sidebar should be compact and unobtrusive.

Use icons from an established icon library. Do not create custom decorative icons.

### Main Content

The main content area should prioritize useful information.

Avoid unnecessary card grids, excessive whitespace, oversized headers, and decorative illustrations.

Use tables and structured lists where they improve information density.

## 5. Dashboard

The dashboard provides an overview of the currently selected project.

Display:

- Project name.
- Overall project status.
- Active service count.
- Failed service count.
- Run All control.
- Stop All control.
- Service list.
- Recent execution events.

Service information should be immediately understandable.

Avoid unnecessary charts and decorative statistics.

## 6. Project Management

Project management should focus on:

- Project identification.
- Root directory.
- Service configuration.
- Environment configuration.
- Execution history.

Use compact project lists with clear selection states.

Project creation and editing should use straightforward forms with descriptive validation errors.

## 7. Service Management

Each service should display:

- Service name.
- Adapter type.
- Current lifecycle state.
- Process ID when available.
- Configured port when applicable.
- Health status.
- Last execution result.

Available actions:

- Start.
- Stop.
- Restart.
- View Logs.
- Edit Configuration.

Service states must be visually distinguishable without relying exclusively on color.

Use labels and icons alongside semantic colors.

## 8. Log Viewer

The log viewer is one of the most important application interfaces.

It should resemble a professional developer console rather than a decorative terminal emulator.

Requirements:

- Monospaced font.
- Consistent line height.
- ANSI color support.
- Distinct stdout and stderr streams.
- Timestamps.
- Search and filtering.
- Auto-scroll toggle.
- Clear visible output.
- Copy selected content.
- Configurable text wrapping.
- Efficient rendering for large log streams.

Use a dark console surface when appropriate, including when the application uses the light theme.

Avoid excessive syntax highlighting and unnecessary background colors.

## 9. Diagnostics Interface

Diagnostics must clearly communicate:

- Severity.
- Affected service.
- Error category.
- Root cause when known.
- Supporting evidence.
- Suggested resolution.

The interface should distinguish confirmed errors from potential causes.

Do not present speculative AI-generated explanations as verified facts.

Use restrained warning and error colors.

## 10. Components

Create reusable components for:

- Buttons.
- Icon buttons.
- Inputs.
- Select controls.
- Dialogs.
- Dropdowns.
- Tabs.
- Tooltips.
- Status indicators.
- Service rows.
- Log panels.
- Diagnostic messages.
- Empty states.
- Loading states.
- Confirmation dialogs.

Components must have consistent sizing, spacing, typography, and interaction behavior.

Avoid creating duplicate components with slightly different styling.

## 11. Interaction Design

All interactions should be predictable and responsive.

Requirements:

- Clear hover states.
- Clear focus states.
- Keyboard accessibility.
- Appropriate tooltips.
- Loading indicators for asynchronous operations.
- Confirmation for destructive actions.
- Clear feedback for successful and failed operations.
- No unnecessary animations.

Animations should be subtle and short.

Do not use animations that delay important development operations.

## 12. Iconography

Use Lucide icons or another consistent established icon library.

Rules:

- Do not use emoji as interface icons.
- Do not mix unrelated icon styles.
- Avoid unnecessary icons.
- Prefer recognizable icons.
- Keep icon sizes consistent.

## 13. Accessibility

- Maintain sufficient text contrast.
- Support keyboard navigation.
- Provide visible focus indicators.
- Use semantic HTML.
- Provide accessible labels.
- Do not communicate status through color alone.
- Respect reduced-motion preferences.

## 14. Responsive Behavior

Although DevDeck is a desktop application, layouts should adapt to smaller windows.

Requirements:

- Collapsible sidebar.
- Resizable panels where useful.
- Scrollable content.
- No horizontal overflow caused by fixed-width layouts.
- Log viewer must adapt to available space.
- Dialogs must remain usable at smaller window sizes.

## 15. Visual Restrictions

The following are explicitly discouraged:

- Neon color palettes.
- Excessive gradients.
- Glassmorphism.
- Heavy blur effects.
- Large decorative illustrations.
- Excessive rounded cards.
- Oversized dashboard statistics.
- Unnecessary charts.
- Excessive shadows.
- Colorful background decorations.
- Inconsistent spacing.
- Random accent colors.
- Excessive animations.
- Generic AI-generated SaaS dashboard styling.

## 16. Design Acceptance Criteria

A UI implementation is acceptable when:

1. It follows the monochromatic visual identity.
2. It maintains consistent component styling.
3. It provides clear information hierarchy.
4. It remains readable during long development sessions.
5. It does not introduce unnecessary decoration.
6. It supports keyboard interaction.
7. It handles loading, empty, error, and success states.
8. It works across supported desktop window sizes.

---

**End of Design Specification — DevDeck v0.1.0**
