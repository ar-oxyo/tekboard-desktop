---
name: TekBoard
description: Riso — two print inks on warm stock, a working sheet for Epitech students
colors:
  riso-blue: "#006bab"
  riso-blue-dark-stock: "#4aa3e3"
  fluo-orange: "#ff6c2f"
  fluo-orange-dark-stock: "#ff7a45"
  paper: "#f3efe6"
  paper-panel: "#ebe6da"
  paper-surface: "#f9f7f1"
  paper-line: "#ddd6c7"
  ink: "#1d1b19"
  ink-muted: "#58534b"
  ink-faint: "#6b655a"
  black-stock: "#181715"
  black-stock-panel: "#121110"
  black-stock-surface: "#201f1c"
  black-stock-line: "#2e2c28"
  paper-ink: "#efeae0"
  ok-light: "#0f7044"
  warn-light: "#a8450b"
  danger-light: "#b92a37"
  teal-chart: "#00838a"
  riso-aqua: "#5ec8e5"
  riso-sun: "#ffb511"
  riso-pink: "#ff48b0"
  riso-green: "#00a95c"
  riso-red: "#f15060"
typography:
  display:
    fontFamily: "Archivo Variable, Inter Variable, system-ui, sans-serif"
    fontSize: "28px"
    fontWeight: 700
    lineHeight: "34px"
    letterSpacing: "-0.015em"
    fontVariation: "'wdth' 78"
  headline:
    fontFamily: "Archivo Variable, Inter Variable, system-ui, sans-serif"
    fontSize: "22px"
    fontWeight: 700
    lineHeight: "28px"
    letterSpacing: "-0.01em"
    fontVariation: "'wdth' 78"
  title:
    fontFamily: "Inter Variable, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 600
    lineHeight: "19px"
  body:
    fontFamily: "Inter Variable, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: "19px"
    fontFeature: "'cv11', 'ss01', 'tnum'"
  label:
    fontFamily: "Inter Variable, system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: "16px"
  mono:
    fontFamily: "JetBrains Mono Variable, ui-monospace, monospace"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: "16px"
rounded:
  sm: "4px"
  btn: "6px"
  card: "12px"
  full: "9999px"
spacing:
  row: "28px"
  row-roomy: "36px"
  section-gap: "36px"
  column-gap: "48px"
  page-x: "40px"
components:
  button-primary:
    backgroundColor: "{colors.ink}"
    textColor: "{colors.paper}"
    rounded: "{rounded.btn}"
    height: "32px"
    padding: "0 12px"
  button-secondary:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    rounded: "{rounded.btn}"
    height: "32px"
  nav-item-active:
    backgroundColor: "rgb(0 107 171 / 0.12)"
    textColor: "{colors.ink}"
    rounded: "{rounded.btn}"
    height: "28px"
  tooltip:
    backgroundColor: "{colors.ink}"
    textColor: "{colors.paper}"
    rounded: "5px"
    typography: "{typography.label}"
---

# Design System: TekBoard

## Overview

**Creative north star: the student print shop's working sheet.** TekBoard is set like a sheet printed in two Riso passes on uncoated stock: black ink for words and structure, **Riso blue** for what you can act on (selection, focus, links, progress, the active place), **fluorescent orange** for what is pressing (a hand-in close, "now", something late). Where the two inks meet, they overprint. The interface is quiet by default; ink appears only where it means something, so a glance tells you what is due and what is yours to act on.

It is an Operate surface: a desktop tool opened every morning beside VS Code and a terminal, used for hours, often under deadline. Density is high but calm: 13px body, 28–36px rows, hairlines and spacing instead of boxes. It refuses the grey-panel-plus-violet SaaS dashboard, card grids, gradient text, glows and glass.

The signature design ("Riso", id `aurora`) exists in **light** (warm paper) and **dark** (black stock), plus "system". Four **ambiances** reuse the whole Riso system with other inks, each in light and dark: **Sauge** (green + amber, calm), **Ardoise** (cool slate, cyan + orange, focus), **Prune** (wine + mustard, evening), **Sumi** (black ink, vermilion + gold, minimal). They only redefine colour tokens (`:root[data-theme=…]` and `…[data-mode="light"]` in `index.css`); the two-ink rule holds in each (`accent` = action, `accent-2` = urgency). Flat and Cozy stay as legacy dark designs; Neon and Terminal sit in a folded "Obsolètes" group of the picker. A new ambiance = one dark block + one light block + its id in `settings.rs::THEMES` and `LIGHT_DESIGNS` (`lib/appearance.ts`), every text token checked at 4.5:1.

## Colors

Tokens live in `src/styles/index.css`: `@theme` holds the dark values, `:root[data-mode="light"]` the paper values. Components only ever use the semantic names (`bg`, `panel`, `surface`, `raised`, `hover`, `line`, `line-strong`, `fg`, `muted`, `faint`, `accent`, `accent-strong`, `accent-soft`, `accent-2`, `ok`, `warn`, `danger`, `info`, `ink`, `well`, `chart-2`).

### Primary
- **Riso Blue** (#006bab on paper, #4aa3e3 on black stock; `accent`, text-safe `accent-strong`): action and selection. The active sidebar place, the selected row, focus rings, links, progress fill, the caret. A row you hover takes a film of blue (`accent-soft`).

### Secondary
- **Fluorescent Orange** (#ff6c2f / #ff7a45; `accent-2`): urgency and "now". A hand-in within two days, the current-time line in Planning, a pinned project due soon, hand-in flags. As text use `warn` (#a8450b on paper), never the raw fluorescent.

### Neutral
- **Warm Paper** (#f3efe6) / **Black Stock** (#181715): the page ground (`bg`).
- **Panel stock** (#ebe6da / #121110): sidebar and tinted side areas (`panel`).
- **Sheet** (#f9f7f1 / #201f1c): inputs, the few real containers (`surface`); menus and dialogs sit one step up (`raised`).
- **Ink** (#1d1b19 / paper-ink #efeae0): text (`fg`); `muted` #58534b, `faint` #6b655a (≥4.5:1 on paper).
- **Hairline** (#ddd6c7 / #2e2c28; `line`) separates rows and sections; `line-strong` for borders that must hold.
- **ink/N**: translucent tints that flip with the mode (white on black stock, near-black on paper). Use `bg-ink/5`, never `bg-white/5`.
- **well**: sunken areas for code, logs and editors.

### Status
`ok` (green), `warn` (orange-brown), `danger` (red), `info` (= blue). Status is a dot plus words, never a filled pill.

### Data
Your work is blue (`accent`), other people's is teal (`chart-2`). Heatmaps step blue ink from 30% to 100%. Planning entries use Riso inks (blue, green, sunflower, aqua, red, pink, teal, purple); orange is kept for hand-ins.

### Named Rules
**The Two Inks Rule.** Blue means "you can act / this is selected", orange means "this is pressing". Never use either as decoration, and never invent a third accent.
**The Overprint Rule.** When an urgent mark sits under a hovered or selected row, the inks overprint (`.ink-urgent` uses `mix-blend-mode: var(--overprint)`: multiply on paper, screen on black stock).

## Typography

- **Display** (Archivo, wdth 78, 700, 28px/34px): the one big name on a screen (Today's "now", a project's title). Tracking -0.015em.
- **Headline** (Archivo, wdth 78, 700, 22px/28px): page titles in the page bar.
- **Title** (Inter 600, 13px): section headings (`Section`), card titles.
- **Body** (Inter 400, 13px/19px): everything else. Tabular figures on.
- **Label** (Inter 400, 12px, `faint`): metadata, column headers, group names. Sentence case, never uppercase or tracked.
- **Mono** (JetBrains Mono, 11–12px): times, dates, module codes (`G-CPE-110`), paths, hashes, counts. Mono is for data, not for looking technical.

The scale is `text-3xs` 10 · `2xs` 11 · `xs` 12 · `sm` 13 · `base` 14 · `md` 15 · `lg` 18 · `xl` 22 · `2xl` 28 · `3xl` 34. Never write `text-[13px]`.

**The Narrow Voice Rule.** Only page titles and the single most important figure or name use Archivo. Hierarchy otherwise comes from weight and tone, not size jumps.

## Layout

- App shell: sidebar 224px (52px icon rail, Ctrl+B), content centred at max 1360px with 40px side padding (56px when the content area passes 96rem), 32px top. Content never runs to the window edges.
- **Page bar**: one row with the title (or the section and its tabs, in Projects, School, Lab, Connect and Settings), a one-line context in `faint`, and actions on the right. Never a second band of tabs or a subtitle paragraph.
- Sections are separated by 36px; columns by 48px. Lists are rows on hairlines, 28–44px tall, with a column header in `label` style when they have columns.
- Layout responds to the **content width** (container queries on `<main>`), not the window, so opening Artix reflows the page. **Today** (V6b layout): date and greeting with a "Nouveau" menu, the "now" hero (status, big title, progress, one ink action, IDE and terminal), four indicator tiles (logtime, credits, work planned today, next hand-in), then the day's timeline (320px) beside project cards with tabs (under way, not cloned yet, to commit). Hand-ins, workload, quick actions and activity live in the fold below. Below 56rem of content width, everything stacks.
- Text measure stays under ~75ch in prose areas.

## Elevation & Depth

Flat by default. Depth comes from tone (paper → panel → sheet → raised) and hairlines. Only floating layers cast a shadow: `--shadow-pop` (`0 1px 2px rgb(29 27 25 / .08), 0 14px 36px -12px rgb(29 27 25 / .28)` on paper, darker on black stock) for menus, dialogs, the palette, toasts and tooltips. Glass blur exists only as an opt-in setting for overlays (legacy, off by default).

**The No Ghost Card Rule.** A surface has either a hairline or a shadow, not both, and never a coloured glow.

## Shapes

Radii are small and practical: 4px (marks, chips), 6px (`--btn-radius`: buttons, inputs, rows, nav items), 12px (`--radius-card`: cards, tiles, dialogs), 14px for the Today hero, full circles only for status dots and avatars. Hand-in dates sit in a 4px ink block when urgent. No pills for labels; no side stripes on boxes (calendar events keep their conventional colour edge).

## Components

All shared primitives are in `src/components/ui.tsx` unless noted. Reuse them before writing new markup.

### Buttons (`Button`, `IconButton`)
- **Primary:** a block of ink (`--btn-bg: fg`, text in `bg`), 32px (28px `sm`). One per screen, for the screen's main action. It is a **stamp**: a solid 2px blue-ink shadow (`--color-accent`), 3px and lifted on hover, pressed flat on click. Kept in light mode (static, free); gone when disabled.
- **Secondary:** transparent with a `line-strong` hairline. **Ghost:** text only, `ink/5` on hover. **Danger:** red tint.
- **Disabled:** 50% opacity, and always a `disabledReason`, shown as a tooltip. Never a grey button without a reason.

### Page bar (`PageHeader`)
Title + context + actions on one row. In a tabbed section it portals its context and actions into the bar App renders (`PageBarSlot`).

### Sections and rows (`Section`, `.ink-row`)
`Section` is a heading over a hairline, no box. Clickable rows use `.ink-row` (blue film on hover and focus). Row actions appear on hover or focus only.

### Cards (`Card`, `CardTitle`)
Only where a container means something: a settings group, a draggable block, a selectable tile, a chart. Never nested; never a card per list item.

### Inputs (`Input`, `Field`, `Select`)
Sheet background, 6px radius, hairline that turns blue on focus plus a 3px `accent-soft` ring (no global outline on top). Labels in `label` style above, hints below.

### Feedback
- `Notice`: an inline tinted line with an icon and an optional action: what is going on, and the way out.
- `ErrorNote`: the error, selectable, with the fix when known.
- `EmptyState`: icon, a short title, one sentence, one action. With `seed`, a `<Spot>` (a small printed figure drawn by the HUB's `CoverArt`, stable per seed) replaces the icon and the block gets `.grain-quiet`; light mode shows the icon.
- **Printed vocabulary, extracted from the HUB and kept rare**: `.grain` / `.grain-quiet` (paper tooth on a few surfaces: a hero, an empty state, a modal header; never under long text, lists, tables or forms), `<Spot>`, `.rule-print` (the first 40px of a `Section` rule, titles only). All three are off in light mode and static, so reduced motion needs nothing. `.atelier` and the HUB are unchanged. The stamp animation (`useStamp`/`celebrate`) stays HUB-only for now.
- `Skeleton` (`covers` or `rows`): the still blocks of a screen before its data, in the final layout, no shimmer (nothing that moves), instead of a bare spinner on a whole-page load (HUB, Ideas).
- **Arrivals** (`.item-in`, with `--i` as the rank): a list item or a panel rises 4px once, 28ms after the previous one (capped at 8). No loop. Off in lite mode, with animations off and under `prefers-reduced-motion`. Used on HUB cards, idea rows, the idea panel and the Settings tab body.
- **Checkbox**: native inputs are drawn with the tokens (square, `line-strong` border, accent fill, a tick made of borders); no unstyled box anywhere.
- **One level of tabs**: a section's screens are tabs in the page bar; a screen's own tabs are never a second band under it. Settings therefore carries Prompts (and Cozy Fox in developer mode) in its own tab strip; the old `prompts` and `cozy` page ids open them. The HUB project's stage is a track of segments with the current stage named above, not a row of chips that would read as tabs.
- `Meter`: a 6px bar for a share (tests passed, hours done).
- Toasts (`Toaster`): bottom right, raised, an action button when there is something to do next.
- Tooltips (`Tooltips`, mounted once): every `title` attribute becomes a tooltip printed in reverse (paper text on ink). On focus only while navigating with the keyboard.

### Navigation (`app/Sidebar.tsx`)
A flat list, no group headings: the everyday places (Today, Projects, HUB, Planning, Inbox with count), a small gap, one entry per other section (School, Stats, Lab, Connect, and Phone where the `cloud` feature is compiled in, Ctrl+0), then pinned projects (favourites, dot size = hand-in urgency), and Artix, Templates, Settings and a single health line at the foot. A section with several screens shows them as tabs in the page bar. Active place: blue film + blue icon. Shortcuts: Ctrl+1…9 sections (HUB is Ctrl+3), Ctrl+, Settings, Ctrl+K palette, Ctrl+B rail, Alt+←/→ history, Ctrl+/ shortcut sheet.

### Motion
120ms (`--dur-fast`) for hovers, 180ms (`--dur-base`) for entrances, `--ease` = `cubic-bezier(0.22, 1, 0.36, 1)`. Pages rise 4px; the blocks of Today arrive 40ms apart (`.stagger`); meters fill on appear (`.meter-fill`); cards you open rise 1px (`.lift`); menus scale from their trigger; mode and design changes cross-fade colours for 200ms; a tab's content fades in (`.anim-fade`); new cards rise (`.anim-rise`); a copy turns its icon into a check for 1.6 s (`CopyButton`); a counted tap gives a little (`.tap-pop`); ticking a task draws the logo's ring then a check (`DoneCheck`, 300ms before the task is marked). Nothing loops except a spinner or a live state. Everything stops under `prefers-reduced-motion` **and** when the user turns animations off (pref `motion`, `html[data-motion="off"]`).

### Comfort, all switchable (Settings → Appearance → Effets et confort)
- **Animations** on/off (`useMotionPref`).
- **Ambiance by the hour** (`useAutoAmbiance`, pref `autoAmbiance`, off by default): a day and an evening ambiance + mode; it overrides the display only, never the saved choice.
- **Today layout** (`useTodayLayout`, pref `today.layout`): blocks shown and their order, each indicator, the "Premiers pas" checklist; reset in one click.
- **Interface size** (`useUiScale`, pref `uiScale`, 80–150 %): the webview's own zoom, applied before the window shows.
- **Light mode** (`useLitePref`, pref `lite`): the same screens with only what is useful now. Rules for every screen:
  - Explanations under a control become its tooltip (`Field` does it; elsewhere `Hint`). Lines of context in the page bar disappear.
  - One action in sight per block; the others go to a menu ("Autres actions") or under "Plus" (`MenuMore` in menus, `More` for groups of controls, `Detail` for secondary content).
  - Technical figures (branch, last activity, module codes on cards, empty meters) step back; what needs the student (hand-in, uncommitted work, status) stays.
  - Never remove a function, never change the sidebar, never add a click to an everyday action.

### Feedback
Reversible actions confirm with a toast that has **Annuler** (project status, classification, hide/archive, planning deletions, ticking a task). The sidebar health area shows when MY Epitech last synced; a click syncs. The palette lists recent projects first and, when you type a project's name, its actions.

## HUB: l'atelier

HUB (Ideas, Constellation, Projects) is where an idea becomes a project. It keeps the whole Riso sheet and adds **a little more paper**: the same two inks for meaning, a paper tooth, and printed marks.

- **Paper tooth** (`.atelier`): two offset screens of tiny ink dots (`--atelier-grain`, set through the `--texture*` variables), on the quick capture and under the constellation only. Off in light mode (`data-lite`). Never an image, never `feTurbulence`.
- **Cover inks** (`--riso-teal`, `aqua`, `sun`, `pink`, `green`, `red`, `ink`): Riso inks that exist **only** in generated covers and group envelopes. Never on a control, a text or a state. Blue and orange keep their meaning.
- **Generated covers** (`lib/cover.ts`, `Cover` / `CoverArt` in `features/hub/marks.tsx`): two inks printed in two passes, the second through a halftone screen and 1.5–3px off register, overprinting (`--overprint`). Pattern (Trame, Anneaux, Vagues, Blocs) and pair of inks come from the project as a seed; the student may pick others (field `cover` = `<pattern>:<inks>`, nothing else is accepted).
- **Maturity mark (the signature)**: an idea is a circle that fills with ink as it matures: a dot (raw), half (explored), full (solid); a small teal square when it became a project. Other nodes: diamond = technology, dashed circle = research, ring = objective, card = resource, folded sheet = note, hexagon in teal = skill, a cover = HUB project. The same marks in lists (`MiniMark`).
- **Constellation**: a full-surface SVG under the page bar (no page scroll, so the plain wheel zooms). Threads are `line-strong` hairlines, blue when they touch the selection, **dotted blue + "Suggestion"** for Artix's proposals until accepted. Groups are soft envelopes (a hull with a thick round stroke, 13% of the group ink). Labels keep a constant size at any zoom (`--k`) and thin out when far. Floating controls (filters, zoom, minimap) sit on `surface` with a hairline; only the "new idea" input floats with a shadow.
- **Plan view**: the same nodes as rows on hairlines, by group then by kind, with what each is linked to. Light mode opens on it; nothing is lost.
- **Motion**: a new node rises out of the paper once (`.cst-new`, 180ms); the camera glides 420ms with the shared ease. Both stop when animations are off.
- **Labels on the map** never overlap: they are placed in screen pixels (`placeLabels` in `lib/hubIdeas.ts`), the hovered and chosen nodes first, then projects, then ideas by maturity; a label that fits neither under nor above its mark is left out, cut at 24 characters with the full title as the node's tooltip, and far out only the hovered or chosen node keeps one.
- **Portfolio** (HUB → Projects): projects are cover cards (16:10 print, name in Inter medium, stage on a small track of eight steps, a position and never a percentage), furthest along first; finished ones sit on their own "Portfolio" shelf; light mode and archives keep rows.
- **Project space**: the cover sits beside the name (a click opens the picker in place: four patterns, five ink pairs, "Par défaut"); the stage track has the eight working stages and accepts any order. The overview holds one "À préciser" card at a time (optional, "Plus tard" moves on), Artix's proposals one by one (Garder / Laisser), the Project DNA (three short statements at `text-base` once written; Archivo stays for the project's name), the key facts on the side and the **timeline**: a hairline with a mark per event: filled for the stages and milestones reached, a ring for decisions and files, a faint ring for milestones ahead.
- **Stamp**: reaching a milestone or moving to a later stage prints a small stamp in ink (no blue, no orange), slightly rotated, with a second pass off register; it rises and fades in 1.9 s and is never shown when animations are off.
- **Pitch Studio**: the 30-second pitch is typed at `text-lg`, counted live (words, spoken seconds at 150 words a minute) with its place on a 0–45 s track (the 20–35 s band is shaded); "Répéter" is the screen's one primary and opens the prompter (timer in mono, text at `text-3xl`, scrolling at the speaking pace, Space to start or pause).
- Still true here: two meaning inks, no glow, no glass, no card in a card, one ink-black primary per screen ("Noter" on Ideas, "Nouvelle idée" on the map, "Nouveau projet" on Projects, "Répéter" in Pitch Studio).

## TekSpace: le campus

TekSpace is the one screen drawn in pixel art, on a canvas, around the usual Riso panels.

- **Colours**: walls and floor follow light or dark mode, the accent follows the theme; furniture keeps its own pixel colours (the documented exception to semantic tokens, with charts).
- **Rooms** are recognised by their furniture (whiteboards and fountain in coworking, shelves and reading corner in the library, counter and stools at the café, dimmed lamps in focus, a wall screen in the meeting room) and a small name plate by the door.
- **People** walk in four frames, breathe one pixel at rest, sit in three frames; a status change pops a small bubble; a click on someone opens the usual `Menu` (Saluer, Proposer un café…).
- **Cost**: the static campus is cached, at most 30 frames a second while someone moves, one every 300 ms at rest, none with animations off. Light mode drops textures, books, lighting, breathing and music notes, and keeps rooms, furniture and plates.

## Do's and Don'ts

- **Do** use semantic tokens and `ink/N`; **don't** write hex colours, `white/N`, `black/N` or `text-[Npx]` in components (charts and the pixel-art TekSpace are the only exceptions).
- **Do** say what is happening and how to fix it (a disabled reason, an error with its way out); **don't** leave a silent grey control.
- **Do** keep one ink-black primary action per screen; **don't** colour buttons blue or orange.
- **Do** separate with spacing and hairlines; **don't** wrap every block in a card or nest cards.
- **Do** write French first through `t("…")` with its English in `src/locales/en.ts`; **don't** hard-code English in the UI.
- **Do** check every screen in light and dark (`src/dev` mock, `?mode=light`); **don't** design for one mode only.
- **Do** use the printed vocabulary (grain, Spot, rule-print) on a handful of surfaces per screen at most; **don't** spread texture everywhere, or add gradients, glass or looping animation to get a "designed" look.
- **Don't** add gradient text, glows, glass, kickers/eyebrows above headings, uppercase tracked labels, or decorative loops.
