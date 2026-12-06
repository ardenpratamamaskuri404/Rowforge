# Command Engine (Structured Plain Commands, Not AI)

Rowforge translates structured user sentences into **deterministic whitelisted operations** using a formal grammar and language-specific keyword dictionaries—never probabilistic model guessing.

## Processing Pipeline

1. **Language Pack Selection**: Select the active command dictionary (`en` or `id`, configurable in CLI/GUI or auto-detected via explicit `--lang` flag; see [commands-en.md](../commands/commands-en.md) and [commands-id.md](../commands/commands-id.md)).
2. **Normalization**: Lowercase keywords (preserving quoted string literals), collapse whitespace, and apply exact synonym mappings (e.g., `"drop"` -> `remove`, `"buang"` -> `hapus`).
3. **Tokenization**: Identify keywords, column identifiers, quoted string values, numbers, lists, and dates.
4. **Parsing**: Deterministic grammar parser (`chumsky` or `pest`) builds a typed Abstract Syntax Tree (AST).
5. **Column Matching**: Match typed column names against the real file schema in three tiers:
   - Tier 1: Exact match
   - Tier 2: Case-insensitive & whitespace/underscore-normalized match
   - Tier 3: Fuzzy match (`strsim` Jaro-Winkler / Levenshtein) — **always prompts the user to confirm** if fuzzy or ambiguous; never silently guesses.
6. **Validation**: Verify every operation is in the AST whitelist, operands match column types, and paths satisfy `policy.toml`.
7. **Human Explanation**: Generate `"I understand: ..."` (or `"Saya paham: ..."`) summarizing the exact plan in plain language.
8. **Preview**: Compute affected row count + up to **20 masked sample rows**.
9. **Confirmation & Execution**: Require explicit confirmation (and extra confirmation for large exports) before executing.

## Core Intents (Overview)

Rowforge supports 10 core intents across both English ([commands-en.md](../commands/commands-en.md)) and Indonesian ([commands-id.md](../commands/commands-id.md)):

| Intent | Purpose | Full Spec |
|--------|---------|-----------|
| `source` | Open input file or folder | `docs/commands/commands-en.md` / `commands-id.md` |
| `filter` | Filter rows by conditions and date/year ranges | `docs/commands/commands-en.md` / `commands-id.md` |
| `split` | Split dataset by year range, column value, or N rows | `docs/commands/commands-en.md` / `commands-id.md` |
| `deduplicate` | Remove or flag duplicates on key column(s) | `docs/commands/commands-en.md` / `commands-id.md` |
| `sort` | Multi-column ascending/descending sort | `docs/commands/commands-en.md` / `commands-id.md` |
| `columns` | Keep, drop, rename, or reorder columns | `docs/commands/commands-en.md` / `commands-id.md` |
| `clean` | Trim spaces, normalize case, dates, numbers, nulls | `docs/commands/commands-en.md` / `commands-id.md` |
| `merge` | Concatenate all files in a folder **or** join two tables on key(s) | `docs/commands/commands-en.md` / `commands-id.md` |
| `summarize` | Group & aggregate (`sum`, `avg`, `count`, `min`, `max`) by column/period | `docs/commands/commands-en.md` / `commands-id.md` |
| `save` | Write single clean output file (`.xlsx`, `.csv`, `.parquet`) | `docs/commands/commands-en.md` / `commands-id.md` |

## Condition Operators

- Comparisons: `=`, `!=`, `>`, `<`, `>=`, `<=`
- Text matching: `contains`, `starts with`, `ends with` (ID: `mengandung`, `diawali`, `diakhiri`)
- Null checks: `is empty`, `is not empty` (ID: `kosong`, `tidak kosong`)
- Membership & ranges: `in [a, b]`, `between x and y` (ID: `dalam [a, b]`, `antara x dan y`)
- Boolean combinators: `and`, `or`, `not` (ID: `dan`, `atau`, `bukan`) with parentheses `(...)`

## Example AST

Command:
`filter status = "inactive" and join_year 2015 to 2018 from employees.xlsx save to result.xlsx`

```json
{
  "version": 1,
  "lang": "en",
  "source": { "kind": "file", "path": "employees.xlsx" },
  "steps": [
    {
      "op": "filter",
      "where": {
        "and": [
          { "col": "status", "op": "eq", "value": "inactive" },
          { "col": "join_date", "op": "year_between", "value": [2015, 2018] }
        ]
      }
    }
  ],
  "output": { "path": "result.xlsx", "format": "xlsx" }
}
```

## Signed Recipes (`.rfr`)

Frequently used commands can be saved as **Rowforge Recipes** (`.rfr` files):
- Contains canonical JSON of the validated AST + metadata (`created_at`, `schema_fingerprint`, `author`).
- Signed locally using **HMAC-SHA256** or **Ed25519** (key stored in OS keyring or a restricted local key file outside `input_dirs`/`output_dir`).
- Signature is verified before execution; tampered or unsigned recipes are rejected.
- Recipes cannot inject arbitrary code because they contain only whitelisted AST nodes.

## Error Handling

Errors must be actionable and non-technical:
> `Column 'statu' was not found. Did you mean 'status'?`

Rowforge **never** executes a partial or ambiguous command silently.
