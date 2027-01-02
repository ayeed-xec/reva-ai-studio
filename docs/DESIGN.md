# REVA AI Studio — Design tokens

Taken from the prototype in [prototype/REVA_AI_Lab_Portal.html](prototype/REVA_AI_Lab_Portal.html). The web app defines these once, as CSS variables and in the Tailwind theme, and uses nothing else.

## Colour

| Token | Value | Use |
|---|---|---|
| `ink` | `#1B1A17` | Headings |
| `text` | `#2B2A26` | Body text |
| `muted` | `#66635B` | Secondary text |
| `line` | `#E7E5DD` | Borders, dividers |
| `line-strong` | `#D5D2C7` | Input borders |
| `bg` | `#FFFFFF` | Content background |
| `side` | `#F5F4F0` | Sidebar, page frame, quiet panels |
| `hover` | `#F1F0EA` | Row and item hover |
| `brand` | `#EE780A` | REVA orange: logo, active navigation marker |
| `brand-2` | `#F48120` | Brand gradient end |
| `action` | `#C2410C` | Links, markers, pressed primary button |
| `button` | `#CF470C` | Primary button |
| `action-hover` | `#9A3412` | Primary hover |
| `tint` | `#FFF1EA` | Selected option |
| `ok` / `ok-bg` | `#1F7A45` / `#E5F4EA` | Running, healthy, success |
| `warn` / `warn-bg` | `#8A4B00` / `#FFF3DC` | Idle, degraded, needs attention |
| `err` / `err-bg` | `#B42318` / `#FDECEB` | Failed, conflict, destructive |
| `info` / `info-bg` | `#1E4F9C` / `#E8EFFB` | Informational, CPU work |

Text on every background meets WCAG AA (4.5:1). Status is never shown by colour alone: every pill carries a word.

## Type

- Interface: Geist, then the system sans-serif.
- Numbers, ids, code, model names: Geist Mono, with `font-variant-numeric: tabular-nums` in tables.
- Scale: 12, 14, 15 (body), 17, 21, 28, 36 px. Page titles 28 px, semibold. Story text is 16 px on a 28 px line.

## Shape and space

- Radius 12 px for inputs and code, 20 px for cells and cards, 26 px for the page frame, 999 px for buttons, tabs and bars.
- No divider lines around bars or panels. Separate areas with space and with the `side` surface.
- Cells use `shadow-cell`, and `shadow-cell-active` while the student works in them. The notebook's floating bar uses `shadow-dock`.
- Icons are Phosphor duotone at 18 px (`ui/Icon.tsx`, MIT). Plain marks such as close, plus and arrows use the bold set without a tone.
- Labs show their own cover picture, drawn from their data (`cover.jpg` in the lab's files). A lab without one gets a pattern made from its title. Home, My labs, My notebooks and My grades all use the same cover (`src/ui/LabCover.tsx`), so a student knows a lab by its picture.
- Panels, tables and figures have no divider frames: a soft edge (`shadow-cell`) or the `side` colour separates them. Inputs are filled with `side`, 44 px high.
- One orange button for each list: the next thing to do. Other rows use the white button, in a column of fixed width.
- AI chat fills the page. The message box holds the attach button, the model and the send button; earlier chats sit in the side menu under **AI chat**.
- A notebook says only **CPU** or **GPU**, never whose computer it is.
- Spacing on a 4 px grid; panels use 16 px padding.
- The page is one white panel on the `side` background, with the navigation beside it and the breadcrumb on top.
- Staff pages use aligned rows, not wide tables: a name with one line under it, one or two facts, and one button at the right. Use a table only to compare numbers, with at most four columns where possible. Extra detail opens on request.
- A setting is a `SettingRow` (`src/ui/SettingRow.tsx`): name and one line on the left, control on the right, one Save for each group that saves together.
- A form with a result or a summary uses `SplitLayout` (`src/ui/SplitLayout.tsx`): fields on the left, summary and button on the right. On a phone the summary comes last.
- A rare action, such as adding a GPU or asking for a model switch, opens in a dialog from the page head.
- A chart has one sentence above it that says what it shows.
- The side menu shows the pages of the person's own role first, then **Teaching**, **Personal** and **Advanced**. The groups live in `src/shell/navMap.ts` and `src/shell/workspace.ts`.
- On a phone (390 px) no page scrolls sideways.
- One dark `ink` panel per view at most, with the dot picture from `src/ui/DotArt.tsx`: the sign-in page, the top of Home, and a small one in an empty state. Text on it is `bg`, `line-strong` or `brand-2`.
- Content sits in white cards (`bg-bg shadow-cell`). The `side` colour is for inputs, quiet summaries and the page frame.
- The page title comes first, then the tabs of its family, then the content.
- A menu link with more than six pages lists them under itself in the side menu. Smaller families use tabs.
- Every page can be found with the search in the side menu (Cmd K or Ctrl K). A plugin adds its own things to the search with `find` in its `StudioPlugin` (see `plugins/labs/find.ts`). Add words people would type for a page to `searchWords` in `src/shell/navMap.ts`.
- When the session ends or the connection drops, the open page stays, with a notice above it. Never replace a page that may hold unsaved work.
- Dates and times are written as `10 Jan 2027, 14:27` in India time (`src/ui/formatDate.ts`).
- One primary button per view. Separate content with space first, a 1 px `line` second, and a box last.

## Components the prototype uses

Page head with title and subtitle, KPI row, panel with header and body, table, pill (`ok`, `warn`, `err`, `info`), primary and secondary button, select, field with label and hint, meter, tabs, toast, empty state. WP-04 builds these in `web/src/ui/`; screens compose them and add no new visual styles.
