use std::path::Path;

use crate::ast::{
    ColumnPredicate, ColumnRename, CommandAst, CompareOp, FilterExpr, Literal, OutputSpec,
    PipelineStep, SortKey, SourceSpec,
};
use crate::errors::{CommandLang, CoreError};
use crate::lexer::{tokenize, Token, TokenKind};

/// Parses a structured English or Indonesian command into a whitelisted `CommandAst`.
pub fn parse_command(input: &str, lang: CommandLang) -> Result<CommandAst, CoreError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(CoreError::parse(
            lang,
            0,
            "command cannot be empty",
            "perintah tidak boleh kosong",
            "try: filter status = \"active\" from data.csv save to out.xlsx",
            "coba: filter status = \"aktif\" dari data.csv simpan ke hasil.xlsx",
        ));
    }

    let tokens = tokenize(trimmed, lang)?;
    let mut parser = Parser {
        tokens: &tokens,
        cursor: 0,
        lang,
    };
    parser.parse_program()
}

struct Parser<'a> {
    tokens: &'a [Token],
    cursor: usize,
    lang: CommandLang,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.cursor)
    }

    fn peek_word(&self) -> Option<&'a str> {
        match self.peek()?.kind {
            TokenKind::Word { ref normalized, .. } => Some(normalized.as_str()),
            _ => None,
        }
    }

    fn peek_word_n(&self, offset: usize) -> Option<&'a str> {
        match self.tokens.get(self.cursor + offset)?.kind {
            TokenKind::Word { ref normalized, .. } => Some(normalized.as_str()),
            _ => None,
        }
    }

    fn current_pos(&self) -> usize {
        self.peek()
            .map_or_else(|| self.tokens.last().map_or(0, |t| t.pos), |t| t.pos)
    }

    fn advance(&mut self) -> Option<&'a Token> {
        let tok = self.tokens.get(self.cursor);
        if tok.is_some() {
            self.cursor += 1;
        }
        tok
    }

    fn consume_comma_if_any(&mut self) {
        while matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
            self.advance();
        }
    }

    fn is_at_clause_start(&self) -> bool {
        let Some(w) = self.peek_word() else {
            return false;
        };
        match self.lang {
            CommandLang::En => match w {
                "from" | "filter" | "sort" | "save" | "rename" => true,
                "keep" => matches!(
                    self.peek_word_n(1),
                    Some("columns" | "column" | "col" | "filter" | "rows")
                ),
                "drop" => matches!(self.peek_word_n(1), Some("columns" | "column" | "col")),
                _ => false,
            },
            CommandLang::Id => match w {
                "dari" | "filter" | "urutkan" | "simpan" | "jadi" => true,
                "di" => matches!(self.peek_word_n(1), Some("mana")),
                "ambil" => matches!(
                    self.peek_word_n(1),
                    Some("kolom" | "yang" | "baris" | "filter")
                ),
                "buang" => matches!(self.peek_word_n(1), Some("kolom")),
                "ubah" => matches!(self.peek_word_n(1), Some("nama")),
                _ => false,
            },
        }
    }

    fn parse_program(&mut self) -> Result<CommandAst, CoreError> {
        let mut source: Option<SourceSpec> = None;
        let mut output: Option<OutputSpec> = None;
        let mut steps: Vec<PipelineStep> = Vec::new();

        while self.peek().is_some() {
            self.consume_comma_if_any();
            if self.peek().is_none() {
                break;
            }

            let pos = self.current_pos();
            let word = self.peek_word().ok_or_else(|| {
                CoreError::parse(
                    self.lang,
                    pos,
                    "expected a command keyword",
                    "diharapkan kata kunci perintah",
                    "start with filter, from, sort, keep columns, or save to",
                    "awali dengan filter, dari, urutkan, ambil kolom, atau simpan ke",
                )
            })?;

            match (self.lang, word) {
                (CommandLang::En, "from") | (CommandLang::Id, "dari") => {
                    if source.is_some() {
                        return Err(CoreError::parse(
                            self.lang,
                            pos,
                            "multiple input sources specified",
                            "sumber file input ditulis lebih dari satu kali",
                            "specify only one 'from <file>' clause in v1",
                            "gunakan satu sumber 'dari <file>' pada v1",
                        ));
                    }
                    self.advance();
                    let path = self.expect_path()?;
                    source = Some(SourceSpec::File { path });
                }
                (CommandLang::En, "save") => {
                    self.advance();
                    if matches!(self.peek_word(), Some("to" | "as")) {
                        self.advance();
                    }
                    output = Some(self.parse_output_spec(output, pos)?);
                }
                (CommandLang::Id, "simpan") if self.peek_word_n(1) == Some("kolom") => {
                    self.advance();
                    self.advance();
                    let cols = self.parse_column_list()?;
                    steps.push(PipelineStep::KeepColumns { columns: cols });
                }
                (CommandLang::Id, "simpan") => {
                    self.advance();
                    if matches!(self.peek_word(), Some("ke" | "sebagai")) {
                        self.advance();
                    }
                    output = Some(self.parse_output_spec(output, pos)?);
                }
                (CommandLang::Id, "jadi") if self.peek_word_n(1) == Some("file") => {
                    self.advance();
                    self.advance();
                    output = Some(self.parse_output_spec(output, pos)?);
                }
                (CommandLang::En, "filter") => {
                    self.advance();
                    let expr = self.parse_or_expr()?;
                    steps.push(PipelineStep::Filter { expr });
                }
                (CommandLang::En, "keep")
                    if self.peek_word_n(1) == Some("filter")
                        || (self.peek_word_n(1) == Some("rows")
                            && self.peek_word_n(2) == Some("filter")) =>
                {
                    // `keep where ...` or `keep rows where ...`
                    self.advance();
                    if self.peek_word() == Some("rows") {
                        self.advance();
                    }
                    self.advance();
                    let expr = self.parse_or_expr()?;
                    steps.push(PipelineStep::Filter { expr });
                }
                (CommandLang::Id, "filter") => {
                    self.advance();
                    if self.peek_word() == Some("yang") {
                        self.advance();
                    }
                    let expr = self.parse_or_expr()?;
                    steps.push(PipelineStep::Filter { expr });
                }
                (CommandLang::Id, "di") if self.peek_word_n(1) == Some("mana") => {
                    self.advance();
                    self.advance();
                    let expr = self.parse_or_expr()?;
                    steps.push(PipelineStep::Filter { expr });
                }
                (CommandLang::Id, "ambil")
                    if matches!(self.peek_word_n(1), Some("yang" | "filter"))
                        || (self.peek_word_n(1) == Some("baris")
                            && (matches!(self.peek_word_n(2), Some("yang" | "filter"))
                                || (self.peek_word_n(2) == Some("di")
                                    && self.peek_word_n(3) == Some("mana")))) =>
                {
                    self.advance();
                    if self.peek_word() == Some("baris") {
                        self.advance();
                    }
                    if self.peek_word() == Some("di") && self.peek_word_n(1) == Some("mana") {
                        self.advance();
                        self.advance();
                    } else if matches!(self.peek_word(), Some("yang" | "filter")) {
                        self.advance();
                    }
                    let expr = self.parse_or_expr()?;
                    steps.push(PipelineStep::Filter { expr });
                }
                (CommandLang::En, "keep")
                    if matches!(self.peek_word_n(1), Some("columns" | "column" | "col")) =>
                {
                    self.advance();
                    self.advance();
                    let cols = self.parse_column_list()?;
                    steps.push(PipelineStep::KeepColumns { columns: cols });
                }
                (CommandLang::Id, "ambil") if self.peek_word_n(1) == Some("kolom") => {
                    self.advance();
                    self.advance();
                    let cols = self.parse_column_list()?;
                    steps.push(PipelineStep::KeepColumns { columns: cols });
                }
                (CommandLang::En, "drop")
                    if matches!(self.peek_word_n(1), Some("columns" | "column" | "col")) =>
                {
                    self.advance();
                    self.advance();
                    let cols = self.parse_column_list()?;
                    steps.push(PipelineStep::DropColumns { columns: cols });
                }
                (CommandLang::Id, "buang") if self.peek_word_n(1) == Some("kolom") => {
                    self.advance();
                    self.advance();
                    let cols = self.parse_column_list()?;
                    steps.push(PipelineStep::DropColumns { columns: cols });
                }
                (CommandLang::En, "rename") => {
                    self.advance();
                    if matches!(self.peek_word(), Some("column" | "columns" | "col")) {
                        self.advance();
                    }
                    let mappings = self.parse_rename_list()?;
                    steps.push(PipelineStep::RenameColumns { mappings });
                }
                (CommandLang::Id, "ubah") if self.peek_word_n(1) == Some("nama") => {
                    self.advance();
                    self.advance();
                    if self.peek_word() == Some("kolom") {
                        self.advance();
                    }
                    let mappings = self.parse_rename_list()?;
                    steps.push(PipelineStep::RenameColumns { mappings });
                }
                (CommandLang::En, "sort") => {
                    self.advance();
                    if self.peek_word() == Some("by") {
                        self.advance();
                    }
                    let keys = self.parse_sort_keys()?;
                    steps.push(PipelineStep::Sort { keys });
                }
                (CommandLang::Id, "urutkan") => {
                    self.advance();
                    if matches!(self.peek_word(), Some("berdasarkan" | "menurut")) {
                        self.advance();
                    }
                    let keys = self.parse_sort_keys()?;
                    steps.push(PipelineStep::Sort { keys });
                }
                (_, other) => {
                    return Err(CoreError::parse(
                        self.lang,
                        pos,
                        &format!("unrecognized command or misplaced token '{other}'"),
                        &format!("perintah tidak dikenali di dekat '{other}'"),
                        "supported v1 intents: from, filter, keep/drop columns, rename, sort, save to",
                        "perintah v1: dari, filter, ambil/buang kolom, ganti nama, urutkan, simpan ke",
                    ));
                }
            }
        }

        let source = source.ok_or_else(|| {
            CoreError::parse(
                self.lang,
                0,
                "missing input source ('from <file>')",
                "sumber file belum disebutkan ('dari <file>')",
                "add e.g. 'from employees.xlsx'",
                "tambahkan misalnya 'dari pegawai.xlsx'",
            )
        })?;

        Ok(CommandAst {
            version: 1,
            lang: self.lang,
            source,
            steps,
            output,
        })
    }

    fn parse_output_spec(
        &mut self,
        existing: Option<OutputSpec>,
        pos: usize,
    ) -> Result<OutputSpec, CoreError> {
        if existing.is_some() {
            return Err(CoreError::parse(
                self.lang,
                pos,
                "multiple output destinations specified",
                "tujuan file output ditulis lebih dari satu kali",
                "specify only one 'save to <file>'",
                "gunakan satu 'simpan ke <file>'",
            ));
        }
        let path = self.expect_path()?;
        let format = Path::new(&path)
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_else(|| "xlsx".to_owned());
        Ok(OutputSpec { path, format })
    }

    fn expect_path(&mut self) -> Result<String, CoreError> {
        let pos = self.current_pos();
        match self.advance().map(|t| &t.kind) {
            Some(TokenKind::StringLit(s)) => Ok(s.clone()),
            Some(TokenKind::Word { raw, .. }) => Ok(raw.clone()),
            _ => Err(CoreError::parse(
                self.lang,
                pos,
                "expected a file path",
                "diharapkan nama atau path file",
                "provide a filename like employees.xlsx",
                "berikan nama file seperti pegawai.xlsx",
            )),
        }
    }

    fn expect_ident(&mut self) -> Result<String, CoreError> {
        let pos = self.current_pos();
        match self.advance().map(|t| &t.kind) {
            Some(TokenKind::StringLit(s)) => Ok(s.clone()),
            Some(TokenKind::Word { raw, .. }) => Ok(raw.clone()),
            _ => Err(CoreError::parse(
                self.lang,
                pos,
                "expected a column name",
                "diharapkan nama kolom",
                "use a column name such as status or salary",
                "gunakan nama kolom seperti status atau gaji",
            )),
        }
    }

    fn parse_column_list(&mut self) -> Result<Vec<String>, CoreError> {
        let mut cols = Vec::new();
        while let Some(tok) = self.peek() {
            if self.is_at_clause_start() {
                break;
            }
            match &tok.kind {
                TokenKind::Comma => {
                    self.advance();
                    // Stop if comma was followed by another clause like `, sort ...`
                    if self.is_at_clause_start() {
                        break;
                    }
                }
                TokenKind::Word { .. } | TokenKind::StringLit(_) => {
                    cols.push(self.expect_ident()?);
                }
                _ => break,
            }
        }
        if cols.is_empty() {
            return Err(CoreError::parse(
                self.lang,
                self.current_pos(),
                "expected at least one column name",
                "diharapkan minimal satu nama kolom",
                "e.g. keep columns name, status",
                "contoh: ambil kolom nama, status",
            ));
        }
        Ok(cols)
    }

    fn parse_rename_list(&mut self) -> Result<Vec<ColumnRename>, CoreError> {
        let mut pairs = Vec::new();
        loop {
            if self.peek().is_none() || self.is_at_clause_start() {
                break;
            }
            let from = self.expect_ident()?;
            let sep = self.peek_word();
            let expected_sep = match self.lang {
                CommandLang::En => matches!(sep, Some("to" | "as")),
                CommandLang::Id => matches!(sep, Some("jadi" | "menjadi" | "ke")),
            };
            if !expected_sep {
                return Err(CoreError::parse(
                    self.lang,
                    self.current_pos(),
                    "expected 'to' or 'as' in rename clause",
                    "diharapkan 'jadi' atau 'menjadi' pada ganti nama",
                    "e.g. rename old_name to new_name",
                    "contoh: ganti nama lama jadi baru",
                ));
            }
            self.advance();
            let to = self.expect_ident()?;
            pairs.push(ColumnRename { from, to });

            if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                self.advance();
                if self.is_at_clause_start() {
                    break;
                }
            } else {
                break;
            }
        }
        if pairs.is_empty() {
            return Err(CoreError::parse(
                self.lang,
                self.current_pos(),
                "expected column rename mapping",
                "diharapkan pasangan nama kolom lama dan baru",
                "e.g. rename nik to national_id",
                "contoh: ganti nama nik jadi no_ktp",
            ));
        }
        Ok(pairs)
    }

    fn parse_sort_keys(&mut self) -> Result<Vec<SortKey>, CoreError> {
        let mut keys = Vec::new();
        loop {
            if self.peek().is_none() || self.is_at_clause_start() {
                break;
            }
            let col = self.expect_ident()?;
            let descending = match (self.lang, self.peek_word()) {
                (CommandLang::En, Some("asc")) => {
                    self.advance();
                    false
                }
                (CommandLang::En, Some("desc")) => {
                    self.advance();
                    true
                }
                (CommandLang::Id, Some("naik")) => {
                    self.advance();
                    false
                }
                (CommandLang::Id, Some("turun")) => {
                    self.advance();
                    true
                }
                _ => false,
            };
            keys.push(SortKey {
                column: col,
                descending,
            });

            if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                self.advance();
                if self.is_at_clause_start() {
                    break;
                }
            } else {
                break;
            }
        }
        if keys.is_empty() {
            return Err(CoreError::parse(
                self.lang,
                self.current_pos(),
                "expected at least one column to sort by",
                "diharapkan minimal satu kolom untuk diurutkan",
                "e.g. sort name asc",
                "contoh: urutkan nama naik",
            ));
        }
        Ok(keys)
    }

    fn parse_or_expr(&mut self) -> Result<FilterExpr, CoreError> {
        let mut items = vec![self.parse_and_expr()?];
        let or_kw = match self.lang {
            CommandLang::En => "or",
            CommandLang::Id => "atau",
        };
        while self.peek_word() == Some(or_kw) {
            self.advance();
            items.push(self.parse_and_expr()?);
        }
        if items.len() == 1 {
            Ok(items.remove(0))
        } else {
            Ok(FilterExpr::Or(items))
        }
    }

    fn parse_and_expr(&mut self) -> Result<FilterExpr, CoreError> {
        let mut items = vec![self.parse_not_expr()?];
        let and_kw = match self.lang {
            CommandLang::En => "and",
            CommandLang::Id => "dan",
        };
        while self.peek_word() == Some(and_kw) {
            self.advance();
            items.push(self.parse_not_expr()?);
        }
        if items.len() == 1 {
            Ok(items.remove(0))
        } else {
            Ok(FilterExpr::And(items))
        }
    }

    fn parse_not_expr(&mut self) -> Result<FilterExpr, CoreError> {
        let not_kw = match self.lang {
            CommandLang::En => "not",
            CommandLang::Id => "bukan",
        };
        if self.peek_word() == Some(not_kw) {
            self.advance();
            let inner = self.parse_not_expr()?;
            return Ok(FilterExpr::Not(Box::new(inner)));
        }
        self.parse_primary_expr()
    }

    fn parse_primary_expr(&mut self) -> Result<FilterExpr, CoreError> {
        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::LParen)) {
            self.advance();
            let inner = self.parse_or_expr()?;
            if !matches!(self.peek().map(|t| &t.kind), Some(TokenKind::RParen)) {
                return Err(CoreError::parse(
                    self.lang,
                    self.current_pos(),
                    "missing closing ')' in filter expression",
                    "kurung tutup ')' hilang pada kondisi filter",
                    "balance parentheses around boolean conditions",
                    "lengkapi tanda kurung penutup ')'",
                ));
            }
            self.advance();
            return Ok(inner);
        }

        // Special form: `year <col> [from] <y1> to <y2>` / `tahun <col> [dari] <y1> sampai <y2>`
        let year_kw = match self.lang {
            CommandLang::En => "year",
            CommandLang::Id => "tahun",
        };
        if self.peek_word() == Some(year_kw) {
            self.advance();
            let col = self.expect_ident()?;
            if (self.lang == CommandLang::En && self.peek_word() == Some("from"))
                || (self.lang == CommandLang::Id && self.peek_word() == Some("dari"))
            {
                self.advance();
            }
            if let Some((y1, y2)) = self.try_consume_dotdot_years() {
                return Ok(FilterExpr::Predicate(ColumnPredicate {
                    column: col,
                    op: CompareOp::YearBetween(y1, y2),
                }));
            }
            let y1 = self.expect_i32()?;
            let to_kw = match self.lang {
                CommandLang::En => matches!(self.peek_word(), Some("to" | "until")),
                CommandLang::Id => matches!(self.peek_word(), Some("sampai")),
            };
            if to_kw {
                self.advance();
                let y2 = self.expect_i32()?;
                return Ok(FilterExpr::Predicate(ColumnPredicate {
                    column: col,
                    op: CompareOp::YearBetween(y1, y2),
                }));
            }
            return Ok(FilterExpr::Predicate(ColumnPredicate {
                column: col,
                op: CompareOp::YearBetween(y1, y1),
            }));
        }

        let col = self.expect_ident()?;
        let op = self.parse_compare_op()?;
        Ok(FilterExpr::Predicate(ColumnPredicate { column: col, op }))
    }

    fn parse_compare_op(&mut self) -> Result<CompareOp, CoreError> {
        let pos = self.current_pos();
        if let Some(TokenKind::Op(sym)) = self.peek().map(|t| &t.kind) {
            let sym_owned = sym.clone();
            self.advance();
            let lit = self.expect_literal()?;
            return match sym_owned.as_str() {
                "=" => Ok(CompareOp::Eq(lit)),
                "!=" => Ok(CompareOp::Ne(lit)),
                ">" => Ok(CompareOp::Gt(lit)),
                "<" => Ok(CompareOp::Lt(lit)),
                ">=" => Ok(CompareOp::Ge(lit)),
                "<=" => Ok(CompareOp::Le(lit)),
                _ => unreachable!("lexer only emits known operators"),
            };
        }

        let word = self.peek_word().ok_or_else(|| {
            CoreError::parse(
                self.lang,
                pos,
                "expected comparison operator (=, !=, >, <, contains, in, between, is empty)",
                "diharapkan operator kondisi (=, !=, >, <, mengandung, dalam, antara, kosong)",
                "example: status = \"active\"",
                "contoh: status = \"aktif\"",
            )
        })?;

        match (self.lang, word) {
            (CommandLang::En, "year") | (CommandLang::Id, "tahun") => {
                self.advance();
                if matches!(self.peek_word(), Some("from" | "dari")) {
                    self.advance();
                }
                if let Some((y1, y2)) = self.try_consume_dotdot_years() {
                    return Ok(CompareOp::YearBetween(y1, y2));
                }
                let y1 = self.expect_i32()?;
                let has_end = match self.lang {
                    CommandLang::En => matches!(self.peek_word(), Some("to" | "until" | "and")),
                    CommandLang::Id => matches!(self.peek_word(), Some("sampai" | "dan")),
                };
                if has_end {
                    self.advance();
                    let y2 = self.expect_i32()?;
                    Ok(CompareOp::YearBetween(y1, y2))
                } else {
                    Ok(CompareOp::YearBetween(y1, y1))
                }
            }
            (CommandLang::En, "contains") | (CommandLang::Id, "mengandung") => {
                self.advance();
                let s = self.expect_string_or_word()?;
                Ok(CompareOp::Contains(s))
            }
            (CommandLang::En, "starts") if self.peek_word_n(1) == Some("with") => {
                self.advance();
                self.advance();
                let s = self.expect_string_or_word()?;
                Ok(CompareOp::StartsWith(s))
            }
            (CommandLang::Id, "diawali") => {
                self.advance();
                let s = self.expect_string_or_word()?;
                Ok(CompareOp::StartsWith(s))
            }
            (CommandLang::En, "ends") if self.peek_word_n(1) == Some("with") => {
                self.advance();
                self.advance();
                let s = self.expect_string_or_word()?;
                Ok(CompareOp::EndsWith(s))
            }
            (CommandLang::Id, "diakhiri") => {
                self.advance();
                let s = self.expect_string_or_word()?;
                Ok(CompareOp::EndsWith(s))
            }
            (CommandLang::En, "is") => {
                self.advance();
                if self.peek_word() == Some("not") && self.peek_word_n(1) == Some("empty") {
                    self.advance();
                    self.advance();
                    Ok(CompareOp::IsNotEmpty)
                } else if self.peek_word() == Some("empty") {
                    self.advance();
                    Ok(CompareOp::IsEmpty)
                } else {
                    let lit = self.expect_literal()?;
                    Ok(CompareOp::Eq(lit))
                }
            }
            (CommandLang::Id, "kosong") => {
                self.advance();
                Ok(CompareOp::IsEmpty)
            }
            (CommandLang::Id, "tidak") if self.peek_word_n(1) == Some("kosong") => {
                self.advance();
                self.advance();
                Ok(CompareOp::IsNotEmpty)
            }
            (CommandLang::En, "in") | (CommandLang::Id, "dalam") => {
                self.advance();
                let list = self.parse_literal_list()?;
                Ok(CompareOp::In(list))
            }
            (CommandLang::En, "between") => {
                self.advance();
                let low = self.expect_literal()?;
                if self.peek_word() != Some("and") {
                    return Err(CoreError::parse(
                        self.lang,
                        self.current_pos(),
                        "expected 'and' inside 'between' range",
                        "diharapkan 'dan'",
                        "example: salary between 1000 and 5000",
                        "contoh: gaji antara 1000 dan 5000",
                    ));
                }
                self.advance();
                let high = self.expect_literal()?;
                Ok(CompareOp::Between(low, high))
            }
            (CommandLang::Id, "antara") => {
                self.advance();
                let low = self.expect_literal()?;
                if self.peek_word() != Some("dan") {
                    return Err(CoreError::parse(
                        self.lang,
                        self.current_pos(),
                        "expected 'and'",
                        "diharapkan 'dan' di antara rentang nilai",
                        "example: salary between 1000 and 5000",
                        "contoh: gaji antara 1000 dan 5000",
                    ));
                }
                self.advance();
                let high = self.expect_literal()?;
                Ok(CompareOp::Between(low, high))
            }
            (_, other) => Err(CoreError::parse(
                self.lang,
                pos,
                &format!("unknown condition operator '{other}'"),
                &format!("operator kondisi '{other}' tidak dikenali"),
                "use =, !=, >, <, >=, <=, contains, starts with, ends with, is empty, in [...], between ... and ...",
                "gunakan =, !=, >, <, >=, <=, mengandung, diawali, diakhiri, kosong, tidak kosong, dalam [...], antara ... dan ...",
            )),
        }
    }

    fn parse_literal_list(&mut self) -> Result<Vec<Literal>, CoreError> {
        let pos = self.current_pos();
        if !matches!(self.peek().map(|t| &t.kind), Some(TokenKind::LBracket)) {
            return Err(CoreError::parse(
                self.lang,
                pos,
                "expected '[' to start value list",
                "diharapkan '[' untuk memulai daftar nilai",
                "example: city in [\"Jakarta\", \"Bandung\"]",
                "contoh: kota dalam [\"Jakarta\", \"Bandung\"]",
            ));
        }
        self.advance();
        let mut items = Vec::new();
        while let Some(tok) = self.peek() {
            match &tok.kind {
                TokenKind::RBracket => {
                    self.advance();
                    return Ok(items);
                }
                TokenKind::Comma => {
                    self.advance();
                }
                _ => {
                    items.push(self.expect_literal()?);
                }
            }
        }
        Err(CoreError::parse(
            self.lang,
            self.current_pos(),
            "missing closing ']' in list",
            "kurung siku penutup ']' hilang pada daftar nilai",
            "close list with ']'",
            "tutup daftar dengan ']'",
        ))
    }

    fn expect_literal(&mut self) -> Result<Literal, CoreError> {
        let pos = self.current_pos();
        match self.advance().map(|t| &t.kind) {
            Some(TokenKind::StringLit(s)) => Ok(Literal::Str(s.clone())),
            Some(TokenKind::Number(n)) => {
                if let Ok(i) = n.parse::<i64>() {
                    Ok(Literal::Int(i))
                } else if let Ok(f) = n.parse::<f64>() {
                    Ok(Literal::Float(f))
                } else {
                    Ok(Literal::Str(n.clone()))
                }
            }
            Some(TokenKind::Word { raw, normalized }) => match normalized.as_str() {
                "true" | "ya" => Ok(Literal::Bool(true)),
                "false" | "tidak" => Ok(Literal::Bool(false)),
                _ => Ok(Literal::Str(raw.clone())),
            },
            _ => Err(CoreError::parse(
                self.lang,
                pos,
                "expected a literal value (e.g. \"active\" or 2020)",
                "diharapkan nilai (misalnya \"aktif\" atau 2020)",
                "wrap text values in double quotes",
                "apit nilai teks dengan tanda kutip ganda",
            )),
        }
    }

    fn expect_string_or_word(&mut self) -> Result<String, CoreError> {
        let pos = self.current_pos();
        match self.advance().map(|t| &t.kind) {
            Some(TokenKind::StringLit(s)) => Ok(s.clone()),
            Some(TokenKind::Word { raw, .. }) => Ok(raw.clone()),
            Some(TokenKind::Number(n)) => Ok(n.clone()),
            _ => Err(CoreError::parse(
                self.lang,
                pos,
                "expected a text pattern",
                "diharapkan teks pencarian",
                "wrap text in quotes, e.g. contains \"abc\"",
                "apit teks dalam tanda kutip, mis. mengandung \"abc\"",
            )),
        }
    }

    fn expect_i32(&mut self) -> Result<i32, CoreError> {
        let pos = self.current_pos();
        match self.advance().map(|t| &t.kind) {
            Some(TokenKind::Number(n)) => n.parse::<i32>().map_err(|_| {
                CoreError::parse(
                    self.lang,
                    pos,
                    &format!("expected a whole year/integer, got '{n}'"),
                    &format!("diharapkan angka tahun bulat, bukan '{n}'"),
                    "use a 4-digit year such as 2018",
                    "gunakan tahun 4 digit seperti 2018",
                )
            }),
            _ => Err(CoreError::parse(
                self.lang,
                pos,
                "expected a numeric year",
                "diharapkan angka tahun",
                "use e.g. year join_date 2015 to 2018",
                "gunakan mis. tahun tgl_masuk 2015 sampai 2018",
            )),
        }
    }

    fn try_consume_dotdot_years(&mut self) -> Option<(i32, i32)> {
        let raw = match self.peek()?.kind {
            TokenKind::Word { ref raw, .. } => raw.as_str(),
            _ => return None,
        };
        let (left, right) = raw.split_once("..")?;
        let y1 = left.parse::<i32>().ok()?;
        let y2 = right.parse::<i32>().ok()?;
        self.advance();
        Some((y1, y2))
    }
}
