# DevDeck — Agent Engineering Guidelines

**Version:** 0.1.0  
**Project:** DevDeck  
**Purpose:** Define mandatory rules, engineering standards, architectural boundaries, and restrictions for AI coding agents and human contributors.

---

# 1. General Instructions

You are working on DevDeck, a universal cross-platform desktop development orchestrator.

Your responsibility is to implement reliable, maintainable, secure, and testable software.

You must prioritize correctness and architectural consistency over implementation speed.

Before implementing any feature:

1. Inspect the existing repository.
2. Read relevant project documentation.
3. Understand the existing architecture.
4. Identify affected modules.
5. Review existing implementations before creating new ones.
6. Identify relevant tests.
7. Plan the smallest correct implementation.

Never assume that an existing feature, dependency, or module is absent without inspecting the repository.

Do not rewrite existing implementations simply because you prefer a different approach.

# 2. Source of Truth

The following documents define the project requirements:

- `docs/PRD.md`: Product requirements and feature scope.
- `docs/ARCHITECTURE.md`: Technical architecture and engineering boundaries.
- `docs/DESIGN.md`: Visual identity and UI/UX requirements.
- `docs/SECURITY.md`: Security requirements and threat boundaries, when available.
- `AGENTS.md`: Agent behavior and implementation rules.

When instructions conflict:

1. Security requirements take precedence.
2. Explicit user decisions take precedence over previous assumptions.
3. Architecture requirements take precedence over implementation convenience.
4. PRD defines product scope.
5. Design specification defines visual requirements.
6. Existing implementation must be respected unless a change is justified.

If a conflict cannot be resolved safely, explain it and ask for clarification.

Never silently change product direction.

# 3. Architectural Rules

DevDeck uses a modular monolithic architecture.

Core technology:

- Tauri 2.
- Rust.
- Tokio.
- React.
- TypeScript.
- Vite.
- SQLite.
- SQLx.
- Serde.
- YAML.

## 3.1 Responsibility Separation

Maintain strict separation between:

### Frontend
Responsible for:
- Presentation.
- User interaction.
- Application state presentation.
- IPC communication.
- Log visualization.

The frontend must not directly execute operating system commands.

### Application Core
Responsible for:
- Use cases.
- Project operations.
- Service orchestration.
- Execution policies.
- Lifecycle coordination.

### Domain
Responsible for:
- Entities.
- Value objects.
- Domain rules.
- State transitions.
- Adapter contracts.

Domain logic must not depend on frontend frameworks or operating-system-specific implementations.

### Infrastructure
Responsible for:
- Native processes.
- Filesystem.
- Networking.
- SSH.
- Credential storage.
- Database.
- Logging.

Do not mix these responsibilities.

## 3.2 Dependency Direction

Dependencies should point inward.

- Presentation depends on application contracts.
- Application depends on domain abstractions.
- Infrastructure implements domain and application interfaces.
- Domain must remain independent.

Avoid circular dependencies.

Do not introduce cross-module dependencies without a clear architectural reason.

## 3.3 Adapter Architecture

External tools must be integrated through appropriate adapters.

Do not hardcode tool-specific behavior inside the orchestrator.

The orchestrator must operate using standardized adapter contracts.

Each adapter must:
- Validate its configuration.
- Prepare its execution environment.
- Start its service.
- Expose runtime information.
- Support health checks when applicable.
- Stop safely.
- Return structured errors.

Do not create an adapter for a single trivial command when the existing Native Process Adapter is sufficient.

# 4. Rust Engineering Standards

- Use idiomatic, stable Rust.
- Prefer explicit types.
- Use structured errors.
- Avoid unnecessary cloning.
- Avoid blocking operations inside asynchronous tasks.
- Use Tokio for asynchronous execution.
- Use appropriate ownership and lifetime patterns.
- Keep public interfaces minimal.
- Prefer composition over unnecessary inheritance-like abstractions.
- Document non-obvious safety and concurrency decisions.

## 4.1 Error Handling

Do not use `.unwrap()` or `.expect()` in production execution paths.

Do not silently discard errors.

Avoid:
- `let _ = operation()`
- Empty error handlers.
- Generic errors that hide the original cause.
- Panic-based control flow.

Use structured error types.

Error messages should contain enough context to identify:
- The failed operation.
- The affected project or service.
- The original cause.
- Relevant recovery information.

Use `anyhow` for suitable application-level error propagation and typed errors for domain and adapter contracts.

Do not expose internal implementation details or sensitive credentials in user-facing errors.

## 4.2 Async and Concurrency

- Avoid holding locks across `.await` unless explicitly justified.
- Prefer appropriate asynchronous synchronization primitives.
- Avoid blocking the Tokio runtime.
- Bound task concurrency.
- Ensure spawned tasks have clear ownership and cancellation behavior.
- Do not create detached background tasks without lifecycle management.
- Handle cancellation and shutdown explicitly.

Every long-lived task must have a defined termination strategy.

## 4.3 Process Management

Process execution is a critical subsystem.

Mandatory rules:

- Never assume a spawned process is ready immediately.
- Never treat a successful spawn as proof of service health.
- Track process identity and lifecycle.
- Capture stdout and stderr without blocking process execution.
- Prevent duplicate process instances.
- Handle unexpected termination.
- Support safe process tree cleanup.
- Preserve exit codes.
- Handle startup and shutdown timeouts.
- Do not leave orphan processes intentionally.

Process cleanup must be implemented and tested separately for Windows, Linux, and macOS.

Do not use a platform-specific process termination technique as a universal implementation.

## 4.4 State Management

Service lifecycle state must be controlled by the core engine.

The frontend must not independently invent or mutate authoritative service states.

Validate state transitions.

Avoid inconsistent states caused by concurrent start, stop, and restart requests.

# 5. TypeScript and React Standards

- Use TypeScript strict mode.
- Avoid `any`.
- Prefer explicit interfaces and type definitions.
- Avoid unnecessary component complexity.
- Keep components focused.
- Separate UI components from business logic.
- Use reusable components.
- Handle asynchronous states correctly.
- Handle component unmounting and event subscriptions safely.
- Avoid duplicated state.
- Avoid unnecessary global state.
- Keep IPC calls inside a dedicated service layer.

Do not expose raw Tauri APIs throughout the component tree.

Create typed wrappers for IPC commands and events.

All event subscriptions must have appropriate cleanup behavior.

Do not place substantial business logic directly inside React components.

# 6. Code Quality Rules

## 6.1 General

- Write readable code.
- Prefer descriptive names.
- Keep functions focused.
- Avoid unnecessary abstractions.
- Avoid duplicated logic.
- Prefer explicit behavior over clever implementations.
- Follow existing formatting conventions.
- Remove unused imports and variables.
- Handle edge cases.
- Keep comments useful and concise.

## 6.2 File and Function Size

File size is a maintainability guideline, not an arbitrary hard limit.

Prefer separating responsibilities when a file becomes difficult to understand.

Do not split files mechanically just to reduce line counts.

Avoid giant components, giant functions, and giant service modules.

## 6.3 Comments

Comments should explain:
- Why a non-obvious decision exists.
- Important constraints.
- Concurrency behavior.
- Platform-specific behavior.
- Security implications.

Do not add:
- Obvious comments.
- Excessive banner comments.
- Repetitive documentation.
- Comments that merely restate code.

# 7. Frontend Design Rules

Follow `docs/DESIGN.md`.

The visual identity is minimalist monochrome.

Mandatory restrictions:

- No neon colors.
- No unnecessary gradients.
- No excessive shadows.
- No excessive rounded cards.
- No decorative background effects.
- No unnecessary animations.
- No emoji icons.
- No generic colorful SaaS dashboard patterns.

Prefer:
- Clear typography.
- Neutral surfaces.
- Consistent spacing.
- Restrained borders.
- Functional layouts.
- Compact information presentation.
- Accessible contrast.
- Clear status indicators.

Do not invent new visual styles for individual modules.

Reuse established design tokens and components.

# 8. Configuration Standards

Project configuration must be:
- Versioned.
- Validated.
- Typed.
- Predictable.
- Portable where possible.

Never execute YAML as code.

Do not silently ignore invalid configuration fields.

Environment interpolation must be explicit and deterministic.

Secrets must use secure references.

Never write credentials directly into project configuration files.

Configuration migrations must preserve user data whenever possible.

# 9. Security Rules

Security is mandatory, not optional.

Never:

1. Store passwords or API keys in plaintext configuration files.
2. Print secrets into application logs.
3. Expose credentials in diagnostic reports.
4. Execute arbitrary shell commands without explicit shell configuration.
5. Run the application as administrator or root by default.
6. Disable operating system security mechanisms for convenience.
7. Disable TLS verification to bypass connection problems.
8. Hardcode authentication credentials.
9. Trust project configuration without validation.
10. Expose an unrestricted local network control server.
11. Introduce unrestricted frontend filesystem access.
12. Ignore path traversal risks.
13. Download and execute arbitrary scripts automatically.
14. Introduce telemetry or external data transmission without explicit product approval.

All external process execution must be explicit and auditable.

Never execute destructive filesystem or system commands without authorization.

# 10. Dependency Management

Before adding a dependency:

1. Check whether an existing dependency already provides the functionality.
2. Evaluate maintenance status.
3. Evaluate licensing.
4. Check cross-platform compatibility.
5. Evaluate security implications.
6. Consider binary size and runtime overhead.
7. Consider whether the dependency is necessary.

Do not add dependencies for trivial functionality.

Do not replace an established library without a clear technical reason.

Pin or constrain dependencies appropriately and preserve lockfiles.

Do not perform major dependency upgrades without justification and testing.

# 11. Database and Persistence

- Use versioned SQLite migrations.
- Never modify production schema assumptions without migrations.
- Avoid destructive migrations.
- Use parameterized SQL queries.
- Handle transactions explicitly.
- Avoid blocking database operations.
- Preserve project configurations during upgrades.
- Handle database initialization failures.
- Do not store secrets in SQLite unless specifically protected by an approved encryption design.

Never silently discard existing user data.

# 12. Logging and Diagnostics

Logs are a primary source of debugging information.

Requirements:

- Preserve stdout/stderr distinction.
- Use structured internal logging.
- Include timestamps.
- Include project and service identifiers.
- Avoid sensitive information.
- Bound memory consumption.
- Implement log rotation.
- Handle high-volume output.
- Preserve original error context.

Diagnostics must distinguish:
- Confirmed facts.
- Detected symptoms.
- Potential root causes.
- Suggested actions.

Never present an unverified hypothesis as a confirmed root cause.

Do not automatically execute diagnostic suggestions.

# 13. Testing Requirements

Every meaningful feature must include appropriate tests.

Required test categories:

- Unit tests.
- Integration tests.
- Error handling tests.
- Regression tests.
- Platform-specific tests where applicable.

Critical process management scenarios must be tested:

- Missing executable.
- Invalid working directory.
- Port conflicts.
- Process startup failure.
- Unexpected process termination.
- Dependency failure.
- Startup timeout.
- Shutdown timeout.
- Process tree cleanup.
- Large stdout/stderr output.
- Cancellation.
- Concurrent start and stop requests.

Do not claim a test passed unless it was actually executed.

Do not remove or weaken existing tests merely to make implementation pass.

Do not mock the exact behavior that a critical integration test is supposed to validate.

# 14. Cross-Platform Requirements

DevDeck targets:
- Windows.
- Linux.
- macOS.

Do not assume:
- Executable paths are identical.
- Shell behavior is identical.
- Signals are identical.
- Process termination works identically.
- Filesystem paths use the same format.
- Environment variables behave identically.

Use platform abstraction modules when behavior differs.

Do not introduce unnecessary platform-specific branches into domain logic.

Platform-specific code must be isolated and tested.

# 15. Git and Repository Rules

- Follow the existing branch and commit conventions.
- Do not reset the user's working tree.
- Do not discard uncommitted changes.
- Do not force-push.
- Do not rewrite Git history without explicit authorization.
- Do not modify unrelated files.
- Do not commit generated artifacts unnecessarily.
- Do not commit secrets, credentials, or local environment files.
- Review changed files before reporting completion.

Never assume the repository is clean.

# 16. Forbidden Agent Behaviors

The following actions are prohibited unless explicitly authorized by the user.

## Architecture

- Replacing the core architecture.
- Introducing a new framework without approval.
- Rewriting major modules without justification.
- Creating unnecessary abstraction layers.
- Introducing microservices.
- Bypassing adapter contracts.
- Moving business logic into the frontend.

## Code Modification

- Replacing entire files unnecessarily.
- Deleting existing functionality.
- Removing tests to avoid failures.
- Introducing placeholder implementations as completed features.
- Adding fake or hardcoded runtime data.
- Leaving critical TODOs while claiming completion.
- Silently changing public interfaces.
- Modifying unrelated modules.

## System Operations

- Running destructive commands.
- Deleting user data.
- Killing unrelated processes.
- Changing system-wide environment variables.
- Installing global packages without authorization.
- Changing firewall or network security settings.
- Modifying SSH configuration or credentials without authorization.
- Disabling security protections.

## Product and Design

- Expanding product scope without approval.
- Adding features not requested or required.
- Introducing unnecessary dependencies.
- Changing the design system.
- Adding telemetry.
- Adding cloud synchronization.
- Adding AI automation to core workflows.

# 17. Agent Workflow

For each task, follow this process.

### Step 1 — Inspect
Read relevant documentation and inspect existing code.

### Step 2 — Understand
Identify requirements, affected modules, dependencies, and potential risks.

### Step 3 — Plan
Create a concise implementation plan.

For larger changes, describe:
- Files affected.
- Architecture impact.
- Tests required.
- Potential migration or compatibility concerns.

### Step 4 — Implement
Make focused changes.

Do not introduce unrelated refactoring.

### Step 5 — Validate
Run relevant:
- Formatting.
- Linting.
- Type checking.
- Unit tests.
- Integration tests.
- Build checks.

### Step 6 — Review
Inspect the diff.

Check for:
- Accidental changes.
- Security issues.
- Unused code.
- Missing tests.
- Architectural violations.
- Incomplete implementations.

### Step 7 — Report
Provide a concise completion report.

Include:
- What was implemented.
- Files changed.
- Tests executed.
- Test results.
- Known limitations.
- Remaining work.

# 18. Handling Uncertainty

When requirements are unclear:

- Do not invent product requirements.
- Do not silently make high-impact architectural decisions.
- Prefer the smallest reversible implementation.
- Explain assumptions.
- Ask for clarification when the decision materially affects architecture, security, data, or user experience.

For low-risk implementation details, use reasonable defaults and document important assumptions.

# 19. Completion Criteria

A task is not complete merely because code has been written.

A task is complete only when:

1. The requested functionality is implemented.
2. Existing architecture is respected.
3. Relevant tests pass.
4. Error handling is implemented.
5. Security requirements are respected.
6. No unrelated functionality is broken.
7. The implementation has been reviewed.
8. Remaining limitations are reported honestly.

Never claim that something works without sufficient validation.

---

**End of Agent Engineering Guidelines — DevDeck v0.1.0**
