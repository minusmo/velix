use std::path::Path;

use ropey::Rope;
use serde::{Deserialize, Serialize};
use tree_sitter::{
    InputEdit, Language, Node, Parser, Point, Query, QueryCursor, StreamingIterator, Tree,
};

use crate::textobject::TextObjectType;
use crate::transaction::ChangeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LanguageId {
    Rust,
    Python,
    JavaScript,
    Json,
    Go,
    C,
    Toml,
    Java,
    Zig,
    PlainText,
}

impl LanguageId {
    pub fn from_path(path: &Path) -> Self {
        match path.extension().and_then(|e| e.to_str()) {
            Some("rs") => Self::Rust,
            Some("py" | "pyi") => Self::Python,
            Some("js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts") => Self::JavaScript,
            Some("json" | "jsonc") => Self::Json,
            Some("go") => Self::Go,
            Some("c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx") => Self::C,
            Some("toml") => Self::Toml,
            Some("java") => Self::Java,
            Some("zig" | "zon") => Self::Zig,
            _ => Self::PlainText,
        }
    }

    /// Parse a language key used in `config.toml` (e.g. `[lsp.python]`, `[lsp.java]`, `[lsp.zig]`).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "rust" | "rs" => Some(Self::Rust),
            "python" | "py" => Some(Self::Python),
            "javascript" | "js" | "typescript" | "ts" => Some(Self::JavaScript),
            "json" => Some(Self::Json),
            "go" | "golang" => Some(Self::Go),
            "c" | "cpp" | "c++" => Some(Self::C),
            "toml" => Some(Self::Toml),
            "java" => Some(Self::Java),
            "zig" => Some(Self::Zig),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Python => "python",
            Self::JavaScript => "javascript",
            Self::Json => "json",
            Self::Go => "go",
            Self::C => "c",
            Self::Toml => "toml",
            Self::Java => "java",
            Self::Zig => "zig",
            Self::PlainText => "text",
        }
    }

    pub fn lsp_language_id(&self) -> &'static str {
        self.name()
    }

    /// Exact LSP `TextDocumentItem.languageId` for `path` (e.g. `"typescript"`, `"typescriptreact"`,
    /// `"javascriptreact"`, `"cpp"`), so servers like `typescript-language-server` and `clangd`
    /// parse files with the right language mode.
    pub fn lsp_language_id_for_path(&self, path: &Path) -> &'static str {
        match path.extension().and_then(|e| e.to_str()) {
            Some("ts" | "mts" | "cts") => "typescript",
            Some("tsx") => "typescriptreact",
            Some("jsx") => "javascriptreact",
            Some("cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx") => "cpp",
            _ => self.lsp_language_id(),
        }
    }

    fn ts_language_and_query(&self) -> Option<(Language, &'static str)> {
        match self {
            Self::Rust => Some((
                tree_sitter_rust::LANGUAGE.into(),
                tree_sitter_rust::HIGHLIGHTS_QUERY,
            )),
            Self::Python => Some((
                tree_sitter_python::LANGUAGE.into(),
                tree_sitter_python::HIGHLIGHTS_QUERY,
            )),
            Self::JavaScript => Some((
                tree_sitter_javascript::LANGUAGE.into(),
                tree_sitter_javascript::HIGHLIGHT_QUERY,
            )),
            Self::Json => Some((
                tree_sitter_json::LANGUAGE.into(),
                tree_sitter_json::HIGHLIGHTS_QUERY,
            )),
            Self::Go => Some((
                tree_sitter_go::LANGUAGE.into(),
                tree_sitter_go::HIGHLIGHTS_QUERY,
            )),
            Self::C => Some((
                tree_sitter_c::LANGUAGE.into(),
                tree_sitter_c::HIGHLIGHT_QUERY,
            )),
            Self::Toml => Some((
                tree_sitter_toml_ng::LANGUAGE.into(),
                tree_sitter_toml_ng::HIGHLIGHTS_QUERY,
            )),
            Self::Java | Self::Zig | Self::PlainText => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightKind {
    Keyword,
    Function,
    Type,
    String,
    Number,
    Comment,
    Operator,
    Variable,
    Property,
    Constant,
    Punctuation,
    Attribute,
    Namespace,
    Macro,
    Label,
}

impl HighlightKind {
    pub fn from_capture_name(name: &str) -> Option<Self> {
        let base = name.split('.').next().unwrap_or(name);
        match base {
            "keyword" | "conditional" | "repeat" | "include" | "exception" | "storageclass" => {
                Some(Self::Keyword)
            }
            "function" | "method" | "constructor" => Some(Self::Function),
            "type" => Some(Self::Type),
            "string" | "character" | "escape" => Some(Self::String),
            "number" | "float" | "boolean" => Some(Self::Number),
            "comment" => Some(Self::Comment),
            "operator" => Some(Self::Operator),
            "property" | "field" => Some(Self::Property),
            "constant" => Some(Self::Constant),
            "punctuation" => Some(Self::Punctuation),
            "attribute" | "decorator" => Some(Self::Attribute),
            "namespace" | "module" => Some(Self::Namespace),
            "macro" => Some(Self::Macro),
            "label" | "lifetime" => Some(Self::Label),
            "variable" | "parameter" => Some(Self::Variable),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightSpan {
    pub start_byte: usize,
    pub end_byte: usize,
    pub kind: HighlightKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AstObjectKind {
    Function,
    Class,
    Argument,
    Comment,
    Block,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSymbol {
    pub name: String,
    pub kind: &'static str,
    pub line: usize,
    pub start_char: usize,
}

pub struct Syntax {
    language_id: LanguageId,
    parser: Parser,
    query: Query,
    capture_kinds: Vec<Option<HighlightKind>>,
    tree: Option<Tree>,
}

impl std::fmt::Debug for Syntax {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Syntax")
            .field("language_id", &self.language_id)
            .field("has_tree", &self.tree.is_some())
            .finish()
    }
}

impl Syntax {
    pub fn new(language_id: LanguageId, text: &Rope) -> Option<Self> {
        let (ts_lang, query_src) = language_id.ts_language_and_query()?;
        let mut parser = Parser::new();
        parser.set_language(&ts_lang).ok()?;
        let query = Query::new(&ts_lang, query_src).ok()?;
        let capture_kinds = query
            .capture_names()
            .iter()
            .map(|n| HighlightKind::from_capture_name(n))
            .collect();

        let mut syntax = Self {
            language_id,
            parser,
            query,
            capture_kinds,
            tree: None,
        };
        syntax.reparse_full(text);
        Some(syntax)
    }

    pub fn language_id(&self) -> LanguageId {
        self.language_id
    }

    pub fn reparse_full(&mut self, text: &Rope) {
        let src = text.to_string();
        self.tree = self.parser.parse(&src, None);
    }

    /// Incrementally update the Tree-sitter CST after applying `changes` from `old_text` to `new_text`.
    pub fn update(&mut self, old_text: &Rope, new_text: &Rope, changes: &ChangeSet) {
        if changes.is_empty() {
            return;
        }
        if let Some(tree) = self.tree.as_mut() {
            // Apply sequential edits in reverse order so earlier byte offsets remain valid in `old_text`!
            let spans = changes.change_spans();
            for span in spans.into_iter().rev() {
                let start_byte = old_text.char_to_byte(span.from_char.min(old_text.len_chars()));
                let old_end_byte = old_text.char_to_byte(span.to_char.min(old_text.len_chars()));
                let new_end_byte = start_byte + span.inserted.len();

                let start_position = byte_to_point(old_text, start_byte);
                let old_end_position = byte_to_point(old_text, old_end_byte);
                let new_end_position = advance_point(start_position, &span.inserted);

                tree.edit(&InputEdit {
                    start_byte,
                    old_end_byte,
                    new_end_byte,
                    start_position,
                    old_end_position,
                    new_end_position,
                });
            }
        }
        let src = new_text.to_string();
        self.tree = self.parser.parse(&src, self.tree.as_ref());
    }

    /// Query syntax highlights strictly within `start_byte..end_byte` (viewport fast-path).
    pub fn highlight_range(
        &self,
        text: &Rope,
        start_byte: usize,
        end_byte: usize,
    ) -> Vec<HighlightSpan> {
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        if start_byte >= end_byte {
            return Vec::new();
        }
        let src = text.to_string();
        let bytes = src.as_bytes();
        let mut cursor = QueryCursor::new();
        cursor.set_byte_range(start_byte..end_byte.min(bytes.len()));

        let mut spans = Vec::new();
        let mut captures = cursor.captures(&self.query, tree.root_node(), bytes);
        while let Some((m, capture_idx)) = captures.next() {
            let cap = m.captures[*capture_idx];
            if let Some(kind) = self.capture_kinds.get(cap.index as usize).copied().flatten() {
                let node = cap.node;
                let s = node.start_byte().max(start_byte);
                let e = node.end_byte().min(end_byte);
                if s < e {
                    spans.push(HighlightSpan {
                        start_byte: s,
                        end_byte: e,
                        kind,
                    });
                }
            }
        }
        spans
    }

    /// Resolve a Tree-sitter AST text object (`if`/`af`, `ic`/`ac`, `ia`/`aa`, `im`/`am`, `ib`/`ab`).
    pub fn text_object(
        &self,
        text: &Rope,
        char_pos: usize,
        kind: AstObjectKind,
        obj_type: TextObjectType,
    ) -> Option<(usize, usize)> {
        let tree = self.tree.as_ref()?;
        let byte_pos = text.char_to_byte(char_pos.min(text.len_chars()));
        let mut node = tree
            .root_node()
            .descendant_for_byte_range(byte_pos, byte_pos)?;

        loop {
            if is_ast_kind(node.kind(), kind) {
                let (s_byte, e_byte) = match obj_type {
                    TextObjectType::Around => (node.start_byte(), node.end_byte()),
                    TextObjectType::Inside => inner_node_range(node, kind),
                };
                let s_char = text.byte_to_char(s_byte.min(text.len_bytes()));
                let e_char = text.byte_to_char(e_byte.min(text.len_bytes()));
                return Some((s_char, e_char));
            }
            node = node.parent()?;
        }
    }

    /// Expand a selection to the smallest enclosing AST node strictly larger than `(from_char, to_char)`.
    /// Mirrors Helix's `<A-o>` (`expand_selection`).
    pub fn expand_selection(
        &self,
        text: &Rope,
        from_char: usize,
        to_char: usize,
    ) -> Option<(usize, usize)> {
        let tree = self.tree.as_ref()?;
        let from_b = text.char_to_byte(from_char.min(text.len_chars()));
        let to_b = text.char_to_byte(to_char.min(text.len_chars()));
        let mut node = tree
            .root_node()
            .descendant_for_byte_range(from_b, to_b.max(from_b))?;

        while node.start_byte() >= from_b && node.end_byte() <= to_b {
            node = node.parent()?;
        }
        Some((
            text.byte_to_char(node.start_byte().min(text.len_bytes())),
            text.byte_to_char(node.end_byte().min(text.len_bytes())),
        ))
    }

    /// Shrink a selection to the first named child node inside `(from_char, to_char)`.
    /// Mirrors Helix's `<A-i>` (`shrink_selection`).
    pub fn shrink_selection(
        &self,
        text: &Rope,
        from_char: usize,
        to_char: usize,
    ) -> Option<(usize, usize)> {
        let tree = self.tree.as_ref()?;
        let from_b = text.char_to_byte(from_char.min(text.len_chars()));
        let to_b = text.char_to_byte(to_char.min(text.len_chars()));
        let node = tree
            .root_node()
            .descendant_for_byte_range(from_b, to_b.max(from_b))?;

        for i in 0..node.named_child_count() {
            if let Some(child) = node.named_child(i) {
                if child.start_byte() > from_b || child.end_byte() < to_b {
                    return Some((
                        text.byte_to_char(child.start_byte().min(text.len_bytes())),
                        text.byte_to_char(child.end_byte().min(text.len_bytes())),
                    ));
                }
            }
        }
        None
    }

    /// Find the next or previous AST node of `kind` (`]f`/`[f`, `]c`/`[c`).
    pub fn jump_ast_object(
        &self,
        text: &Rope,
        char_pos: usize,
        kind: AstObjectKind,
        forward: bool,
    ) -> Option<usize> {
        let tree = self.tree.as_ref()?;
        let byte_pos = text.char_to_byte(char_pos.min(text.len_chars()));
        let mut positions = Vec::new();
        collect_ast_starts(tree.root_node(), kind, &mut positions);
        positions.sort_unstable();
        positions.dedup();

        if forward {
            positions
                .into_iter()
                .find(|&b| b > byte_pos)
                .map(|b| text.byte_to_char(b.min(text.len_bytes())))
        } else {
            positions
                .into_iter()
                .rev()
                .find(|&b| b < byte_pos)
                .map(|b| text.byte_to_char(b.min(text.len_bytes())))
        }
    }

    /// Extract top-level / nested structural symbols from the CST (for `<Space>s` symbol picker).
    pub fn document_symbols(&self, text: &Rope) -> Vec<DocumentSymbol> {
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let src = text.to_string();
        let mut out = Vec::new();
        collect_symbols(tree.root_node(), text, src.as_bytes(), &mut out);
        out
    }
}

fn is_ast_kind(node_kind: &str, kind: AstObjectKind) -> bool {
    match kind {
        AstObjectKind::Function => matches!(
            node_kind,
            "function_item"
                | "function_definition"
                | "function_declaration"
                | "method_declaration"
                | "method_definition"
                | "arrow_function"
                | "closure_expression"
                | "func_literal"
        ),
        AstObjectKind::Class => matches!(
            node_kind,
            "struct_item"
                | "enum_item"
                | "trait_item"
                | "impl_item"
                | "class_definition"
                | "class_declaration"
                | "type_spec"
                | "struct_specifier"
        ),
        AstObjectKind::Argument => matches!(
            node_kind,
            "parameter"
                | "self_parameter"
                | "typed_parameter"
                | "default_parameter"
                | "parameter_declaration"
                | "formal_parameter"
                | "identifier" // only fallback? no, skip generic identifier below
        ) && node_kind != "identifier",
        AstObjectKind::Comment => matches!(
            node_kind,
            "line_comment" | "block_comment" | "comment"
        ),
        AstObjectKind::Block => matches!(
            node_kind,
            "block" | "compound_statement" | "statement_block" | "declaration_list"
        ),
    }
}

fn inner_node_range(node: Node, kind: AstObjectKind) -> (usize, usize) {
    if matches!(kind, AstObjectKind::Function | AstObjectKind::Class) {
        if let Some(body) = node.child_by_field_name("body") {
            let s = body.start_byte();
            let e = body.end_byte();
            // Strip surrounding `{` `}` if present
            if e > s + 1 && matches!(body.kind(), "block" | "declaration_list" | "statement_block" | "compound_statement" | "field_declaration_list" | "enum_variant_list") {
                return (s + 1, e - 1);
            }
            return (s, e);
        }
    }
    if kind == AstObjectKind::Block && node.end_byte() > node.start_byte() + 1 {
        return (node.start_byte() + 1, node.end_byte() - 1);
    }
    (node.start_byte(), node.end_byte())
}

fn collect_ast_starts(node: Node, kind: AstObjectKind, out: &mut Vec<usize>) {
    if is_ast_kind(node.kind(), kind) {
        out.push(node.start_byte());
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_ast_starts(child, kind, out);
    }
}

fn collect_symbols(node: Node, text: &Rope, src: &[u8], out: &mut Vec<DocumentSymbol>) {
    let label = match node.kind() {
        "function_item"
        | "function_definition"
        | "function_declaration"
        | "method_declaration"
        | "method_definition" => Some("fn"),
        "struct_item" | "struct_specifier" => Some("struct"),
        "enum_item" => Some("enum"),
        "trait_item" => Some("trait"),
        "impl_item" => Some("impl"),
        "class_definition" | "class_declaration" => Some("class"),
        "type_spec" => Some("type"),
        "const_item" | "static_item" => Some("const"),
        _ => None,
    };

    if let Some(kind_str) = label {
        let name_node = node
            .child_by_field_name("name")
            .or_else(|| node.child_by_field_name("type"))
            .or_else(|| node.child_by_field_name("declarator"));
        let name = name_node
            .and_then(|n| n.utf8_text(src).ok())
            .unwrap_or("<anonymous>")
            .lines()
            .next()
            .unwrap_or("<anonymous>")
            .to_string();
        let start_char = text.byte_to_char(node.start_byte().min(text.len_bytes()));
        let line = text.char_to_line(start_char);
        out.push(DocumentSymbol {
            name,
            kind: kind_str,
            line,
            start_char,
        });
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_symbols(child, text, src, out);
    }
}

fn byte_to_point(rope: &Rope, byte_idx: usize) -> Point {
    let clamped = byte_idx.min(rope.len_bytes());
    let row = rope.byte_to_line(clamped);
    let col = clamped - rope.line_to_byte(row);
    Point { row, column: col }
}

fn advance_point(mut pt: Point, text: &str) -> Point {
    for b in text.bytes() {
        if b == b'\n' {
            pt.row += 1;
            pt.column = 0;
        } else {
            pt.column += 1;
        }
    }
    pt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_highlighting_and_ast_function_object() {
        let code = "fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n";
        let rope = Rope::from_str(code);
        let syntax = Syntax::new(LanguageId::Rust, &rope).expect("rust syntax");

        let spans = syntax.highlight_range(&rope, 0, rope.len_bytes());
        assert!(!spans.is_empty());
        assert!(spans.iter().any(|s| s.kind == HighlightKind::Keyword));
        assert!(spans.iter().any(|s| s.kind == HighlightKind::Function));

        // Inside `a + b` (char index ~36)
        let (a, b) = syntax
            .text_object(&rope, 36, AstObjectKind::Function, TextObjectType::Around)
            .expect("function around");
        assert!(rope.slice(a..b).to_string().starts_with("fn add"));

        let (ia, ib) = syntax
            .text_object(&rope, 36, AstObjectKind::Function, TextObjectType::Inside)
            .expect("function inside");
        assert_eq!(rope.slice(ia..ib).to_string().trim(), "a + b");

        let syms = syntax.document_symbols(&rope);
        assert_eq!(syms.len(), 1);
        assert_eq!(syms[0].name, "add");
    }

    #[test]
    fn language_id_from_path_and_name_handles_java_zig_and_aliases() {
        assert_eq!(LanguageId::from_path(Path::new("Main.java")), LanguageId::Java);
        assert_eq!(LanguageId::from_path(Path::new("src/main.zig")), LanguageId::Zig);
        assert_eq!(LanguageId::from_path(Path::new("build.zig.zon")), LanguageId::Zig);
        assert_eq!(LanguageId::Java.lsp_language_id_for_path(Path::new("Main.java")), "java");
        assert_eq!(LanguageId::Zig.lsp_language_id_for_path(Path::new("main.zig")), "zig");

        assert_eq!(LanguageId::from_name("python"), Some(LanguageId::Python));
        assert_eq!(LanguageId::from_name("Py"), Some(LanguageId::Python));
        assert_eq!(LanguageId::from_name("java"), Some(LanguageId::Java));
        assert_eq!(LanguageId::from_name("zig"), Some(LanguageId::Zig));
        assert_eq!(LanguageId::from_name("typescript"), Some(LanguageId::JavaScript));
        assert_eq!(LanguageId::from_name("cpp"), Some(LanguageId::C));
        assert_eq!(LanguageId::from_name("unknown"), None);
    }
}
