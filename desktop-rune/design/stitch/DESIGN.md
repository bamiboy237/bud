---
name: "Aether macOS"
description: "Native macOS design system featuring light and dark adaptive surfaces, frosted-glass translucency, San Francisco-inspired typography, and authentic window control motifs."
---

## Overview

Aether macOS is a quiet, minimalist desktop design system built around **Tonal Glassmorphism** and **Restrained HIG Craft**: soft, desaturated surfaces, subtle frosted-glass translucency, adaptive light and dark tonal roles, refined neo-grotesque typography, and muted native window chrome.

Designed for a calm Personal AI Workspace on macOS, Aether avoids harsh black-and-white extremes and saturated accents. Every surface, border, and status indicator—including subtle dusty-rose reds and muted sage greens—is calibrated to sit harmoniously together like warm architectural stone and vellum.

## Colors

Aether adapts gently between a soft alabaster-linen light appearance (`#FEFCFA`) and a deep, low-glare umber-charcoal dark appearance (`#0F0E0C`). Strictly excluding blue and high-contrast extremes, Aether pairs a muted olive-stone primary (`#5F5F52` light / `#C8C7B7` dark) with soft warm-taupe surfaces and calibrated, desaturated dusty-rose reds (`#8D5555` light / `#CE8D8D` dark).

- **Primary & Text:** Soft olive-stone (`#5F5F52` light / `#C8C7B7` dark) and warm charcoal ink (`#393831` light / `#E9E5DA` dark) replace harsh pure black and white for effortless, low-fatigue reading.
- **Subtle Reds & Status:** Calibrated dusty-rose (`#8D5555` / `#CE8D8D`), muted sage (`#4E6A52`), and warm bronze (`#8C6F42`) communicate errors, active syncs, and pending states without visual jarring.
- **Window Control Motifs:** Muted, desaturated traffic-light tokens (`window-close: #B87A7A`, `window-minimize: #C2A878`, `window-zoom: #7E967E`) harmonize with the surrounding frosted chrome.

```yaml
colors:
  window-close: "#B87A7A"
  window-minimize: "#C2A878"
  window-zoom: "#7E967E"
  success: "#4E6A52"
  on-success: "#FFFFFF"
  warning: "#8C6F42"
  on-warning: "#FFFFFF"
  light:
    primary: "#5F5F52"
    on-primary: "#FAF8E7"
    primary-container: "#E5E3D2"
    on-primary-container: "#525345"
    secondary: "#65645E"
    on-secondary: "#FFFFFF"
    secondary-container: "#E5E2DA"
    on-secondary-container: "#53524C"
    tertiary: "#5E6847"
    on-tertiary: "#FFFFFF"
    tertiary-container: "#EBF6CB"
    on-tertiary-container: "#545E3D"
    error: "#8D5555"
    on-error: "#FFFFFF"
    error-container: "#FFDAD9"
    on-error-container: "#6A3839"
    background: "#FEFCFA"
    on-background: "#393831"
    surface: "#FEFCFA"
    surface-dim: "#E6E2D6"
    surface-bright: "#FEFCFA"
    surface-container-lowest: "#FFFFFF"
    surface-container-low: "#FDF9F2"
    surface-container: "#F7F3EB"
    surface-container-high: "#F1EEE4"
    surface-container-highest: "#ECE8DD"
    on-surface: "#393831"
    surface-variant: "#ECE8DD"
    on-surface-variant: "#66645C"
    outline: "#828177"
    outline-variant: "#BCB9AF"
    inverse-surface: "#0F0E0C"
    inverse-on-surface: "#9F9D98"
    inverse-primary: "#FEFDF4"
  dark:
    primary: "#C8C7B7"
    on-primary: "#404135"
    primary-container: "#47483B"
    on-primary-container: "#D2D1C0"
    secondary: "#A09E96"
    on-secondary: "#20201B"
    secondary-container: "#3C3C36"
    on-secondary-container: "#C1BFB7"
    tertiary: "#F3FED3"
    on-tertiary: "#596342"
    tertiary-container: "#E5F0C5"
    on-tertiary-container: "#515B3A"
    error: "#CE8D8D"
    on-error: "#3B1314"
    error-container: "#6A3839"
    on-error-container: "#E8A4A3"
    background: "#0F0E0C"
    on-background: "#E9E5DA"
    surface: "#0F0E0C"
    surface-dim: "#0F0E0C"
    surface-bright: "#2D2C24"
    surface-container-lowest: "#000000"
    surface-container-low: "#141310"
    surface-container: "#1A1A15"
    surface-container-high: "#20201A"
    surface-container-highest: "#27261F"
    on-surface: "#E9E5DA"
    surface-variant: "#27261F"
    on-surface-variant: "#AEABA1"
    outline: "#77766D"
    outline-variant: "#494840"
    inverse-surface: "#FDF9F4"
    inverse-on-surface: "#565551"
    inverse-primary: "#606052"
```

## Typography

Aether uses an all-sans **Instrument Sans** hierarchy across display headings, section titles, UI controls, and body copy—using tight optical tracking (`-0.88px` to `-0.2px`) for large greetings—paired with **Red Hat Mono** for `⌘K` keycaps, terminal snippets, and code tokens.

```yaml
typography:
  display-lg:
    fontFamily: "Instrument Sans"
    fontSize: 44px
    fontWeight: 500
    lineHeight: 50px
    letterSpacing: -0.88px
  display-lg-mobile:
    fontFamily: "Instrument Sans"
    fontSize: 32px
    fontWeight: 500
    lineHeight: 38px
    letterSpacing: -0.48px
  headline-lg:
    fontFamily: "Instrument Sans"
    fontSize: 34px
    fontWeight: 500
    lineHeight: 40px
    letterSpacing: -0.5px
  headline-lg-mobile:
    fontFamily: "Instrument Sans"
    fontSize: 26px
    fontWeight: 500
    lineHeight: 32px
    letterSpacing: -0.3px
  headline-md:
    fontFamily: "Instrument Sans"
    fontSize: 22px
    fontWeight: 500
    lineHeight: 28px
    letterSpacing: -0.2px
  title-lg:
    fontFamily: "Instrument Sans"
    fontSize: 17px
    fontWeight: 600
    lineHeight: 22px
    letterSpacing: -0.1px
  title-md:
    fontFamily: "Instrument Sans"
    fontSize: 15px
    fontWeight: 600
    lineHeight: 20px
    letterSpacing: 0px
  body-lg:
    fontFamily: "Instrument Sans"
    fontSize: 16px
    fontWeight: 400
    lineHeight: 24px
    letterSpacing: 0px
  body-md:
    fontFamily: "Instrument Sans"
    fontSize: 14px
    fontWeight: 400
    lineHeight: 20px
    letterSpacing: 0.1px
  body-sm:
    fontFamily: "Instrument Sans"
    fontSize: 13px
    fontWeight: 400
    lineHeight: 18px
    letterSpacing: 0.1px
  label-lg:
    fontFamily: "Instrument Sans"
    fontSize: 14px
    fontWeight: 500
    lineHeight: 20px
    letterSpacing: 0px
  label-md:
    fontFamily: "Instrument Sans"
    fontSize: 12px
    fontWeight: 600
    lineHeight: 16px
    letterSpacing: 0.15px
  label-sm:
    fontFamily: "Instrument Sans"
    fontWeight: 500
    fontSize: 12px
    lineHeight: 14px
    letterSpacing: 0.2px
  mono-md:
    fontFamily: "Red Hat Mono"
    fontSize: 12px
    fontWeight: 500
    lineHeight: 16px
    letterSpacing: 0px
```

## Layout & Spacing

Aether follows a classic macOS **Split-View Window** architecture: a translucent `240px` source-list sidebar with unified `52px` titlebar housing traffic-light controls, a fluid central workspace (`max-width: 840px`), and an optional `300px` inspector sheet. Spacing uses a `4px` micro-step and `8px` primary rhythm.

```yaml
spacing:
  gutter-xs: 4px
  gutter-sm: 8px
  gutter-md: 12px
  gutter-lg: 16px
  gutter-xl: 24px
  panel-pad: 20px
  section: 32px
```

## Elevation & Depth

Depth is communicated through **Frosted Glass Translucency** and **Hairline Inner Highlights**:

- **Translucent Chrome (Sidebar & Titlebar):** Uses `backdrop-filter: blur(20px) saturate(180%)` with semi-transparent `surface-container` fills (`76%` opacity) and a crisp `1px` `outline-variant` divider.
- **Floating Popovers & Command Bar (`⌘K`):** Use `backdrop-filter: blur(24px) saturate(190%)`, a `1px` inner top highlight (`rgba(255, 255, 255, 0.4)` in light mode, `rgba(255, 255, 255, 0.1)` in dark mode), and a soft ambient shadow (`0 16px 40px -8px rgba(0, 0, 0, 0.18)`).
- **Content Cards:** Sit on `surface-container-lowest` with `1px` `outline-variant` borders and minimal shadow (`0 1px 2px rgba(0, 0, 0, 0.04)`).

## Shapes

Corners mirror modern macOS (`Sequoia` / `Sonoma`) geometry: `6px` for toolbar buttons and inputs, `8px` for sidebar selection pills, `12px` for cards and sheets, and `14px`–`16px` for outer app windows and floating command palettes.

```yaml
rounded:
  sm: 4px
  DEFAULT: 6px
  md: 8px
  lg: 12px
  xl: 16px
  full: 9999px
```

## Motion & Micro-interaction

Motion feels fluid, spring-damped, and responsive like native AppKit/SwiftUI transitions. Hover and selection highlights resolve in `100ms`, while sheets, popovers, and the `⌘K` command bar enter with a `200ms` decelerating curve. Honour `prefers-reduced-motion` by disabling scale/translate transforms.

```yaml
motion:
  state-change:
    duration: 100ms
    delay: 0ms
    timingFunction: ease-out
  surface-enter:
    duration: 200ms
    delay: 0ms
    timingFunction: cubic-bezier(0.2, 0, 0, 1)
  surface-exit:
    duration: 140ms
    delay: 0ms
    timingFunction: cubic-bezier(0.3, 0, 1, 1)
  palette-open:
    duration: 180ms
    delay: 0ms
    timingFunction: cubic-bezier(0.16, 1, 0.3, 1)
```

## Voice & Content Strategy

Copy is crisp, native-macOS concise, and action-oriented:

- **Tone of voice:** Calm, direct, and unobtrusive—like a native system utility.
- **Capitalisation:** Sentence case for body copy and descriptions; Title Case for macOS menu bar items and window titles.
- **Button and action labels:** Short verb-noun phrases (*"Approve"*, *"Run Now"*, *"Open in Mail"*).
- **Empty, loading, and error states:** Pair a subtle SF-style symbol with a single-line explanation and one direct recovery button.

## Components

Component implementations live as individual HTML sticker sheet files in
`components/`. Each file contains the canonical, styled HTML components with
`<!-- COMPONENT: name -->` comment markers. Read each file before use.

**Iconography:** Never use generic icon fonts or stock AI motifs (sparkles, lightning bolts, robot heads). Use custom `20×20` inline SVGs with `1.4px` rounded strokes and a subtle `12%` tonal fill on primary surfaces for tactile, precision-milled depth.

- **Badge** → `@components/badge.html` — `badge-numeric`, `badge-dot`
- **Button** → `@components/button.html` — `button-primary`, `button-icon`, `button-with-icon`
- **Card** → `@components/card.html` — `card-elevated`, `card-action`, `card-interactive`, `card-interactive-2`
- **Icon** → `@components/icon.html` — `icon-inspector`, `icon-execute`, `icon-archive`, `icon-command`
- **Input Field** → `@components/input-field.html` — `input-field-text`, `input-field-icon`
- **Typography** → `@components/typography.html` — `typography-display`, `typography-body`, `typography-label`
