# Command Specification — English (`--lang en`)

This document defines the **English** command keywords, synonyms, operators, and grammar examples for Rowforge. For Indonesian commands, see [commands-id.md](commands-id.md).

## 1. Core Intents & Keywords

| Intent | Primary Keywords | Accepted Synonyms | Example |
|--------|------------------|-------------------|---------|
| **Source** | `from`, `open` | `read`, `load` | `from employees.xlsx` |
| **Filter** | `filter`, `where` | `keep where`, `select where` | `filter status = "inactive"` |
| **Date / Year** | `year`, `from ... to ...`, `between ... and ...` | `in year`, `since` | `year join_date 2015 to 2018` |
| **Split** | `split`, `by` | `partition`, `group by` | `split by city`, `split by 50000 rows` |
| **Deduplicate** | `remove duplicates`, `deduplicate` | `unique`, `drop duplicates` | `remove duplicates by national_id` |
| **Sort** | `sort`, `asc`, `desc` | `order by`, `ascending`, `descending` | `sort name asc, salary desc` |
| **Columns** | `keep columns`, `drop columns`, `rename` | `select columns`, `remove columns` | `keep columns name, national_id` |
| **Clean** | `clean`, `trim`, `normalize` | `format`, `standardize` | `trim all`, `normalize date join_date` |
| **Merge (Folder)** | `merge folder` | `combine folder`, `concat folder` | `merge folder branches/ into one` |
| **Join (2 Tables)** | `join ... with ... on ...` | `inner join`, `left join` | `left join orders.csv with customers.csv on customer_id` |
| **Summarize** | `sum`, `avg`, `count`, `min`, `max`, `by` | `total`, `average`, `summarize` | `summarize sum sales by month` |
| **Save** | `save to` | `export to`, `write to` | `save to result.xlsx` |

## 2. Condition Operators

- Comparisons: `=`, `!=`, `>`, `<`, `>=`, `<=`
- String matching: `contains`, `starts with`, `ends with`
- Null checks: `is empty`, `is not empty`
- Set & range: `in [a, b, c]`, `between x and y`
- Logical combinators: `and`, `or`, `not`, parentheses `(...)`

## 3. Complete Examples

```text
# Filter + date range
filter status = "inactive" and year join_date 2015 to 2018 from employees.xlsx save to inactive_2015_2018.xlsx

# Deduplicate + sort + select columns
remove duplicates by national_id, sort name asc, keep columns name, national_id, city from customers.csv save to clean_customers.xlsx

# Split into multi-sheet workbook
split sales.csv by year column order_date from 2021 to 2024 save to sales_by_year.xlsx

# Split into separate files inside output_dir
split sales.csv by city into folder output_cities/

# Folder concatenation + monthly aggregation
merge folder branches/ into one, summarize sum revenue, count order_id by month(order_date) save to monthly_summary.xlsx

# Two-table left join
left join orders.csv with customers.csv on customer_id, keep columns order_id, customer_name, total save to enriched_orders.xlsx
```

## 4. Explanation Output (`"I understand: ..."`)

For:
`filter status = "inactive" from employees.xlsx save to result.xlsx`

Rowforge displays:
> **I understand:** Read `employees.xlsx`, keep rows where `status` equals `"inactive"`, and write 1 formatted file to `output/result.xlsx`.
