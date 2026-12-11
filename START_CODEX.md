# First Codex session

In VS Code, open the project folder and a terminal in its root. Use PowerShell on Windows:

```powershell
Get-Location
Get-ChildItem -Force
git --version
codex --version
```

If this is a new standalone directory (not within an existing repository), initialize Git with `git init`. Do not create a second repository inside an existing one. Start Codex with `codex`. If the CLI supports `/skills`, use it or type `$` to inspect skill discovery; use the actual names exposed (including namespaces). If unavailable, ask Codex to list accessible installed skills and MCP tools. Use normal permissions; do not grant blanket access. Restart the session if project instructions/plugins were added after startup and are not visible. Do not copy globally installed plugin files into this repository. No custom skill is necessary at this stage.

## Paste this prompt into Codex (not the PowerShell shell)

```text
Read AGENTS.md, IMPLEMENTATION.md in full, PRODUCT.md, DESIGN.md and README.md. Inspect the current repository and available local toolchain. Treat the existing implementation plan as the approved baseline, not an invitation to redesign the product.

Discover actual installed skill names and instructions. Use Superpowers to route the workflow (using-superpowers if available), apply Karpathy guidelines to coding changes, and use Ponytail only if a real dependency or complexity decision requires it. Impeccable is for UI work, not this foundation task. Graphify is optional and must not index or transmit anything without my explicit approval; REA is not needed for this greenfield task. No redundant brainstorming or master-plan rewrite.

Start with M0.1 only: check Git status and tool versions, identify blockers, initialize the minimal pnpm/Cargo workspace foundation and project documentation as appropriate, and record progress in docs/PROGRESS.md. Do not delete or overwrite unrelated work. Define acceptance criteria and run the checks that actually exist; report exact results. Do not install global tools, configure remote services, push, publish, or bypass sandbox/security. Use synthetic data only. If a toolchain is missing, continue independent work and report the blocker.

When M0.1 is complete, summarize the files changed, verification results, risks and next task (M0.2). Stop there for review. Do not start implementing real credential collection, encryption protocols, mobile apps or sync in this session.
```

## Subsequent sessions

Ask Codex to read AGENTS.md and docs/PROGRESS.md, then select the next unfinished task, using the phase routing in IMPLEMENTATION.md. Examples: `$test-driven-development Implement M1.2 on synthetic fixtures only`; `$systematic-debugging Investigate the failing origin-validation fixture, reproduce before fixing`; `$impeccable audit Review the trusted extension popup for accessibility and edge cases`; `$entry-ponytail Review this working change for avoidable complexity without changing security behavior`; `$verification-before-completion Verify the current milestone against its acceptance criteria using fresh command output`. Invoke only actual available skills. Plain-language requests work when explicit syntax is unavailable.
