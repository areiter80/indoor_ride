---
name: ui-review
description: Evidence-based 6-pillar audit of an implemented frontend (copywriting, visuals, color, typography, spacing, experience design). Scores each pillar 1-4, names the top priority fixes with file:line evidence, and writes UI-REVIEW.md. Use when asked to review, audit, grade or critique UI that has already been built, as code or as a running app, in web stacks (React, Vue, Svelte, Astro, plain HTML/CSS, Tailwind) or SwiftUI. Works on any project and needs no workflow tooling.
argument-hint: "[path, route or component] [--baseline <spec file>] [--url <app url>]"
---

# UI Review

A retroactive, adversarial visual and interaction audit of UI that has already been built. It scores what exists, not what was intended.

Adapted from the `ui-review` command and `ui-auditor` agent of GSD (https://github.com/jnuyens/gsd-plugin, MIT, commit 71fcd2c). GSD's phase system, SDK calls and automatic commits are removed. The audit method, scoring and report format are kept. The search patterns are widened beyond React to other web stacks and SwiftUI.

## Stance

Assume every pillar has failures until screenshots or code prove otherwise. The starting hypothesis is that the UI diverges from its design baseline. Surface every deviation.

How UI audits go soft (avoid all of these):
- Averaging pillar scores upward so no single score looks too damning
- Accepting "the component exists" as evidence the UI is correct, without checking spacing, color or interaction
- Eyeballing layout instead of checking it against the baseline's breakpoints and spacing scale
- Treating brand-correct primary colors as a full pass on color without checking the 60/30/10 distribution
- Stopping at 3 priority fixes when 6 or more issues exist

Classify every finding:
- **BLOCKER**: pillar score 1, or a defect that breaks a user's task. Must fix before shipping.
- **WARNING**: pillar score 2-3, or a defect that degrades quality without breaking a flow. Fix recommended.

Every scored pillar needs at least one specific finding that justifies its score.

## Step 1: Scope and context

1. **Scope.** Use the path, route or component the user named. Otherwise audit the whole frontend: find its roots (`src/`, `app/`, `components/`, `pages/`, `views/`, `lib/`, or for Swift the folders holding `View` types).
2. **Project instructions.** Read `CLAUDE.md` if present and follow it. If `.claude/skills/` or `.agents/skills/` exists, read the `SKILL.md` of each skill there that bears on UI. Do not load very large `AGENTS.md` files whole.
3. **Design baseline.** Look for one in this order and use the first found:
   - the file given with `--baseline`
   - `UI-SPEC.md`, `DESIGN.md`, or a design-system or style-guide doc in the repo
   - design tokens: `tokens.json` or `design-tokens.*`, CSS custom properties in the global stylesheet, `theme` or `theme.extend` in `tailwind.config.*`, an asset catalog of named colors or a `Theme`/`Tokens` type in Swift

   With a baseline, audit against it specifically. Without one, audit against the abstract standards below, and say so in the report.
4. **Stack.** Note the framework and the file types to search (for example `*.tsx,*.jsx` or `*.vue` or `*.svelte` or `*.astro` or `*.html,*.css,*.scss` or `*.swift`).

## Step 2: Screenshots (when possible)

1. **Find the app.** Use `--url` if given. Otherwise probe the usual dev ports (3000, 5173, 4321, 4200, 8080) with `curl -s -o /dev/null -w "%{http_code}"`. Do not start a dev server yourself unless the user asks.
2. **Keep screenshots out of git.** Before the first capture, create `.ui-review/` at the project root with a `.gitignore` containing a single `*`, and save all captures there.
3. **Capture.** Use whichever browser tool is available (a Playwright MCP server, the Playwright library, or another browser tool), or else `npx playwright screenshot <url> <file> --viewport-size=W,H` if Playwright is installed. Take desktop 1440x900, tablet 768x1024 and mobile 375x812, plus each route or component in scope. Look at every capture and use what you see as evidence.
4. **No app or no browser:** run a code-only audit and state in the report that no screenshots were taken. For SwiftUI, use simulator screenshots the user provides, if any.

Flag anything that needs human judgment (brand feel, tone) as `needs human review` instead of scoring it on taste.

## Step 3: Score the six pillars

Search with the Grep tool (or `rg`) over the files in scope. The patterns below are starting points: adapt them to the stack and follow what they turn up.

**Score definitions**
- **4 Excellent:** no issues found, exceeds the baseline
- **3 Good:** minor issues, baseline substantially met
- **2 Needs work:** notable gaps, baseline partially met
- **1 Poor:** significant issues, baseline not met

### Pillar 1: Copywriting
- Generic labels: `Submit|Click Here|\bOK\b|Cancel|Save` used without context, such as a "Save" with nothing saying what is saved
- Empty states: `No data|No results|Nothing|Empty`, and whether each one tells the user what to do next
- Errors: `went wrong|try again|error occurred`, and whether each one says what happened and how to recover
- With a baseline, compare every declared CTA, empty-state and error string against the real strings.

### Pillar 2: Visuals
- Is there one clear focal point on each main screen?
- Is hierarchy carried by size, weight or color differences, rather than everything at equal emphasis?
- Do icon-only buttons have accessible names (`aria-label`, `title`, or `.accessibilityLabel` in SwiftUI) or tooltips?

### Pillar 3: Color
- Accent usage count: `text-primary|bg-primary|border-primary`, or the project's accent token or variable
- Hard-coded colors: `#[0-9a-fA-F]{3,8}\b|rgba?\(|hsla?\(` outside the token or theme files; in SwiftUI, `Color\(red:|UIColor\(red:|Color\(hex`
- With a baseline, check that the accent appears only on the elements it declares. Without one, flag accent overuse (more than 10 distinct elements) and every hard-coded color.
- Check the rough 60/30/10 split of dominant, secondary and accent colors, and text contrast where screenshots allow.

### Pillar 4: Typography
- Distinct sizes: `text-(xs|sm|base|lg|xl|[2-9]xl)`, `font-size:` values, or SwiftUI `.font(` and `Font.system(size:`
- Distinct weights: `font-(thin|light|normal|medium|semibold|bold|extrabold|black)`, `font-weight:`, or SwiftUI `.fontWeight(`
- With a baseline, check that only the declared sizes and weights are used. Without one, flag more than 4 sizes or more than 2 weights. In SwiftUI, prefer semantic text styles (`.body`, `.headline`) that scale with Dynamic Type over fixed sizes.

### Pillar 5: Spacing
- Spacing utilities: `\b(p|px|py|pt|pb|pl|pr|m|mx|my|mt|mb|gap|space-[xy])-`. Count them and look for an inconsistent mix.
- Arbitrary values: `\[[0-9.]+(px|rem)\]`, raw `px` margins and paddings in CSS, or SwiftUI `.padding(` with literal numbers outside a spacing scale
- With a baseline, check every value against its spacing scale. Without one, flag arbitrary values and inconsistent patterns.

### Pillar 6: Experience design
- Loading: `loading|isLoading|pending|skeleton|Spinner|ProgressView`
- Errors: `error|isError|ErrorBoundary|catch|\.alert\(`
- Empty: `empty|isEmpty|no .* found|length === 0|\.isEmpty|ContentUnavailableView`
- Also check: disabled states on actions that can't run yet, confirmation before destructive actions, focus and keyboard handling, and touch targets of at least 44x44 pt on mobile
- Score on whether loading, error and empty states exist for every data-driven view, plus disabled states and destructive-action confirmation.

## Step 4: Third-party component check (shadcn/ui only)

Run this only if `components.json` exists and declares registries other than the official shadcn one (its `registries` field). For each component installed from such a registry, search its local source for:

- `fetch\(|XMLHttpRequest|navigator\.sendBeacon`: network access from a UI component
- `process\.env`: environment variables reachable from the UI
- `eval\(|new Function|Function\(`: dynamic code execution
- `import\(.*https?:`: remote dynamic imports
- single-letter names throughout unminified source: possible obfuscation

For each flagged component, add a `## Third-party Component Safety` section listing the component, registry, flagged lines and risk category, and deduct 1 point from Experience design per flagged component (minimum score 1). If all are clean, note "N third-party components checked, no flags". If there's no `components.json` or no third-party registry, skip this step and leave the section out.

## Step 5: Write UI-REVIEW.md

Write the report to the project root, or to the path the user named, using the Write tool. If a `UI-REVIEW.md` from an earlier run of this skill exists, read its scores first, add a "Change since last review" column, then replace it. If an existing `UI-REVIEW.md` was not written by this skill, write `UI-REVIEW-<YYYY-MM-DD>.md` instead.

```markdown
# UI Review: {project or scope}

**Audited:** {date}
**Scope:** {paths, routes or components}
**Baseline:** {file used / abstract standards}
**Screenshots:** {captured at {url} / not captured: {reason}}

---

## Pillar Scores

| Pillar | Score | Key finding |
|--------|-------|-------------|
| 1. Copywriting | {1-4}/4 | {one line} |
| 2. Visuals | {1-4}/4 | {one line} |
| 3. Color | {1-4}/4 | {one line} |
| 4. Typography | {1-4}/4 | {one line} |
| 5. Spacing | {1-4}/4 | {one line} |
| 6. Experience design | {1-4}/4 | {one line} |

**Overall: {total}/24**

---

## Priority Fixes

1. **{specific issue}** ({BLOCKER/WARNING}): {user impact}. Fix: {concrete change}
2. ...
3. ...
{list every BLOCKER, then the most important WARNINGs; at least 3}

---

## Detailed Findings

### Pillar 1: Copywriting ({score}/4)
{findings with file:line references}

### Pillar 2: Visuals ({score}/4)
{findings, with screenshot references where captured}

### Pillar 3: Color ({score}/4)
{findings with usage counts}

### Pillar 4: Typography ({score}/4)
{findings with the size and weight distribution}

### Pillar 5: Spacing ({score}/4)
{findings with the spacing analysis}

### Pillar 6: Experience design ({score}/4)
{findings with the state-coverage analysis}

### Needs human review
{items left to judgment, if any}

---

## Files Audited
{list of files examined}
```

## Step 6: Report back

In the chat, give the overall score, the pillar table, the priority fixes and the report's path. Do not change any code during the review. Offer to fix the priority items if the user wants.

## Quality bar

- **Evidence-based:** every score cites specific files, lines, class patterns or screenshots.
- **Actionable:** "Change `text-primary` on the decorative border to `text-muted`", not "fix colors".
- **Fair:** 4/4 is achievable; 1/4 means real problems, not perfectionism.
- **Proportional:** more detail on low-scoring pillars, brief on passing ones.
