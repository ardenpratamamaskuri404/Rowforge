use std::path::Path;

use crate::ast::{
    AggFunc, AggSpec, CleanRule, ColumnPredicate, ColumnRename, CommandAst, CompareOp, FilterExpr,
    GroupKey, JoinKind, Literal, OutputSpec, PipelineStep, SortKey, SourceSpec, SplitMode,
    SplitSpec, TimePeriod,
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

    fn consume_separators(&mut self) {
        loop {
            while matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                self.advance();
            }
            let is_connector = matches!(
                (self.lang, self.peek_word()),
                (CommandLang::En, Some("then")) | (CommandLang::Id, Some("lalu" | "kemudian"))
            );
            if is_connector {
                self.advance();
                continue;
            }
            break;
        }
    }

    fn is_at_clause_start(&self) -> bool {
        let Some(w) = self.peek_word() else {
            return false;
        };
        match self.lang {
            CommandLang::En => match w {
                "from" | "filter" | "sort" | "save" | "rename" | "split" | "deduplicate"
                | "unique" | "clean" | "summarize" | "then" => true,
                "into" => self.peek_word_n(1) == Some("folder"),
                "keep" => matches!(
                    self.peek_word_n(1),
                    Some("columns" | "column" | "col" | "filter" | "rows")
                ),
                "drop" => matches!(
                    self.peek_word_n(1),
                    Some("columns" | "column" | "col" | "duplicates")
                ),
                "trim" | "normalize" => true,
                "merge" => self.peek_word_n(1) == Some("folder"),
                "left" | "inner" => self.peek_word_n(1) == Some("join"),
                "join" => true,
                _ => false,
            },
            CommandLang::Id => match w {
                "dari" | "filter" | "urutkan" | "simpan" | "pisah" | "rapikan" | "samakan"
                | "ringkas" | "hitung" | "unik" | "gabungkan" | "lalu" | "kemudian" => true,
                "jadi" => matches!(self.peek_word_n(1), Some("file" | "folder")),
                "di" => matches!(self.peek_word_n(1), Some("mana")),
                "ambil" => matches!(
                    self.peek_word_n(1),
                    Some("kolom" | "yang" | "baris" | "filter")
                ),
                "buang" => matches!(self.peek_word_n(1), Some("kolom" | "duplikat")),
                "ubah" => matches!(self.peek_word_n(1), Some("nama")),
                "gabung" => self.peek_word_n(1) == Some("folder"),
                "left" | "inner" => self.peek_word_n(1) == Some("join"),
                _ => false,
            },
        }
    }

    fn set_source_once(
        &self,
        existing: &mut Option<SourceSpec>,
        spec: SourceSpec,
        pos: usize,
    ) -> Result<(), CoreError> {
        if existing.is_some() {
            return Err(CoreError::parse(
                self.lang,
                pos,
                "multiple input sources specified",
                "sumber input ditulis lebih dari satu kali",
                "specify only one source ('from', 'merge folder', or 'join') in a command",
                "gunakan satu sumber ('dari', 'gabung folder', atau 'join') dalam satu perintah",
            ));
        }
        *existing = Some(spec);
        Ok(())
    }

    fn set_output_once(
        &self,
        existing: &mut Option<OutputSpec>,
        spec: OutputSpec,
        pos: usize,
    ) -> Result<(), CoreError> {
        if existing.is_some() {
            return Err(CoreError::parse(
                self.lang,
                pos,
                "multiple output destinations specified",
                "tujuan output ditulis lebih dari satu kali",
                "specify only one 'save to <file>' or 'into folder <name>'",
                "gunakan satu 'simpan ke <file>' atau 'jadi folder <nama>'",
            ));
        }
        *existing = Some(spec);
        Ok(())
    }

    fn parse_program(&mut self) -> Result<CommandAst, CoreError> {
        let mut source: Option<SourceSpec> = None;
        let mut output: Option<OutputSpec> = None;
        let mut split: Option<SplitSpec> = None;
        let mut steps: Vec<PipelineStep> = Vec::new();

        while self.peek().is_some() {
            self.consume_separators();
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
                    "start with filter, from, split, clean, deduplicate, merge, join, summarize, sort, or save to",
                    "awali dengan filter, dari, pisah, rapikan, hapus duplikat, gabung, ringkas, urutkan, atau simpan ke",
                )
            })?;

            match (self.lang, word) {
                (CommandLang::En, "from") | (CommandLang::Id, "dari") => {
                    self.advance();
                    let path = self.expect_path()?;
                    self.set_source_once(&mut source, SourceSpec::File { path }, pos)?;
                }
                (CommandLang::En, "merge") | (CommandLang::Id, "gabung")
                    if self.peek_word_n(1) == Some("folder") =>
                {
                    self.advance();
                    self.advance();
                    let path = self.expect_path()?;
                    if (self.lang == CommandLang::En
                        && self.peek_word() == Some("into")
                        && self.peek_word_n(1) == Some("one"))
                        || (self.lang == CommandLang::Id
                            && self.peek_word() == Some("jadi")
                            && self.peek_word_n(1) == Some("satu"))
                    {
                        self.advance();
                        self.advance();
                    }
                    self.set_source_once(&mut source, SourceSpec::Folder { path }, pos)?;
                }
                (CommandLang::En, "left" | "inner") | (CommandLang::Id, "left" | "inner")
                    if self.peek_word_n(1) == Some("join") =>
                {
                    let kind = if word == "left" {
                        JoinKind::Left
                    } else {
                        JoinKind::Inner
                    };
                    self.advance();
                    self.advance();
                    let spec = self.parse_join_spec(kind)?;
                    self.set_source_once(&mut source, spec, pos)?;
                }
                (CommandLang::En, "join") => {
                    self.advance();
                    let spec = self.parse_join_spec(JoinKind::Inner)?;
                    self.set_source_once(&mut source, spec, pos)?;
                }
                (CommandLang::Id, "gabungkan") => {
                    self.advance();
                    let spec = self.parse_join_spec(JoinKind::Inner)?;
                    self.set_source_once(&mut source, spec, pos)?;
                }
                (CommandLang::En, "save") => {
                    self.advance();
                    if matches!(self.peek_word(), Some("to" | "as")) {
                        self.advance();
                    }
                    let spec = self.parse_output_spec(false)?;
                    self.set_output_once(&mut output, spec, pos)?;
                }
                (CommandLang::En, "into") if self.peek_word_n(1) == Some("folder") => {
                    self.advance();
                    self.advance();
                    let spec = self.parse_output_spec(true)?;
                    self.set_output_once(&mut output, spec, pos)?;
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
                    if self.peek_word() == Some("folder") {
                        self.advance();
                        let spec = self.parse_output_spec(true)?;
                        self.set_output_once(&mut output, spec, pos)?;
                    } else {
                        let spec = self.parse_output_spec(false)?;
                        self.set_output_once(&mut output, spec, pos)?;
                    }
                }
                (CommandLang::Id, "jadi") if self.peek_word_n(1) == Some("folder") => {
                    self.advance();
                    self.advance();
                    let spec = self.parse_output_spec(true)?;
                    self.set_output_once(&mut output, spec, pos)?;
                }
                (CommandLang::Id, "jadi") if self.peek_word_n(1) == Some("file") => {
                    self.advance();
                    self.advance();
                    let spec = self.parse_output_spec(false)?;
                    self.set_output_once(&mut output, spec, pos)?;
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
                (CommandLang::En, "drop") if self.peek_word_n(1) == Some("duplicates") => {
                    self.advance();
                    self.advance();
                    let keys = self.parse_optional_dedup_keys()?;
                    steps.push(PipelineStep::Deduplicate { keys });
                }
                (CommandLang::En, "deduplicate" | "unique") => {
                    self.advance();
                    let keys = self.parse_optional_dedup_keys()?;
                    steps.push(PipelineStep::Deduplicate { keys });
                }
                (CommandLang::Id, "buang") if self.peek_word_n(1) == Some("duplikat") => {
                    self.advance();
                    self.advance();
                    let keys = self.parse_optional_dedup_keys()?;
                    steps.push(PipelineStep::Deduplicate { keys });
                }
                (CommandLang::Id, "unik") => {
                    self.advance();
                    let keys = self.parse_optional_dedup_keys()?;
                    steps.push(PipelineStep::Deduplicate { keys });
                }
                (CommandLang::En, "clean") => {
                    self.advance();
                    let rules = self.parse_clean_rules()?;
                    steps.push(PipelineStep::Clean { rules });
                }
                (CommandLang::En, "trim" | "normalize") => {
                    let rules = self.parse_clean_rules()?;
                    steps.push(PipelineStep::Clean { rules });
                }
                (CommandLang::Id, "rapikan" | "samakan") => {
                    self.advance();
                    if word == "samakan" && self.peek_word() == Some("format") {
                        self.advance();
                    }
                    let rules = self.parse_clean_rules()?;
                    steps.push(PipelineStep::Clean { rules });
                }
                (CommandLang::En, "summarize") | (CommandLang::Id, "ringkas" | "hitung") => {
                    self.advance();
                    let (aggs, group_by) = self.parse_summarize()?;
                    steps.push(PipelineStep::Summarize { aggs, group_by });
                }
                (CommandLang::En, "split") | (CommandLang::Id, "pisah") => {
                    if split.is_some() {
                        return Err(CoreError::parse(
                            self.lang,
                            pos,
                            "multiple split clauses specified",
                            "klausa pisah ditulis lebih dari satu kali",
                            "use a single 'split by ...' clause per command",
                            "gunakan satu klausa 'pisah per ...' per perintah",
                        ));
                    }
                    self.advance();
                    // Allow optional inline source path (`split sales.csv by city ...`)
                    let by_kw = match self.lang {
                        CommandLang::En => matches!(self.peek_word(), Some("by" | "per")),
                        CommandLang::Id => {
                            matches!(self.peek_word(), Some("per" | "berdasarkan" | "menurut"))
                        }
                    };
                    if !by_kw {
                        let path = self.expect_path()?;
                        self.set_source_once(&mut source, SourceSpec::File { path }, pos)?;
                    }
                    split = Some(self.parse_split_spec()?);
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
                        "supported v1 intents: from, merge folder, join, filter, clean, deduplicate, summarize, keep/drop columns, rename, sort, split, save to",
                        "perintah v1: dari, gabung folder, join, filter, rapikan, buang duplikat, ringkas, ambil/buang kolom, ubah nama, urutkan, pisah, simpan ke",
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
            split,
            output,
        })
    }

    fn parse_join_spec(&mut self, kind: JoinKind) -> Result<SourceSpec, CoreError> {
        let left = self.expect_path()?;
        let sep_ok = match self.lang {
            CommandLang::En => self.peek_word() == Some("with"),
            CommandLang::Id => matches!(self.peek_word(), Some("dengan" | "with")),
        };
        if !sep_ok {
            return Err(CoreError::parse(
                self.lang,
                self.current_pos(),
                "expected 'with <right_file>' in join clause",
                "diharapkan 'dengan <file_kanan>' pada klausa join",
                "example: left join orders.csv with customers.csv on customer_id",
                "contoh: left join pesanan.csv dengan pelanggan.csv berdasarkan id_pelanggan",
            ));
        }
        self.advance();
        let right = self.expect_path()?;
        let on_ok = match self.lang {
            CommandLang::En => self.peek_word() == Some("on"),
            CommandLang::Id => matches!(self.peek_word(), Some("berdasarkan" | "pada" | "on")),
        };
        if !on_ok {
            return Err(CoreError::parse(
                self.lang,
                self.current_pos(),
                "expected 'on <key_column>' in join clause",
                "diharapkan 'berdasarkan <kolom_kunci>' pada klausa join",
                "example: left join orders.csv with customers.csv on customer_id",
                "contoh: left join pesanan.csv dengan pelanggan.csv berdasarkan id_pelanggan",
            ));
        }
        self.advance();
        let keys = self.parse_column_list()?;
        Ok(SourceSpec::Join {
            left,
            right,
            join_kind: kind,
            keys,
        })
    }

    fn parse_optional_dedup_keys(&mut self) -> Result<Vec<String>, CoreError> {
        let has_by = match self.lang {
            CommandLang::En => self.peek_word() == Some("by"),
            CommandLang::Id => matches!(self.peek_word(), Some("berdasarkan" | "per")),
        };
        if !has_by {
            return Ok(Vec::new());
        }
        self.advance();
        self.parse_column_list()
    }

    fn parse_clean_rules(&mut self) -> Result<Vec<CleanRule>, CoreError> {
        let mut rules = Vec::new();
        loop {
            if self.peek().is_none() {
                break;
            }
            // Stop at other major clauses (keeping `trim` / `normalize` inside `clean`).
            if matches!(
                self.peek_word(),
                Some(
                    "from"
                        | "dari"
                        | "filter"
                        | "sort"
                        | "urutkan"
                        | "save"
                        | "simpan"
                        | "split"
                        | "pisah"
                        | "summarize"
                        | "ringkas"
                        | "deduplicate"
                        | "keep"
                        | "drop"
                        | "ambil"
                        | "buang"
                        | "rename"
                        | "ubah"
                        | "into"
                        | "jadi"
                        | "then"
                        | "lalu"
                        | "kemudian"
                )
            ) && !(matches!(self.peek_word(), Some("buang"))
                && self.peek_word_n(1) == Some("duplikat"))
            {
                break;
            }

            let pos = self.current_pos();
            let Some(kw) = self.peek_word() else {
                break;
            };
            let rule = match (self.lang, kw) {
                (CommandLang::En, "trim") | (CommandLang::Id, "trim" | "spasi") => {
                    self.advance();
                    if matches!(self.peek_word(), Some("all" | "semua")) {
                        self.advance();
                        CleanRule::TrimAll
                    } else {
                        let column = self.expect_ident()?;
                        CleanRule::TrimColumn { column }
                    }
                }
                (CommandLang::En, "all") | (CommandLang::Id, "semua") => {
                    self.advance();
                    CleanRule::TrimAll
                }
                (CommandLang::En, "lowercase" | "lower") => {
                    self.advance();
                    CleanRule::Lowercase {
                        column: self.expect_ident()?,
                    }
                }
                (CommandLang::En, "uppercase" | "upper") => {
                    self.advance();
                    CleanRule::Uppercase {
                        column: self.expect_ident()?,
                    }
                }
                (CommandLang::En, "titlecase" | "title") => {
                    self.advance();
                    CleanRule::Titlecase {
                        column: self.expect_ident()?,
                    }
                }
                (CommandLang::Id, "huruf") => {
                    self.advance();
                    match self.peek_word() {
                        Some("kecil") => {
                            self.advance();
                            CleanRule::Lowercase {
                                column: self.expect_ident()?,
                            }
                        }
                        Some("besar") => {
                            self.advance();
                            CleanRule::Uppercase {
                                column: self.expect_ident()?,
                            }
                        }
                        Some("kapital") => {
                            self.advance();
                            CleanRule::Titlecase {
                                column: self.expect_ident()?,
                            }
                        }
                        _ => {
                            return Err(CoreError::parse(
                                self.lang,
                                self.current_pos(),
                                "expected case target",
                                "diharapkan 'kecil', 'besar', atau 'kapital' setelah 'huruf'",
                                "use e.g. lowercase email",
                                "contoh: rapikan huruf kecil email",
                            ));
                        }
                    }
                }
                (CommandLang::En, "normalize") | (CommandLang::Id, "samakan") => {
                    self.advance();
                    if self.peek_word() == Some("format") {
                        self.advance();
                    }
                    self.parse_clean_typed_target(pos)?
                }
                (CommandLang::En, "date" | "number") | (CommandLang::Id, "tanggal" | "angka") => {
                    self.parse_clean_typed_target(pos)?
                }
                (CommandLang::En, "fill") if self.peek_word_n(1) == Some("empty") => {
                    self.advance();
                    self.advance();
                    let column = self.expect_ident()?;
                    if self.peek_word() != Some("with") {
                        return Err(CoreError::parse(
                            self.lang,
                            self.current_pos(),
                            "expected 'with <value>' in fill empty rule",
                            "diharapkan 'dengan <nilai>'",
                            "example: clean fill empty status with \"unknown\"",
                            "contoh: rapikan isi kosong status dengan \"tidak ada\"",
                        ));
                    }
                    self.advance();
                    let value = self.expect_string_or_word()?;
                    CleanRule::FillEmpty { column, value }
                }
                (CommandLang::Id, "isi") if self.peek_word_n(1) == Some("kosong") => {
                    self.advance();
                    self.advance();
                    let column = self.expect_ident()?;
                    if self.peek_word() != Some("dengan") {
                        return Err(CoreError::parse(
                            self.lang,
                            self.current_pos(),
                            "expected 'with <value>'",
                            "diharapkan 'dengan <nilai>' pada aturan isi kosong",
                            "example: clean fill empty status with \"unknown\"",
                            "contoh: rapikan isi kosong status dengan \"tidak ada\"",
                        ));
                    }
                    self.advance();
                    let value = self.expect_string_or_word()?;
                    CleanRule::FillEmpty { column, value }
                }
                (_, other) => {
                    return Err(CoreError::parse(
                        self.lang,
                        pos,
                        &format!("unknown clean rule '{other}'"),
                        &format!("aturan rapikan '{other}' tidak dikenali"),
                        "supported: trim all, trim <col>, lowercase <col>, uppercase <col>, normalize date <col>, normalize number <col>, fill empty <col> with <val>",
                        "didukung: trim semua, trim <kolom>, huruf kecil <kolom>, huruf besar <kolom>, tanggal <kolom>, angka <kolom>, isi kosong <kolom> dengan <nilai>",
                    ));
                }
            };
            rules.push(rule);

            if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                self.advance();
                if self.is_at_clause_start()
                    && !matches!(self.peek_word(), Some("trim" | "normalize"))
                {
                    break;
                }
            } else {
                break;
            }
        }
        if rules.is_empty() {
            return Err(CoreError::parse(
                self.lang,
                self.current_pos(),
                "expected at least one cleaning action",
                "diharapkan minimal satu aturan pembersihan",
                "example: clean trim all",
                "contoh: rapikan trim semua",
            ));
        }
        Ok(rules)
    }

    fn parse_clean_typed_target(&mut self, pos: usize) -> Result<CleanRule, CoreError> {
        match (self.lang, self.peek_word()) {
            (CommandLang::En, Some("date")) | (CommandLang::Id, Some("tanggal")) => {
                self.advance();
                Ok(CleanRule::NormalizeDate {
                    column: self.expect_ident()?,
                })
            }
            (CommandLang::En, Some("number" | "numeric"))
            | (CommandLang::Id, Some("angka" | "nominal")) => {
                self.advance();
                Ok(CleanRule::NormalizeNumber {
                    column: self.expect_ident()?,
                })
            }
            _ => Err(CoreError::parse(
                self.lang,
                pos,
                "expected 'date <column>' or 'number <column>'",
                "diharapkan 'tanggal <kolom>' atau 'angka <kolom>'",
                "example: clean normalize date join_date",
                "contoh: rapikan tanggal tgl_masuk",
            )),
        }
    }

    fn parse_summarize(&mut self) -> Result<(Vec<AggSpec>, Vec<GroupKey>), CoreError> {
        let mut aggs = Vec::new();
        loop {
            let pos = self.current_pos();
            let Some(kw) = self.peek_word() else {
                break;
            };
            let func = match (self.lang, kw) {
                (CommandLang::En, "sum" | "total") | (CommandLang::Id, "total") => AggFunc::Sum,
                (CommandLang::En, "avg") | (CommandLang::Id, "rata-rata" | "avg") => AggFunc::Avg,
                (CommandLang::En, "count") | (CommandLang::Id, "jumlah" | "cacah") => {
                    AggFunc::Count
                }
                (_, "min") => AggFunc::Min,
                (CommandLang::En, "max") | (CommandLang::Id, "maks" | "max") => AggFunc::Max,
                _ => {
                    return Err(CoreError::parse(
                        self.lang,
                        pos,
                        &format!("expected aggregation function (sum, avg, count, min, max), got '{kw}'"),
                        &format!("diharapkan fungsi ringkasan (total, rata-rata, jumlah, min, maks), bukan '{kw}'"),
                        "example: summarize sum sales, count order_id by region",
                        "contoh: ringkas total penjualan, jumlah transaksi per kota",
                    ));
                }
            };
            self.advance();

            let column = if func == AggFunc::Count
                && (self.peek().is_none()
                    || matches!(self.peek_word(), Some("by" | "per" | "berdasarkan"))
                    || matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Comma))
                    || self.is_at_clause_start())
            {
                None
            } else {
                Some(self.expect_ident()?)
            };
            let alias = match &column {
                Some(col) => format!("{}_{col}", func.as_str()),
                None => "count_rows".to_owned(),
            };
            aggs.push(AggSpec {
                func,
                column,
                alias,
            });

            if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                self.advance();
                if matches!(self.peek_word(), Some("by" | "per" | "berdasarkan"))
                    || self.is_at_clause_start()
                {
                    break;
                }
            } else {
                break;
            }
        }

        if aggs.is_empty() {
            return Err(CoreError::parse(
                self.lang,
                self.current_pos(),
                "expected at least one aggregation in summarize clause",
                "diharapkan minimal satu agregasi pada klausa ringkas",
                "example: summarize sum revenue by region",
                "contoh: ringkas total penjualan per kota",
            ));
        }

        let mut group_by = Vec::new();
        let has_group = match self.lang {
            CommandLang::En => matches!(self.peek_word(), Some("by" | "per")),
            CommandLang::Id => matches!(self.peek_word(), Some("per" | "berdasarkan")),
        };
        if has_group {
            self.advance();
            loop {
                if self.peek().is_none() || self.is_at_clause_start() {
                    break;
                }
                let period_opt = match (self.lang, self.peek_word()) {
                    (CommandLang::En, Some("day")) | (CommandLang::Id, Some("hari")) => {
                        Some(TimePeriod::Day)
                    }
                    (CommandLang::En, Some("month")) | (CommandLang::Id, Some("bulan")) => {
                        Some(TimePeriod::Month)
                    }
                    (CommandLang::En, Some("year")) | (CommandLang::Id, Some("tahun")) => {
                        Some(TimePeriod::Year)
                    }
                    _ => None,
                };
                if let Some(period) = period_opt {
                    if matches!(
                        self.tokens.get(self.cursor + 1).map(|t| &t.kind),
                        Some(TokenKind::LParen)
                    ) {
                        self.advance(); // period kw
                        self.advance(); // (
                        let col = self.expect_ident()?;
                        if !matches!(self.peek().map(|t| &t.kind), Some(TokenKind::RParen)) {
                            return Err(CoreError::parse(
                                self.lang,
                                self.current_pos(),
                                "expected ')' after grouped date column",
                                "diharapkan ')' setelah nama kolom tanggal",
                                "example: by month(order_date)",
                                "contoh: per bulan(tanggal)",
                            ));
                        }
                        self.advance();
                        let alias = format!("{}_{col}", period.as_str());
                        group_by.push(GroupKey {
                            column: col,
                            period: Some(period),
                            alias,
                        });
                    } else {
                        let col = self.expect_ident()?;
                        group_by.push(GroupKey {
                            alias: col.clone(),
                            column: col,
                            period: None,
                        });
                    }
                } else {
                    let col = self.expect_ident()?;
                    group_by.push(GroupKey {
                        alias: col.clone(),
                        column: col,
                        period: None,
                    });
                }

                if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                    self.advance();
                    if self.is_at_clause_start() {
                        break;
                    }
                } else {
                    break;
                }
            }
        }

        Ok((aggs, group_by))
    }

    fn parse_split_spec(&mut self) -> Result<SplitSpec, CoreError> {
        let by_ok = match self.lang {
            CommandLang::En => matches!(self.peek_word(), Some("by" | "per")),
            CommandLang::Id => matches!(self.peek_word(), Some("per" | "berdasarkan" | "menurut")),
        };
        if !by_ok {
            return Err(CoreError::parse(
                self.lang,
                self.current_pos(),
                "expected 'by' after 'split'",
                "diharapkan 'per' atau 'berdasarkan' setelah 'pisah'",
                "example: split by city or split by 50000 rows",
                "contoh: pisah per kota atau pisah per 50000 baris",
            ));
        }
        self.advance();

        // Case 1: fixed N rows (`split by 50000 rows` / `pisah per 50000 baris`)
        if let Some(TokenKind::Number(n_str)) = self.peek().map(|t| &t.kind) {
            let n_val = n_str.parse::<usize>().map_err(|_| {
                CoreError::parse(
                    self.lang,
                    self.current_pos(),
                    "expected a positive integer row count for chunk split",
                    "diharapkan angka baris bulat positif untuk pemisahan per baris",
                    "example: split by 50000 rows",
                    "contoh: pisah per 50000 baris",
                )
            })?;
            if n_val == 0 {
                return Err(CoreError::parse(
                    self.lang,
                    self.current_pos(),
                    "split row chunk size must be greater than zero",
                    "jumlah baris per pecahan harus lebih dari nol",
                    "use e.g. split by 50000 rows",
                    "gunakan mis. pisah per 50000 baris",
                ));
            }
            self.advance();
            if matches!(self.peek_word(), Some("rows" | "row" | "baris")) {
                self.advance();
            }
            return Ok(SplitSpec {
                mode: SplitMode::ChunkRows { rows: n_val },
            });
        }

        // Case 2: year range (`split by year [column] order_date [from 2021 to 2024]`)
        let year_kw = match self.lang {
            CommandLang::En => "year",
            CommandLang::Id => "tahun",
        };
        if self.peek_word() == Some(year_kw) {
            self.advance();
            if matches!(self.peek_word(), Some("column" | "col" | "kolom")) {
                self.advance();
            }
            let column = self.expect_ident()?;
            let mut start = None;
            let mut end = None;
            let has_range = match self.lang {
                CommandLang::En => self.peek_word() == Some("from"),
                CommandLang::Id => self.peek_word() == Some("dari"),
            };
            if has_range {
                self.advance();
                if let Some((y1, y2)) = self.try_consume_dotdot_years() {
                    start = Some(y1);
                    end = Some(y2);
                } else {
                    let y1 = self.expect_i32()?;
                    start = Some(y1);
                    let to_kw = match self.lang {
                        CommandLang::En => matches!(self.peek_word(), Some("to" | "until" | "and")),
                        CommandLang::Id => matches!(self.peek_word(), Some("sampai" | "dan")),
                    };
                    if to_kw {
                        self.advance();
                        end = Some(self.expect_i32()?);
                    }
                }
            }
            return Ok(SplitSpec {
                mode: SplitMode::YearRange { column, start, end },
            });
        }

        // Case 3: split by categorical column value (`split by city`)
        let column = self.expect_ident()?;
        Ok(SplitSpec {
            mode: SplitMode::Column { column },
        })
    }

    fn parse_output_spec(&mut self, is_folder: bool) -> Result<OutputSpec, CoreError> {
        let raw_path = self.expect_path()?;
        let path = if is_folder {
            raw_path.trim_end_matches(['/', '\\']).to_owned()
        } else {
            raw_path
        };
        let format = if is_folder {
            "csv".to_owned()
        } else {
            Path::new(&path)
                .extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| "xlsx".to_owned())
        };
        Ok(OutputSpec {
            path,
            format,
            is_folder,
        })
    }

    fn expect_path(&mut self) -> Result<String, CoreError> {
        let pos = self.current_pos();
        match self.advance().map(|t| &t.kind) {
            Some(TokenKind::StringLit(s)) => Ok(s.clone()),
            Some(TokenKind::Word { raw, .. }) => Ok(raw.clone()),
            _ => Err(CoreError::parse(
                self.lang,
                pos,
                "expected a file or folder path",
                "diharapkan nama atau path file/folder",
                "provide a path like employees.xlsx or branches/",
                "berikan path seperti pegawai.xlsx atau cabang/",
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
                "contoh: ubah nama nik jadi no_ktp",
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
                _ => Ok(CompareOp::Eq(lit)),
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
