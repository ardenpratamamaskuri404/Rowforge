use serde::{Deserialize, Serialize};

use crate::errors::CommandLang;

/// Complete whitelisted Abstract Syntax Tree for a Rowforge v1 command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandAst {
    pub version: u32,
    pub lang: CommandLang,
    pub source: SourceSpec,
    pub steps: Vec<PipelineStep>,
    pub output: Option<OutputSpec>,
}

/// Input source specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceSpec {
    File { path: String },
}

/// Output destination specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputSpec {
    pub path: String,
    pub format: String,
}

/// Whitelisted v1 pipeline transformations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PipelineStep {
    Filter { expr: FilterExpr },
    KeepColumns { columns: Vec<String> },
    DropColumns { columns: Vec<String> },
    RenameColumns { mappings: Vec<ColumnRename> },
    Sort { keys: Vec<SortKey> },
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
