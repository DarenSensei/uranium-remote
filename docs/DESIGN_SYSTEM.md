# Uranium Remote design system (v0.1)

Task UR-S1-07. All branding is original. The tokens live in
`apps/desktop/src/styles/index.css`; components use the Tailwind names, never raw hex values.

## Brand

- **Name:** Uranium Remote
- **Mark:** a rounded "U" under a single dot, inside a soft ring, lime on near-black
  (`apps/desktop/public/uranium-mark.svg`, also the source for the app icons).
- **Accent idea:** the lime-green glow associated with uranium glass. Distinct from the
  red and blue used by well-known remote-support products.

## Colour tokens

| Tailwind name | Light | Dark | Use |
| --- | --- | --- | --- |
| `bg` | `#f6f8f5` | `#0b1210` | Window background |
| `surface` | `#ffffff` | `#111a16` | Cards, sidebar, inputs |
| `surface-2` | `#eef2ec` | `#18231e` | Hover, pills |
| `border` | `#d9e0d6` | `#26352d` | Borders and dividers |
| `text` | `#14201a` | `#e6efe9` | Primary text |
| `muted` | `#56665d` | `#9aaca1` | Secondary text |
| `accent` | `#4d7c0f` | `#a3e635` | Primary buttons, selection |
| `accent-strong` | `#3f6212` | `#bef264` | Primary hover |
| `accent-soft` | `#ecfccb` | `#1f2e12` | Selected navigation item |
| `on-accent` | `#ffffff` | `#0b1210` | Text on accent |
| `ok` / `warn` / `danger` / `idle` | `#15803d` / `#b45309` / `#b91c1c` / `#64748b` | `#4ade80` / `#fbbf24` / `#f87171` / `#94a3b8` | Status |
| `focus` | `#2563eb` | `#60a5fa` | Keyboard focus ring |

The theme follows Windows by default; Settings can force Light or Dark.

## Typography

System font stack: Segoe UI Variable, Segoe UI, system-ui. No web fonts are loaded.

| Role | Size / weight |
| --- | --- |
| Page title | 24 px, semibold |
| Card value | 18 px, semibold |
| Body | 14 px, regular |
| Labels, captions | 12 px |

## Spacing and shape

- 4 px grid (Tailwind spacing scale). Cards use 20 px padding; pages 32 px.
- Corner radius 6 px for controls, 8 px for cards.
- Minimum window 1024 x 640.

## Components (`apps/desktop/src/components`)

| Component | Notes |
| --- | --- |
| `Button` | Variants: primary, secondary, ghost, danger. 36 px tall. Disabled state at 50% opacity. |
| `TextField` | Visible label always; hint or error below, linked with `aria-describedby`. |
| `StatusPill` | Coloured dot plus a text label; colour is never the only signal. |
| `EmptyState` | Title, one-sentence explanation, optional action. |
| `Card` | Bordered section with an optional small heading. |

## Accessibility rules

- Every input has a visible label.
- Focus is always visible (2 px ring in the `focus` colour).
- Status is shown with text, not colour alone.
- Animations are disabled when Windows "reduce motion" is on.
