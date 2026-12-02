---
name: FluxGet Sequoia Glass
colors:
  background: '#161618'
  surface: '#1e1e21'
  surface-dim: '#121214'
  surface-bright: '#2c2c30'
  surface-container-lowest: '#18181b'
  surface-container-low: '#1e1e22'
  surface-container: '#252529'
  surface-container-high: '#2f2f35'
  surface-container-highest: '#3a3a41'
  on-background: '#f5f5f7'
  on-surface: '#f5f5f7'
  on-surface-variant: '#a1a1aa'
  outline: '#48484f'
  outline-variant: '#2e2e34'
  primary: '#0a84ff'
  on-primary: '#ffffff'
  primary-container: '#133152'
  on-primary-container: '#64d2ff'
  secondary: '#64d2ff'
  on-secondary: '#0b1d2e'
  secondary-container: '#1d3240'
  on-secondary-container: '#b3e8ff'
  tertiary: '#30d158'
  on-tertiary: '#072410'
  error: '#ff453a'
  on-error: '#ffffff'
typography:
  display-lg:
    fontFamily: SF Pro Display
    fontSize: 22px
    fontWeight: '700'
    lineHeight: 28px
    letterSpacing: -0.02em
  headline-md:
    fontFamily: SF Pro Display
    fontSize: 15px
    fontWeight: '600'
    lineHeight: 21px
    letterSpacing: -0.01em
  body-base:
    fontFamily: SF Pro Text
    fontSize: 13.5px
    fontWeight: '400'
    lineHeight: 20px
    letterSpacing: '0'
  label-caps:
    fontFamily: SF Pro Text
    fontSize: 11px
    fontWeight: '600'
    lineHeight: 16px
    letterSpacing: 0.05em
  stat-mono:
    fontFamily: SF Mono
    fontSize: 13px
    fontWeight: '600'
    lineHeight: 18px
    letterSpacing: '0'
rounded:
  sm: 8px
  DEFAULT: 12px
  md: 14px
  lg: 18px
  xl: 22px
  full: 9999px
spacing:
  unit: 4px
  xs: 4px
  sm: 8px
  md: 12px
  lg: 16px
  xl: 24px
---

# Design System: FluxGet Sequoia Glass

## 1. Visual Theme & Atmosphere
Apple macOS Sequoia desktop utility aesthetic using translucent frosted-glass surfaces (`backdrop-filter: blur(28px) saturate(180%)`), floating inset panels, and hairline specular highlights (`1px solid rgba(255,255,255,0.08)`). Calm, high-craft clarity replaces cluttered multi-row toolbars.

Both Space Gray Dark (`#161618` / `#252529`) and Glacial Silver Light (`#f5f5f7` / `#ffffff`) share identical geometry and contrast with zero pure black `#000000` or neon glows.

## 2. Color Palette & Roles
### Primary Foundation
- **Obsidian Space Gray** (`#161618`) — Dark canvas backdrop
- **Frosted Graphite** (`#252529`) — Elevated dark cards, sheets, sidebar
- **Glacial Canvas Light** (`#f5f5f7`) — Light canvas backdrop
- **Pure Ice Surface** (`#ffffff`) — Light cards and tables

### Accent & Interactive
- **Apple Electric Blue** (`#0A84FF`) — Primary CTAs, active sidebar pills, progress fill
- **Sky Cyan** (`#64D2FF`) — Telemetry highlights, active thread indicators

### Typography & Text Hierarchy
- **Alabaster / Carbon Ink** (`#F5F5F7` / `#1D1D1F`) — Filenames, headings
- **Muted Zinc / Slate** (`#A1A1AA` / `#6E6E73`) — File sizes, domain metadata, tabs

### Functional States
- **Emerald Success** (`#30D158`) — Completed, live Rust dot
- **Amber Warning** (`#FF9F0A`) — Paused, anti-ban protection, quiet mode
- **Coral Danger** (`#FF453A`) — Errors, destructive actions
- **BT Violet** (`#BF5AF2`) — BitTorrent / magnet badges

## 3. Typography Rules
- **Display & UI:** `SF Pro Display` / `SF Pro Text` + `Noto Sans TC` for crisp Traditional Chinese labels (`-0.02em` tight headline tracking).
- **Telemetry Mono:** `SF Mono` / `JetBrains Mono` with `tabular-nums` on all speeds, sizes, thread counts, and ETAs.

## 4. Component Stylings
- **Buttons:** Pill capsules (`9999px`) for CTAs and segmented switches (`卡片 | 表格`); tactile `-1px` press feedback, no neon glow.
- **Floating Sidebar:** `244px` wide, `16px` radius, active Electric Blue pills, pinned frosted engine-health card.
- **Squircle Task Cards:** `14px` corners, top specular hairline, `6px` pill chunk progress bar, hover actions.
- **Glass Sheets & Inspector:** `18px` translucent modals (`blur(32px)`) and resizable bottom drawer with segmented tabs, chunk bitmap, and speed sparkline.

## 5. Layout Principles
- Desktop-first `1280x820` shell (min `960x620`): floating sidebar (`244px`), single-row top toolbar (`54px`) with Spotlight search pill (`⌘K`), compact sub-bar, scrollable task list, collapsible inspector drawer (`4px` spacing grid).

## 6. Design System Notes for Stitch Generation
- macOS Sequoia frosted glass utility aesthetic, Traditional Chinese labels, crisp tabular numbers, single-row uncluttered toolbar, spacious floating inset sidebar grouping tools cleanly.
