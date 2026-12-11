# PRODUCT.md — Product context

Status: proposed product brief for Impeccable and engineering. `IMPLEMENTATION.md` is authoritative for requirements, priority and security. Brand/name not yet chosen; use a neutral placeholder and original assets.

## Product and audience

A local-first, offline-first, account-free password manager inspired by the ease of Proton Pass and the local ownership of KeePass. Target privacy-conscious people who want straightforward credential storage, familiar browser integration and control of backups without a centralized vault. The first release targets Windows and Chrome/Edge; other desktop platforms and mobile follow the implementation plan. Local storage is not inherently safer than encrypted cloud storage, and not every website can be supported.

## Jobs to be done

- Create and unlock a local encrypted vault, understand that a lost passphrase/backup can mean permanent data loss.
- Add and manage logins, search, generate strong passwords, lock the vault and make encrypted backups.
- Discover an inline icon on a supported enabled site, select a matching login in trusted UI and approve filling; remain in control of sign-in.
- Save or update a login only after explicit consent; understand whether a save succeeded, failed or was cancelled.
- Later, use native Android/iOS provider experiences and optionally pair devices over a reviewed authenticated local network workflow.

## Experience priorities

Trust, clarity, control, reliability and speed, in that order. Core tasks work offline. Explain which device holds data, why permissions are requested and where recovery is possible. Show actionable states for missing native host, locked vault, denied access, no matching logins, unsupported site and failed backup. Avoid fear-based copy, false guarantees, forced accounts, dark patterns, automatic submission or unrequested credential capture.

## Scope and success

P0 is the encrypted desktop vault plus browser extension, user-approved save/fill, generator, search, lock and encrypted backup/restore. No production cloud backend or mandatory signup. Mobile and sync are not MVP. Use synthetic data during development; independent security review is required for real data. Measure the functional, performance, accessibility and negative security criteria in the implementation plan. No business model or product name is decided here.
