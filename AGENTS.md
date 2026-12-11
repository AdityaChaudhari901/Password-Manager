# AGENTS.md — Local-first password manager

These instructions apply throughout this repository. Read them at the start of each session. This file sets engineering policy; `IMPLEMENTATION.md` is the detailed product and technical contract, not a replacement for these rules.

## Start of every session

1. Inspect the working directory, Git status and existing files without discarding changes. Read `IMPLEMENTATION.md` (especially sections 0, 5, 17, 18 and 21–24), and `docs/PROGRESS.md` if present. Read `PRODUCT.md` and `DESIGN.md` for UI work. Consult existing ADRs and threat model for affected boundaries.
2. Select the next unfinished task ID. State the scope, relevant available skills, acceptance criteria, assumptions and checks. For an empty repository start M0.1; do not scaffold later phases in advance. If the plan already resolves the design, do not repeat brainstorming or rewrite the entire roadmap.
3. Discover installed skill names and read applicable SKILL.md instructions. If a skill or optional MCP tool is missing, report it and proceed with local tools where safe. Do not invent commands or assume subagents/hooks are enabled. Use skill names as exposed by the session (including any namespace).
4. Make a small verified change. Update `docs/PROGRESS.md` with actual command results, blockers and next task. Pause at security design/release approval gates, not for routine reversible edits.

## Non-negotiable security rules

- No cloud credential storage, hosted vault backend, telemetry, tracking or external credential transmission. Development uses synthetic credentials and controlled fixture sites only until independent security review and human release authorization. Never access existing real browser profiles or vaults for tests.
- Never log, commit, paste or send secrets, vault data, recovery material, browsing records, or private keys to agents, external MCP services or test artifacts. Do not persist secrets in extension storage, UI state stores or plaintext files. Never request a real master password in the browser DOM.
- SQLCipher is the sole production vault; verify active encryption. No plaintext SQLite or mock fallback. Rust owns keys and lock state; narrow IPC and Tauri capabilities; no generic shell/file/SQL endpoints. Respect trusted UI consent, verified origin/tab/frame/document and fail-closed behavior. No silent fill, auto-submit, hidden-field filling or broad capture.
- Do not create custom crypto or pairing protocols without reviewed design. Use established libraries, explicit validation, secure RNG, bounded parsing and negative tests. Human review is required before changing crypto, IPC trust, credential capture/release, permissions, recovery, or sync security design. Independent review and remediation are mandatory before real-data/public use.
- Never remove security checks for simplicity, passing tests or UX polish. No destructive commands against user data, broad permission grants, disabling sandboxing, unapproved uploads or releases.

## Skill routing (use only applicable skills)

- **Superpowers** controls the development workflow: use `$using-superpowers` if available for routing; `$writing-plans` only for an unresolved complex slice; `$test-driven-development` for behavioral code; `$executing-plans` for ordered work; `$systematic-debugging` for failures; `$requesting-code-review` for significant changes; `$verification-before-completion` before claiming completion. Use other Superpowers skills only when their documented triggers apply. Do not run overlapping execution modes simultaneously.
- **Karpathy**: apply `$karpathy-guidelines` to code changes. Identify assumptions, minimize scope, preserve unrelated code, and prove outcomes. Routine selection may be automatic; explicitly request it for important changes if needed.
- **Ponytail**: use `$entry-ponytail` for meaningful dependency/complexity reviews or simplification of working code. Request the routed workflow by intent, not invented commands. Default mode is sufficient; no broad cleanup or weakening security. Run after correctness is established unless evaluating a new dependency.
- **Impeccable**: use `$impeccable` only for UI tasks. Read `PRODUCT.md` and `DESIGN.md`; choose a relevant subcommand, e.g. `shape`, `harden`, `audit` or `polish`, after verifying availability. Never trade trusted authorization for a prettier inline popup.
- **Graphify**: optional and only after repository configuration and explicit approval for external indexing/data access. Scope to authorized source and synthetic fixtures; exclude vaults, keys, secrets, real credentials, user files, private logs and profiles. Check actual tool schemas and index freshness; validate findings against local code/tests. Use local search if not configured.
- **REA**: optional for authorized existing system/reference analysis only. Discover exact installed skills first; prefer public docs/authorized open-source references; do not inspect live credential data, bypass controls or copy proprietary code/assets. Not required for greenfield tasks.

Security/project requirements outrank plugin preferences. Use one lead workflow, one targeted specialist when needed, and one combined review/verification pass; avoid duplicate plans/reviews. If a skill requires an approval checkpoint, honor it. Parallel tasks must have non-overlapping ownership and be free of secret data; no parallel edits to shared schemas/security interfaces before contracts are reviewed.

## Engineering and verification

- Windows + Chrome/Edge first. Keep approved WXT/React/TypeScript, Rust/Tauri, SQLCipher architecture. Mobile, sync, KDBX, biometrics and other advanced features follow the original milestone gates. Document justified changes in `docs/DECISIONS.md` before implementing them.
- Use existing modules, minimal dependencies, strict types, typed IPC, parameterized DB operations, atomic changes, meaningful error states and accessible UI. Pin compatible versions and lockfiles; verify licenses and platform APIs. Do not add abstractions without a current use case.
- Tests: red/green/refactor for behavior where feasible; add positive and negative cases, and fresh test/build output before declaring done. Commands in the plan are proposed until scripts exist. Never invent test results, skip failed checks silently or claim security from tooling alone.
- Do not modify unrelated files or create Git commits, push, publish, configure remote access or provision services without authorization. Keep progress/ADR/threat-model evidence current. Read `DESIGN.md` for UI specifics, but the implementation security contract always wins.
- The repository owner authorizes committing and pushing each verified main implementation to the configured GitHub upstream. Use a structured commit message and verify the push. Security and release approval gates still apply.

## Session handoff

Report task IDs, actual changes, commands and results, security/negative tests, blockers, decisions and the next task. Distinguish implemented, verified, blocked and awaiting human review. Do not advance dependent tasks past a failed prerequisite. No production release without human approval.
