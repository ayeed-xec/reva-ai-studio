# REVA AI Studio — Design tokens

Taken from the prototype in [prototype/REVA_AI_Lab_Portal.html](prototype/REVA_AI_Lab_Portal.html). The web app defines these once, as CSS variables and in the Tailwind theme, and uses nothing else.

## Colour

| Token | Value | Use |
|---|---|---|
| `ink` | `#161922` | Headings |
| `text` | `#1F2430` | Body text |
| `muted` | `#5B6472` | Secondary text |
| `line` | `#E3E5EA` | Borders, dividers |
| `line-strong` | `#D0D4DB` | Input borders |
| `bg` | `#FFFFFF` | Content background |
| `side` | `#F7F7F8` | Sidebar |
| `hover` | `#EEF0F3` | Row and item hover |
| `brand` | `#EE780A` | REVA orange: logo, active navigation marker |
| `brand-2` | `#F48120` | Brand gradient end |
| `action` | `#C2410C` | Primary buttons and links |
| `action-hover` | `#9A3412` | Primary hover |
| `tint` | `#FFF1EA` | Selected row, active nav background |
| `ok` / `ok-bg` | `#1F7A45` / `#E5F4EA` | Running, healthy, success |
| `warn` / `warn-bg` | `#8A4B00` / `#FFF3DC` | Idle, degraded, needs attention |
| `err` / `err-bg` | `#B42318` / `#FDECEB` | Failed, conflict, destructive |
| `info` / `info-bg` | `#1E4F9C` / `#E8EFFB` | Informational, CPU work |

Text on every background meets WCAG AA (4.5:1). Status is never shown by colour alone: every pill carries a word.

## Type

- Interface: Poppins, then Roboto, then the system sans-serif.
- Numbers, ids, code, model names: JetBrains Mono, with `font-variant-numeric: tabular-nums` in tables.
- Scale: 12, 13, 14 (body), 16, 20, 24 px. Page titles 20 to 24 px, semibold.

## Shape and space

- Radius 8 px for panels and inputs, 999 px for pills.
- Spacing on a 4 px grid; panels use 16 px padding.
- No shadows at rest; a 1 px `line` border separates surfaces.

## Components the prototype uses

Page head with title and subtitle, KPI row, panel with header and body, table, pill (`ok`, `warn`, `err`, `info`), primary and secondary button, select, field with label and hint, meter, tabs, toast, empty state. WP-04 builds these in `web/src/ui/`; screens compose them and add no new visual styles.
