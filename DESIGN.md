# DESIGN.md — Interface direction

Status: proposed starting design context; refine with Impeccable during M1/M3/M5. No final visual identity is approved. `IMPLEMENTATION.md` governs trust boundaries. `PRODUCT.md` describes audience and goals.

## Direction

Calm, compact, precise, original privacy-tool aesthetic. Prioritize recognizable controls, clear site identity, legible typography, consistent spacing and restrained visual emphasis. Use a neutral surface palette with one distinct accent and semantic colors accompanied by text/icons. Support light/dark and system preference; validate contrast rather than hard-code untested color claims. Local assets only; no proprietary brand imitation, remote fonts or trackers. Tailwind, selected shadcn/ui and Lucide on web/desktop; native design conventions on mobile.

## Surfaces

| Surface | Core requirements |
|---|---|
| Inline website icon | Non-disruptive, keyboard-accessible, one per relevant field; no master password, secret preview or authorization inside the page DOM. Launch trusted selector. |
| Trusted extension popup/page | Site origin, lock status, scoped login selection, permission status, save/update consent, generator and safe error states. |
| Desktop onboarding/unlock | Explain local storage, master passphrase and backup limitations; explicit consent and no false recovery promise. |
| Desktop vault | Searchable login list (no password values), entry details, user-initiated reveal/copy, editor, generator, lock, settings and encrypted backup/restore. |
| Mobile | Native provider prompts and OS identity checks; clear locked, empty and unsupported states; respect OS accessibility and lifecycle. |

## Interaction and accessibility

WCAG 2.2 AA target: keyboard navigation, visible focus, semantic labels, readable contrast, screen reader announcements, zoom/reflow, reduced motion; no hover-only actions. Password reveal defaults off; clipboard action shows feedback with truthful OS-dependent clearing limits. Use clear primary actions, reversible cancel paths and confirmation for destructive operations. Do not expose usernames, URLs or secrets outside authorized context. Inline Shadow DOM protects styles, not security. Avoid fake trusted UI, untrusted iframe master prompts and deceptive native/browser lookalikes.

Design states: onboarding, loading, empty vault, locked, unlocked, no match, disabled site, unsupported form, expired authorization, stale revision, wrong password, missing or incompatible native host, successful save, failed restore, offline and retry. Error copy should explain next action without sensitive details. Navigation/race changes must cancel stale authorization. Do not use color alone to convey state.

The trusted fixture popup puts save review near the top. The review uses a full bordered surface, action-specific heading, verified origin and masked account details. Save or Update and Not now share the main action row. The site preference sits below it. The desktop vault uses a tinted search and results pane beside the record editor, with the current record visibly indicated. The inline launcher uses the same green accent palette.

The fixture submission offer uses a short toolbar indicator and a single Review current login button. The website launcher remains a direct path to the trusted surface. The account preview and explicit Save or Update stay in that surface.

On the identifier-only fixture, the toolbar shows the verified site beneath **Continue to the password step**. The page's Continue link is the next action. Account selection remains on the reviewed login route.

## UI review checklist

Check controlled fixtures at narrow extension popup and desktop window sizes, keyboard-only workflows, screen reader, zoom, dark mode, reduced motion, high contrast, and unusual/long content. Use synthetic screenshots only. Impeccable `shape` for new surfaces, `harden` for edge cases, `audit` for accessibility/performance and `polish` after behavior is stable. Verify actual subcommands locally. Accessibility and visual audits supplement rather than replace security tests. Record tokens/component decisions here after real implementation, avoiding a speculative design system.
