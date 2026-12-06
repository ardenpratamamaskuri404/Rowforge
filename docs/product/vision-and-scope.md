# Vision and Scope

## Problem

People working with large Excel and CSV files (hundreds of thousands of rows, dozens of columns) spend hours manually filtering, splitting, cleaning, and formatting spreadsheets. Desktop spreadsheet tools become slow, freeze, and are error-prone at scale.

## Vision

> Describe the job. Get clean data. Entirely offline.

Type what you want in plain structured commands, and get clean processed data in one output file—on your own machine, offline and secure.

## Target Users

- Operations, admin, HR, finance, warehouse, and school/university staff
- Small-to-medium businesses (SMBs) and entry-level data analysts
- Teams handling sensitive records (customers, employees, students, transactions)

## Example Commands

- `filter status = "inactive" from employees.xlsx save to result.xlsx`
- `split sales.csv by year column order_date from 2015 to 2018 save to split.xlsx`
- `remove duplicates by national_id, sort name asc, keep columns name, national_id, city save to clean.xlsx`
- `merge folder branches/ into one, then summarize total sales by month save to summary.xlsx`

*(Both English and Indonesian command packs are supported; see [commands-en.md](../commands/commands-en.md) and [commands-id.md](../commands/commands-id.md).)*

## Core Principles

1. **Not AI**: Strictly deterministic behavior. The exact same command and input always yield the exact same output.
2. **Local-first and offline**: Zero network calls or external APIs.
3. **Secure by default**: Minimal permissions, sandboxed workspace paths, and tamper-evident audit logs.
4. **Transparent before execution**: Before modifying or writing anything, Rowforge displays `"I understand: ..."` and a masked preview.
5. **One clean result**: Outputs a single formatted file matching the request (with explicit, policy-governed exceptions for multi-file splits and error logs).

## Out of Scope (Explicit Non-Goals)

- LLM/AI models or unconstrained natural-language guessing
- Executing user-supplied code, scripts, or Excel macros
- Cloud synchronization or online real-time collaboration
- Cell-by-cell interactive spreadsheet editing (Rowforge focuses on repeatable automation)

## Success Metrics

- Filter and write 500,000 rows x 50 columns in seconds, not minutes
- Non-technical users succeed with the 5 core commands without reading a manual
- Zero critical security findings in security audits and CI gates
