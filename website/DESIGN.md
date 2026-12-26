# Design System: Knit Official Website

## 0. Dials
VARIANCE: 7 | MOTION: 5 | DENSITY: 4

## 1. Atmosphere
Quiet, precise, engineering-grade utility software site rooted in Knit's own Dark desktop theme (`#16161A`). It reads like a well-crafted toolmaker's manual paired with a live hardware showcase — never a hype SaaS landing page. Every claim, version number, checksum, and screenshot comes directly from the repository.

## 1b. Signature element (mandatory, exactly one)
**The Knit Thread** — a crisp 1px Knit Rose continuity line (`#D9468E`) that physically connects phone and computer surfaces across the site: bridging the paired-device showcase in the hero, threading the five numbered setup steps, marking the active section rail in docs and tables, and linking device-pair demonstrations. It comes straight from the product name (*Knit*) and core promise (*"Your phone and your computer, as one."*).
Sustained in: hero device bridge, demo stage phone-to-desktop connector, How Knit Works vertical/horizontal thread, docs sidebar active rail, changelog timeline, eyebrow rule, callout edge, and footer identity rail.

## 2. Palette and roles
Single accent family (Knit Rose, hue `331–333°`, saturation `< 67%`). Semantic status hues are restricted strictly to compatibility tags.
- **Canvas Charcoal** (`#16161A`) — primary page background (matches Knit's default Dark theme; never `#000000`)
- **Surface Slate** (`#1E1E24`) — elevated panels, code blocks, comparison headers
- **Raised Slate** (`#25252D`) — interactive controls, hover surfaces, dimension-matched image placeholders
- **Hairline Border** (`#2F2F39`) — structural 1px rules and table dividers
- **Primary Ink** (`#F3F3F6`) — headings, primary button text (`4.65:1` on `#C43278`), high-contrast labels (`16.29:1` on `#16161A`)
- **Secondary Ink** (`#C6C6D0`) — body prose (`10.65:1` on `#16161A`)
- **Muted Ink** (`#9B9BA8`) — metadata, labels, table captions (`6.57:1` on `#16161A`, `6.04:1` on `#1E1E24`)
- **Knit Rose Fill** (`#C43278`, sat `59.3%`) — primary button fill (`#F3F3F6` ink `4.65:1` AA), hover `#AD2868` (`5.78:1` AA)
- **Knit Rose Thread** (`#D9468E`, sat `65.9%`) — strictly 1px continuity line, active borders, and focus rings (non-text structural strokes)
- **Rose Ink** (`#E58BB4`, sat `63.4%`) — accessible accent text links and eyebrows (`7.46:1` on `#16161A`, `6.86:1` on `#1E1E24`)
- **Verified Green** (`#5EB37A`, sat `35.9%`) — functional tag only inside compatibility matrices (`7.05:1` on `#16161A`)
- **Caution Amber** (`#D9A246`, sat `65.9%`) — functional tag only for optional-dependency caveats (`7.91:1` on `#16161A`)

## 3. Typography
- **Display & Body:** `Outfit` (loaded via Google Fonts, fallback `system-ui, sans-serif`) — tight display tracking (`-0.035em`), `h1` line-height `1.06`, controlled `clamp()` scale, body max `65ch`, `tabular-nums` on numeric labels, tables, and hashes
- **Mono:** `JetBrains Mono` (fallback `ui-monospace, monospace`) — versions, SHA-256 hashes, CLI commands, pairing keys, compatibility badges
- **Banned:** `Inter`, generic display serifs, text gradients in headings

## 4. Components
- **Buttons:** 6px radius, 44px minimum height on all interactive buttons (`.btn`, `.copy-btn`, `.tab-btn`, `.demo-tab`, `.nav-toggle`), tactile `:active` scale (`0.98`), solid Knit Rose Fill for primary and hairline `#2F2F39` surface for secondary. No outer glow.
- **Code & Install Blocks:** surface `#1E1E24`, 1px border, monospace text, 44px Copy button with live `"Copied"` feedback and inline `role="status"` fallback error message plus automatic text selection if clipboard access fails.
- **Inputs:** label ABOVE, helper text in markup (`.field-help`), `gap: 0.5rem`, Knit Rose focus ring. No floating labels.
- **Loading States:** exact `aspect-ratio` (`9/17` phone frames, `718/480` live capture) with static `Raised Slate` surface placeholders to prevent layout shift — no generic circular spinners, no animated `background-position` shimmers.
- **Empty States:** docs search shows inline composition with suggested query terms and a clear-filter action when nothing matches.
- **Tables & Matrices:** hairline `border-t`/`border-b` rows, horizontal scroll container on mobile so zero viewport overflow occurs.
- **Accordions (FAQ):** native `<details>`/`<summary>` with keyboard support and spring-eased indicator rotation (`transform` only).

## 5. Layout
- Max container `1240px` (`mx-auto`, responsive `clamp(1rem, 4vw, 2rem)` gutters).
- Asymmetric 2-column split hero (never centered): left-aligned identity + CTAs, right-side live paired-device demo stage connected by The Knit Thread.
- Zig-zag feature showcase, hairline-divided 2-column index, and split editorial rows — **never three identical cards in a row**.
- Section gaps `clamp(3rem, 8vw, 6rem)`.
- All multi-column layouts collapse cleanly to single column below `768px`. Zero horizontal scroll at `320px+`.
- Full-height uses `min-h-[100dvh]`; sticky scroll panes use `dvh`, never `h-screen`.

## 6. Motion
- Lightest tier: CSS transitions + `IntersectionObserver` cascade reveal (`transform` and `opacity` only, non-linear `cubic-bezier(0.22, 1, 0.36, 1)` easing, staggered delays on grid/timeline items).
- `IntersectionObserver` cleaned up on `pagehide`.
- All animations gated under `@media (prefers-reduced-motion: no-preference)`. Content is always visible without JS.

## 7. Anti-patterns (BANNED)
- No emojis, no `Inter`, no generic serif, no `#000000` or pure `#FFFFFF`, no neon/purple glows, no gradient headings, no custom cursors, no overlapping decorative blobs.
- No three identical cards in a row, no centered hero, no bouncing scroll arrows, no fake metrics or placeholder names.
- No AI copy clichés ("elevate", "seamless", "unleash", "next-gen", "effortless", "supercharge").
- Do not advertise macOS or iOS support as currently available.
- Always distinguish public release `v0.3.0` from newer `main` branch features.

## 8. Sources & Licenses
- **Markup, styles, scripts:** hand-authored static HTML/CSS/JS with zero third-party UI frameworks or component templates (`GPL-2.0-only` or `GPL-3.0-only`, matching the Knit repository).
- **Webfonts:** `Outfit` and `JetBrains Mono` via Google Fonts (`SIL Open Font License 1.1`).
- **Media & icons:** screenshots (`assets/screenshots/*.jpg`), live drawing capture (`assets/demo.gif`), feature icons (`assets/icons/*.svg`), and OS marks (`assets/icons/os/*.svg`) sourced directly from the Knit repository.
- **Logo:** `assets/logo.svg` (copied from `desktop/klink.svg`), designed by Navya TS (`@NavyaTs22`).
