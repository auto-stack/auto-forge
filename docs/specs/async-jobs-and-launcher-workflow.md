# Async Background Jobs & Launcher Workflow (`SD-ASYNCJOBS-01`)

> Implements [PLAN-021](../plans/archive/021-async-background-jobs-and-launcher-workflow.md). Defines non-blocking 8 MB background worker execution for AI proposals, prototype trial staging, and standalone `.exe` bundling alongside Launcher project-open and trial-before-accept workflows.

## 1. Non-Blocking Background Jobs (`crates/forge-studio/src/jobs.rs`)

- `BackgroundJobManager` runs `AiProposal`, `CreatePrototypeTrial`, and `BuildStandaloneBundle` on dedicated 8 MB worker threads (`std::thread::Builder`) communicating exclusively via `Send` snapshots/replies over `mpsc` channels (`ForgeProject`, `ForgeAppSession`, and `PreviewSession` remain strictly on the main thread).
- Streaming deltas (`StreamEvent::MessageStart`, `ContentBlockDelta`, `MessageDelta`, `MessageStop`) update `JobProgress { stage, stream_chars, preview_text }` live during UI redraws via `StudioRuntime::poll_background_jobs()` and `StudioShell::poll_background_jobs()`.
- Shared `CancelToken` cancels active AI, trial generation, or bundle export immediately (`CancelAi` / `CancelExport` / `CancelTrial`). Late completions from cancelled jobs or superseded project revisions (`submitted_revision_seq != project.revision.seq`) are discarded before mutating `AgentOrchestrator` (`stage_provider_reply`), `StudioRuntime`, or `PrototypeCoordinator`.

## 2. Launcher Arbitrary Open & Trial-Before-Accept (`crates/forge-studio/src/launcher.rs`, `compositor.rs`)

- **Open Existing Project**: `launcher-open-path` (`text_input`) + `launcher-open-btn` validates any directory path via `StudioShell::open_project_workspace`; valid projects transition into Workspace and update `RecentProjectsStore`, while missing or invalid paths keep the Launcher open with an inline status error.
- **Trial-Before-Accept**: `CreatePrototype` stages the prototype via `PrototypeCoordinator::prepare_prototype_async` + `submit_prototype_from_reply` (zero files written to `target_root`) and surfaces a trial preview card with `launcher-trial-interact` (`Try Interaction`), `launcher-trial-accept` (`Accept & Create Project`), and `launcher-trial-discard` (`Discard / Retry Prompt`). Discarding removes all staging state with zero workspace directory writes and preserves `selected_kind`, `project_name`, and `prompt_draft`; retrying allocates monotonic request IDs cleanly.
