# Uranium Remote design system (v0.1)

Task UR-S1-07. All branding is original. The tokens live in
`apps/desktop/src/styles/index.css`; components use the Tailwind names, never raw hex values.

## Brand

- **Name:** Uranium Remote
- **Logo:** the owner's green pixel-art flame (`apps/desktop/public/flame.svg`, rendered with
  `image-rendering: pixelated`). In the UI it sits on a dark rounded tile (`FlameMark tile`).
- **App icon:** `apps/desktop/src-tauri/icons/icon-source.png` (flame on the dark tile with a soft
  glow). Regenerate every size with `npx tauri icon src-tauri/icons/icon-source.png -o src-tauri/icons`.
- **Accent idea:** the glowing green of the flame and of uranium glass. Distinct from the
  red and blue used by well-known remote-support products.
- **Layout:** a dark brand sidebar in both themes (logo, icon navigation, privacy note), content on
  the right. The Dashboard leads with the Device ID in large digits and a Copy ID button.

## Colour tokens

| Tailwind name | Light | Dark | Use |
| --- | --- | --- | --- |
| `bg` | `#f2f6f3` | `#070d0a` | Window background |
| `surface` | `#ffffff` | `#0e1813` | Cards, sidebar, inputs |
| `surface-2` | `#e7efe9` | `#15231b` | Hover, pills |
| `border` | `#d2ded5` | `#1f3328` | Borders and dividers |
| `text` | `#0e1b14` | `#e6f4ea` | Primary text |
| `muted` | `#4b5f53` | `#8aa293` | Secondary text |
| `accent` | `#08873a` | `#2ee26b` | Primary buttons, selection, Device ID |
| `accent-strong` | `#06702f` | `#6cf096` | Primary hover |
| `accent-soft` | `#daf5e2` | `#10291a` | Soft accent fills |
| `on-accent` | `#ffffff` | `#0b1210` | Text on accent |
| `ok` / `warn` / `danger` / `idle` | `#15803d` / `#b45309` / `#b91c1c` / `#64748b` | `#4ade80` / `#fbbf24` / `#f87171` / `#94a3b8` | Status |
| `focus` | `#2563eb` | `#60a5fa` | Keyboard focus ring |
| `sidebar`, `sidebar-text`, `sidebar-muted`, `sidebar-active`, `sidebar-accent` | dark in both themes | | Brand sidebar and session tab strip |
| `shadow-glow` | | | Soft green glow on primary buttons |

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
- Corner radius 8 px for controls, 12 px for cards, 16 px for the Dashboard hero.
- Minimum window 1024 x 640.

## Components (`apps/desktop/src/components`)

| Component | Notes |
| --- | --- |
| `Button` | Variants: primary, secondary, ghost, danger. 36 px tall. Disabled state at 50% opacity. |
| `TextField` | Visible label always; hint or error below, linked with `aria-describedby`. |
| `StatusPill` | Coloured dot plus a text label; colour is never the only signal. |
| `EmptyState` | Title, one-sentence explanation, optional action. |
| `Card` | Bordered section with an optional small uppercase heading. |
| `FlameMark` | The logo; `tile` adds the dark rounded square. |
| `Icon` | Original 20 px line icons for navigation and buttons. |

## Accessibility rules

- Every input has a visible label.
- Focus is always visible (2 px ring in the `focus` colour).
- Status is shown with text, not colour alone.
- Animations are disabled when Windows "reduce motion" is on (including the pulsing dot on the session banner).
- The session banner on a supported PC stays at the top of every page with a 2 px warning border and an End session button.
