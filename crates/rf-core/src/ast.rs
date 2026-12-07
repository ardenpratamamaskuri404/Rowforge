use serde::{Deserialize, Serialize};

use crate::errors::CommandLang;

/// Complete whitelisted Abstract Syntax Tree for a Rowforge command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandAst {
    pub version: u32,
    pub lang: CommandLang,
    pub source: SourceSpec,
    pub steps: Vec<PipelineStep>,
    pub split: Option<SplitSpec>,
    pub output: Option<OutputSpec>,
}

/// Join semantics supported in v1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinKind {
    Inner,
    Left,
}

/// Input source specification (single file, folder concatenation, or 2-table join).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceSpec {
    File {
        path: String,
    },
    Folder {
        path: String,
    },
    Join {
        left: String,
        right: String,
        join_kind: JoinKind,
        keys: Vec<String>,
    },
}

/// Output destination specification (file or sanitized output subfolder).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputSpec {
    pub path: String,
    pub format: String,
    #[serde(default)]
    pub is_folder: bool,
}

/// Whitelisted v1 pipeline transformations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PipelineStep {
    Filter {
        expr: FilterExpr,
    },
    KeepColumns {
        columns: Vec<String>,
    },
    DropColumns {
        columns: Vec<String>,
    },
    RenameColumns {
        mappings: Vec<ColumnRename>,
    },
    Deduplicate {
        keys: Vec<String>,
    },
    Clean {
        rules: Vec<CleanRule>,
    },
    Summarize {
        aggs: Vec<AggSpec>,
        group_by: Vec<GroupKey>,
    },
    Sort {
        keys: Vec<SortKey>,
    },
}

/// Deterministic cleaning transformation rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum CleanRule {
    TrimAll,
    TrimColumn { column: String },
    Lowercase { column: String },
    Uppercase { column: String },
    Titlecase { column: String },
    NormalizeDate { column: String },
    NormalizeNumber { column: String },
    FillEmpty { column: String, value: String },
}

/// Supported aggregation functions for `summarize`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AggFunc {
    Sum,
    Avg,
    Count,
    Min,
    Max,
}

impl AggFunc {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Avg => "avg",
            Self::Count => "count",
            Self::Min => "min",
            Self::Max => "max",
        }
    }
}

/// Aggregation specification inside a `summarize` step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AggSpec {
    pub func: AggFunc,
    pub column: Option<String>,
    pub alias: String,
}

/// Supported time-bucket granularities for grouping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimePeriod {
    Day,
    Month,
    Year,
}

impl TimePeriod {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Month => "month",
            Self::Year => "year",
        }
    }
}

/// Grouping key inside a `summarize` step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupKey {
    pub column: String,
    pub period: Option<TimePeriod>,
    pub alias: String,
}

/// Post-pipeline dataset partitioning specification (`split` / `pisah`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitSpec {
    pub mode: SplitMode,
}

/// Supported split partitioning strategies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum SplitMode {
    Column {
        column: String,
    },
    YearRange {
        column: String,
        start: Option<i32>,
        end: Option<i32>,
    },
    ChunkRows {
        rows: usize,
    },
}

/// Single column rename pair.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnRename {
    pub from: String,
    pub to: String,
}

/// Single sort key specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortKey {
    pub column: String,
    pub descending: bool,
}

/// Boolean filter expression tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "logic", content = "args", rename_all = "snake_case")]
pub enum FilterExpr {
    And(Vec<FilterExpr>),
    Or(Vec<FilterExpr>),
    Not(Box<FilterExpr>),
    Predicate(ColumnPredicate),
}

/// Atomic predicate against a single column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnPredicate {
    pub column: String,
    pub op: CompareOp,
}

/// Whitelisted comparison and matching operators.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum CompareOp {
    Eq(Literal),
    Ne(Literal),
    Gt(Literal),
    Lt(Literal),
    Ge(Literal),
    Le(Literal),
    Contains(String),
    StartsWith(String),
    EndsWith(String),
    IsEmpty,
    IsNotEmpty,
    In(Vec<Literal>),
    Between(Literal, Literal),
    YearBetween(i32, i32),
}

/// Typed literal value inside predicates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Literal {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
}

impl Literal {
    #[must_use]
    pub fn display_text(&self) -> String {
        match self {
            Self::Int(i) => i.to_string(),
            Self::Float(f) => f.to_string(),
            Self::Bool(b) => b.to_string(),
            Self::Str(s) => format!("\"{s}\""),
        }
    }

    #[must_use]
    pub fn raw_text(&self) -> String {
        match self {
            Self::Int(i) => i.to_string(),
            Self::Float(f) => f.to_string(),
            Self::Bool(b) => b.to_string(),
            Self::Str(s) => s.clone(),
        }
    }
}
