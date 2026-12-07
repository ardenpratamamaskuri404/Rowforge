# Desktop UI/UX Design

This document specifies the **PySide6** desktop interface for Rowforge—designed to feel effortless for non-technical users while keeping security boundaries explicit and visible.

## 1. UX Principles

1. **One box, one focus**: The command box is the center of the workspace; everything else supports it.
2. **Always preview before acting**: Users are never surprised by the outcome.
3. **Explain, never guess**: Display `"I understand: ..."` in plain language and ask on column ambiguity.
4. **Security looks secure**: Offline, masking, and role status badges are always visible, never hidden.
5. **Friendly error messages**: Explain the cause and next step in plain words, not raw stack traces.
6. **Zero-manual onboarding**: New users succeed within 2 minutes using built-in examples.

## 2. Personas

| Persona | Goal | Primary Mode |
|---------|------|--------------|
| **Rina, HR Admin** | Clean monthly employee spreadsheets | Desktop GUI + saved `.rfr` recipes |
| **Budi, SMB Owner** | Split sales data by year | Desktop GUI + example commands + click builder |
| **Dimas, Data Analyst** | Automate 500k+ row pipelines | CLI + `.rfr` recipes |

## 3. Happy Path (Target: <= 4 clicks + 1 command)

```text
Launch Rowforge
  -> Pick or drag-and-drop file
  -> Inspect data summary (rows, columns, quality warnings)
  -> Type command (or pick template)
  -> Review "I understand: ..." + 20-row masked preview
  -> Click Run
  -> View result summary + open file/folder
  -> (Optional) Save as Recipe (.rfr)
```

## 4. Information Architecture

```text
Home (Workspace)
├── Data Source (open file, row/column/quality summary)
├── Command Area (command box + explanation card + masked preview)
├── Results (output file, process notes, issue log)
├── Recipes (saved signed .rfr workflows)
├── History (human-readable audit log + integrity verifier)
└── Settings
    ├── Security & Policy
    ├── Workspace Folders
    ├── Appearance (light/dark/system theme, font scale, language EN/ID)
    └── Help & Command Dictionary (F1)
```

## 5. Main Workspace Screen (Min size: `1024 x 640`)

```text
┌────────────────────────────────────────────────────────────────────────────┐
│ Rowforge          [Workspace] [Recipes] [History] [Settings]   🔒 Offline  │
├───────────────┬────────────────────────────────────────────────────────────┤
│ DATA SOURCE   │  Enter command                                             │
│               │ ┌────────────────────────────────────────────────────────┐ │
│ 📄 staff.xlsx │ │ filter status = "inactive" and join_year 2015 to 2018  │ │
│ 412,380 rows  │ └────────────────────────────────────────────────────────┘ │
│ 38 columns    │  Suggestions: [filter] [split] [deduplicate] [sort]        │
│               │                                                            │
│ QUALITY       │  ✅ I UNDERSTAND                                           │
│ ⚠ 1,204 nulls │  Keep rows from staff.xlsx where status is "inactive" and  │
│ ⚠ 87 dupes    │  join_date is between 2015 and 2018, save to out.xlsx      │
│               │                                                            │
│ COLUMNS       │  PREVIEW  ·  18,452 matching rows out of 412,380           │
│ ☑ name        │ ┌────────┬────────────┬──────────┬────────────┐            │
│ ☑ nik 🔒      │ │ name   │ nik 🔒      │ status   │ join_date  │            │
│ ☑ status      │ ├────────┼────────────┼──────────┼────────────┤            │
│ ☑ join_date   │ │ Andi   │ 3201****   │ inactive │ 2016-03-01 │            │
│ ...           │ │ ...    │ ...        │ ...      │ ...        │            │
│               │ └────────┴────────────┴──────────┴────────────┘            │
│               │  Showing first 20 rows (masked)                            │
│               │                    [Cancel]  [Save Recipe]  [▶ Run]        │
└───────────────┴────────────────────────────────────────────────────────────┘
 Status: Ready · Workspace: C:\Data · Role: Operator · Safe Mode Active
```

### Screen Zones

| Zone | Purpose |
|------|---------|
| **Top Bar** | Navigation tabs + persistent security indicator (`🔒 Offline`) |
| **Left Panel** | Active file metadata, quality warnings, interactive column list (`🔒` indicates masked columns) |
| **Command Box** | Multi-line command editor with autocomplete, syntax highlighting, and example chips |
| **Understand Card** | Plain-language translation (`"I understand: ..."`) with valid / ambiguous / error state |
| **Preview Table** | Virtualized table showing matching row count and up to 20 masked rows |
| **Action Bar** | `Cancel`, `Save Recipe`, `Run` |
| **Status Bar** | Engine status, workspace path, active RBAC role, policy mode |

## 6. CommandBox Interactions

- **Autocomplete**: Typing `fil` suggests `filter`; typing a column prefix suggests real schema columns.
- **Syntax Highlighting**: Keywords (`info`), column names (`success`), quoted literals (`warning`), invalid tokens (`danger` underline).
- **Dynamic "Try Examples" Chips**: Suggests context-aware commands based on detected column types (e.g., date column -> suggests `split by year`).
- **Click-to-Build Mode (for beginners)**: `+ Add step` opens step cards (Filter, Split, Clean, Merge, ...) that emit valid text commands so users learn the syntax organically.
- **Command History**: `Up` / `Down` arrows cycle prior commands.
- **Ambiguity Resolution**: If `name` matches both `first_name` and `full_name`, shows inline picker buttons:
  > `Which column did you mean?` `[full_name]` `[first_name]`

## 7. Secondary Views

### 7.1 Empty Home State
Drag-and-drop zone for `.xlsx` / `.csv` / `.tsv` / `.parquet`, `[ Choose File ]` button, `[ Try Sample Messy Dataset (50k rows) ]`, and persistent `🔒 Everything runs locally on your computer, offline`.

### 7.2 Progress View
Real-time progress bar, current pipeline stage (`Reading -> Filtering -> Writing`), estimated time remaining, and always-enabled `[ Cancel ]` button (atomic cleanup leaves no partial files).

### 7.3 Result Summary
Execution time, rows written vs input rows, clickable `[ Open File ]`, `[ Open Folder ]`, `[ Save as Recipe ]`, `[ Process Another ]`, plus link to `<output>-issues.csv` if malformed rows were isolated.

### 7.4 Recipes View
Card list of signed `.rfr` recipes showing title, plain-language summary, signature status (`Verified`), last run timestamp, `[ Run ]`, `[ Change Input File ]`, and `[ Delete ]`.

### 7.5 History (Audit Log) View
Tabular log of timestamp, role, redacted command, file, row counts, and status, plus `[ Verify Log Integrity ]` (green badge if hash chain intact, red alert banner if tampered).

### 7.6 Security Settings View
Plain-language controls backed by `policy.toml` (editable by `admin` role only):
- Allowed workspace input/output folders
- Sensitive columns to mask
- Full-export toggle & row confirmation threshold
- Output watermarking & optional `age` encryption

## 8. Security UX Matrix

| Situation | UI Behavior |
|-----------|-------------|
| Sensitive column | `🔒` badge + masked values in preview |
| Large export | Confirmation dialog showing row count & sensitive column warning |
| Insufficient role | Disabled export action + clear tooltip (`"Full export requires admin role"`) |
| Path outside workspace | Friendly action prompt: `"This file is outside your workspace. Authorize its folder or copy a working copy into workspace/input?"` (or blocked cleanly for `viewer`) |
| Macro file (`.xlsm`) | Blocked with message: `"Macro-enabled files are blocked for security. Re-save as .xlsx."` |
| Tampered audit log | High-visibility red integrity banner in History view |

**Zero-friction rule**: First launch automatically provisions `RowforgeWorkspace/{input,output,recipes}` with safe defaults so users never need to edit `policy.toml` manually, and confirmation popups appear only on high-risk thresholds (`> 100,000` rows, unmasking, or overwrite).

## 9. Design Tokens (`tokens.json`)

### Colors (WCAG AA >= 4.5:1 contrast)

| Token | Light | Dark | Usage |
|-------|-------|------|-------|
| `bg` | `#F8FAFC` | `#0F1419` | App background |
| `surface` | `#FFFFFF` | `#1A212B` | Cards and panels |
| `border` | `#E2E8F0` | `#2B3440` | Dividers and borders |
| `text` | `#0F172A` | `#E6EDF3` | Primary text |
| `text-muted` | `#64748B` | `#8B98A9` | Secondary text |
| `primary` | `#0F766E` | `#2DD4BF` | Primary CTA (`Run`) |
| `info` | `#2563EB` | `#60A5FA` | Command keywords |
| `success` | `#16A34A` | `#4ADE80` | Success states, intact audit chain |
| `warning` | `#D97706` | `#FBBF24` | Quality warnings |
| `danger` | `#DC2626` | `#F87171` | Errors, security blocks |
| `secure` | `#7C3AED` | `#A78BFA` | `🔒` badges and masking indicators |

### Typography, Spacing & Motion
- **UI Font**: `Inter` (fallback: `Segoe UI`, `SF Pro Text`).
- **Monospace Font** (CommandBox & numeric columns): `JetBrains Mono` (fallback: `Cascadia Mono`).
- **Scale**: `12px` (captions) / `14px` (body) / `16px` (command input) / `20px` (section headers) / `28px` (hero title).
- **Spacing Grid**: `4px` base (`4, 8, 12, 16, 24, 32`).
- **Radius**: `8px` (cards/inputs), `6px` (buttons).
- **Motion**: `150–200ms` subtle transitions only; respects OS `Reduce Motion` setting.

## 10. Components & States

Components: `CommandBox`, `UnderstandCard`, `PreviewTable`, `ColumnList`, `QualityBadge`, `SecurityBadge`, `ProgressPanel`, `RecipeCard`, `ConfirmDialog`, `Toast`.
Every interactive component defines states: `normal`, `hover`, `focus`, `active`, `disabled`, `loading`, `error`.

## 11. Keyboard Shortcuts

| Shortcut | Action |
|----------|--------|
| `Ctrl+O` | Open file |
| `Ctrl+Enter` | Run command |
| `Ctrl+L` | Focus CommandBox |
| `Ctrl+S` | Save as Recipe (`.rfr`) |
| `Ctrl+Z` | Undo last run (deletes unconsumed output if safe) |
| `Ctrl+H` | Open History |
| `F1` | Open Help & Command Dictionary |
| `Esc` | Cancel / Close dialog |

## 12. Accessibility

- Full keyboard navigation with logical tab order.
- Accessible labels on all widgets for screen readers.
- Color is never the sole indicator (paired with icons and text).
- Adjustable font scaling (`100%` to `150%`).
- Light, Dark, and System theme modes.
- Minimum clickable target size `32 x 32 px`.

## 13. Performance UX & PySide6 Implementation Notes

- Previews return in `< 1s` on large datasets using Apache Arrow (`arrow-rs`) streaming scan + 20-row limit.
- Heavy Rust work executes in `QThread` / `QRunnable` workers so the UI never freezes.
- `QMainWindow` + `QSplitter` layout; QSS stylesheets generated from a single `tokens.json` source.
- `CommandBox`: `QPlainTextEdit` + `QCompleter` + `QSyntaxHighlighter`.
- `PreviewTable`: `QTableView` + virtualized `QAbstractTableModel` populated solely from `rowforge_core` previews.
- Tested via `pytest-qt` + manual keyboard/screen-reader verification.

## 14. UX Metrics & Usability Testing Plan

| Metric | Target |
|--------|--------|
| Time to first successful result for new users | < 3 minutes |
| Commands understood on first attempt | > 85% |
| Failures due to column typos (after fuzzy suggestions) | < 10% |
| User satisfaction score (1–5) | >= 4.0 |

**Usability Test Protocol**: Recruit 5 non-technical users (admin/SMB) + 2 analysts -> assign 3 tasks (split by year, filter inactive rows, merge folder) -> observe without coaching -> expand `docs/commands/commands-en.md` / `commands-id.md` synonym dictionaries from real user phrasing -> re-test.
