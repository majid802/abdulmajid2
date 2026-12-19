//! ctxpack — pack a project folder into compact, AI-agent-ready context.
//!
//! The problem: when you ask an AI coding agent for help, it either sees
//! too little of your project (and guesses) or too much (whole folders,
//! build artefacts, `node_modules`, lock files) and wastes tokens and
//! attention on noise.
//!
//! ctxpack walks a project folder once, ignores the noise, and produces
//! a small, structured summary an agent (or a human) can read first:
//! what files exist, which ones matter most, how big the project is in
//! estimated tokens, where the TODOs are, and what the main symbols are.
//!
//! Everything here uses only the Rust standard library, so the tool
//! builds fast and cross-compiles cleanly to a statically linked
//! Linux binary for x86_64 and aarch64.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Output format chosen on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Markdown,
    Json,
}

/// Everything the user can configure from the command line.
#[derive(Debug, Clone)]
pub struct Config {
    /// Folder to scan.
    pub root: PathBuf,
    pub format: OutputFormat,
    /// Keep at most this many files (the most important ones win).
    pub max_files: usize,
    /// Do not descend deeper than this many folder levels.
    pub max_depth: usize,
    /// Optional token budget the agent should stay within.
    pub budget_tokens: Option<usize>,
    /// Also scan hidden files/folders (`.git` is always ignored).
    pub include_hidden: bool,
    /// Write the report to this file instead of stdout.
    pub output: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            root: PathBuf::from("."),
            format: OutputFormat::Markdown,
            max_files: 200,
            max_depth: 8,
            budget_tokens: None,
            include_hidden: false,
            output: None,
        }
    }
}

/// Result of parsing the command line.
#[derive(Debug)]
pub enum ParseResult {
    Run(Config),
    Help,
    Version,
}

pub const HELP: &str = "\
ctxpack — pack a project folder into compact, AI-agent-ready context

USAGE:
    ctxpack [PATH] [OPTIONS]

ARGS:
    PATH                  Folder to scan (default: current folder)

OPTIONS:
    --format <FORMAT>     Output format: markdown (default) or json
    --max-files <N>       Keep at most N files, most important first (default: 200)
    --max-depth <N>       Maximum folder depth to scan (default: 8)
    --budget <TOKENS>     Show which key files fit in this token budget
    --include-hidden      Also scan hidden files and folders (.git stays ignored)
    --output <FILE>       Write the report to FILE instead of stdout
    -h, --help            Print this help
    -V, --version         Print version

EXAMPLES:
    ctxpack .
    ctxpack ./my-project --budget 8000
    ctxpack . --format json --output context.json
    ctxpack . --output CONTEXT.md
";

/// Parse command-line arguments (without the program name).
///
/// Hand-written parsing keeps the tool dependency-free and makes every
/// error message explain exactly what was wrong.
pub fn parse_args(args: &[String]) -> Result<ParseResult, String> {
    let mut config = Config::default();
    let mut path_seen = false;
    let mut i = 0;

    while i < args.len() {
        let arg = &args[i];
        match arg.as_str() {
            "-h" | "--help" => return Ok(ParseResult::Help),
            "-V" | "--version" => return Ok(ParseResult::Version),
            "--include-hidden" => config.include_hidden = true,
            "--format" => {
                let value = next_value(args, &mut i, "--format")?;
                config.format = match value.as_str() {
                    "markdown" | "md" => OutputFormat::Markdown,
                    "json" => OutputFormat::Json,
                    other => {
                        return Err(format!(
                            "unknown format '{other}' (expected 'markdown' or 'json')"
                        ))
                    }
                };
            }
            "--max-files" => {
                config.max_files =
                    parse_positive(&next_value(args, &mut i, "--max-files")?, "--max-files")?;
            }
            "--max-depth" => {
                config.max_depth =
                    parse_positive(&next_value(args, &mut i, "--max-depth")?, "--max-depth")?;
            }
            "--budget" => {
                config.budget_tokens = Some(parse_positive(
                    &next_value(args, &mut i, "--budget")?,
                    "--budget",
                )?);
            }
            "--output" => {
                config.output = Some(PathBuf::from(next_value(args, &mut i, "--output")?));
            }
            _ if arg.starts_with('-') => {
                return Err(format!("unknown option '{arg}'\n\n{HELP}"));
            }
            _ => {
                if path_seen {
                    return Err(format!("unexpected extra argument '{arg}'"));
                }
                config.root = PathBuf::from(arg);
                path_seen = true;
            }
        }
        i += 1;
    }

    Ok(ParseResult::Run(config))
}

fn next_value(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| format!("option '{flag}' needs a value"))
}

fn parse_positive(value: &str, flag: &str) -> Result<usize, String> {
    match value.parse::<usize>() {
        Ok(n) if n > 0 => Ok(n),
        _ => Err(format!(
            "option '{flag}' needs a positive number, got '{value}'"
        )),
    }
}

/// One scanned file and everything an agent needs to know about it
/// without opening it.
#[derive(Debug, Clone)]
pub struct FileEntry {
    /// Path relative to the scanned root, using `/` separators.
    pub relative_path: String,
    pub language: String,
    pub bytes: u64,
    pub lines: usize,
    pub estimated_tokens: usize,
    /// Higher means "read this first". See `importance_score`.
    pub importance: i32,
    /// Markdown headings found in the file (first few).
    pub headings: Vec<String>,
    /// Function / type / class names found in the file (first few).
    pub symbols: Vec<String>,
    /// Lines containing TODO / FIXME / HACK.
    pub todos: Vec<String>,
}

/// The result of scanning a whole project folder.
#[derive(Debug, Clone)]
pub struct ScanReport {
    pub root_name: String,
    pub files: Vec<FileEntry>,
    pub skipped_files: usize,
    pub skipped_dirs: usize,
}

impl ScanReport {
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }

    pub fn total_lines(&self) -> usize {
        self.files.iter().map(|f| f.lines).sum()
    }

    pub fn total_tokens(&self) -> usize {
        self.files.iter().map(|f| f.estimated_tokens).sum()
    }

    /// File count per language, most common first.
    pub fn language_counts(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for file in &self.files {
            *counts.entry(file.language.clone()).or_insert(0) += 1;
        }
        let mut pairs: Vec<(String, usize)> = counts.into_iter().collect();
        pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        pairs
    }

    /// Files sorted by importance (most important first).
    pub fn key_files(&self) -> Vec<&FileEntry> {
        let mut files: Vec<&FileEntry> = self.files.iter().collect();
        files.sort_by(|a, b| {
            b.importance
                .cmp(&a.importance)
                .then_with(|| a.relative_path.cmp(&b.relative_path))
        });
        files
    }

    /// Greedily pick the most important files that fit in a token budget.
    /// This answers the agent's real question: "with N tokens, what
    /// should I actually read?"
    pub fn files_within_budget(&self, budget: usize) -> Vec<&FileEntry> {
        let mut chosen = Vec::new();
        let mut used = 0usize;
        for file in self.key_files() {
            if used + file.estimated_tokens <= budget {
                used += file.estimated_tokens;
                chosen.push(file);
            }
        }
        chosen
    }
}

/// Folders that are never useful context: version control internals,
/// build output and downloaded dependencies.
const IGNORED_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "__pycache__",
    ".venv",
    "venv",
    "dist",
    "build",
    "out",
    ".next",
    ".nuxt",
    "vendor",
    ".idea",
    ".gradle",
    ".terraform",
];

/// Extensions of binary files an agent cannot read as text anyway.
const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "ico", "bmp", "mp3", "mp4", "mov", "avi", "wav", "zip",
    "tar", "gz", "xz", "7z", "rar", "pdf", "exe", "dll", "so", "dylib", "o", "a", "class", "jar",
    "wasm", "bin", "dat", "db", "sqlite",
];

/// Files larger than this are counted as skipped instead of read.
const MAX_FILE_BYTES: u64 = 1_000_000;

pub fn is_ignored_dir(name: &str) -> bool {
    IGNORED_DIRS.contains(&name)
}

pub fn is_binary_extension(extension: &str) -> bool {
    BINARY_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
}

/// Rough token estimate used by most LLM tokenisers for English/code:
/// about 4 characters per token. It is an estimate, not an exact count,
/// and the report says so.
pub fn estimate_tokens(text: &str) -> usize {
    (text.chars().count() + 3) / 4
}

/// Guess a file's language/kind from its name and extension.
pub fn classify(path: &Path) -> String {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    match file_name.as_str() {
        "cargo.toml" | "cargo.lock" => return "Rust (Cargo)".to_string(),
        "package.json" | "package-lock.json" => return "Node.js".to_string(),
        "dockerfile" => return "Docker".to_string(),
        "makefile" => return "Make".to_string(),
        "readme.md" | "readme" => return "Documentation".to_string(),
        ".gitignore" => return "Git".to_string(),
        _ => {}
    }

    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let language = match extension.as_str() {
        "rs" => "Rust",
        "py" => "Python",
        "js" | "mjs" | "cjs" => "JavaScript",
        "ts" | "tsx" => "TypeScript",
        "html" | "htm" => "HTML",
        "css" => "CSS",
        "md" => "Markdown",
        "toml" => "TOML",
        "json" => "JSON",
        "yaml" | "yml" => "YAML",
        "sh" | "bash" => "Shell",
        "c" | "h" => "C",
        "cpp" | "cc" | "cxx" | "hpp" => "C++",
        "java" => "Java",
        "go" => "Go",
        "rb" => "Ruby",
        "php" => "PHP",
        "txt" => "Text",
        "" => "Other",
        _ => "Other",
    };
    language.to_string()
}

/// Score how important a file probably is for understanding a project.
/// Entry points, manifests and documentation score high; tests and
/// deeply nested files score lower.
pub fn importance_score(relative_path: &str) -> i32 {
    let lower = relative_path.to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    let depth = lower.matches('/').count() as i32;

    let mut score = 50 - depth * 5;

    match file_name {
        "readme.md" | "readme" => score += 60,
        "cargo.toml" | "package.json" | "pyproject.toml" | "go.mod" => score += 55,
        "main.rs" | "lib.rs" | "main.py" | "main.js" | "main.ts" | "index.js" | "index.ts"
        | "app.py" | "main.go" | "main.c" | "main.cpp" => score += 50,
        "dockerfile" | "makefile" => score += 25,
        _ => {}
    }

    if lower.starts_with("src/") {
        score += 20;
    }
    if lower.starts_with("docs/") {
        score += 10;
    }
    if lower.contains("test") || lower.contains("spec") {
        score -= 15;
    }
    if file_name.ends_with(".lock") || file_name == "package-lock.json" {
        score -= 40;
    }

    score
}

/// True for Markdown heading lines such as `# Title` or `### Details`.
fn is_markdown_heading(line: &str) -> bool {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    (1..=6).contains(&hashes) && line[hashes..].starts_with(' ')
}

/// Extract a small amount of structure from a text file: Markdown
/// headings, simple symbol names, and TODO-style markers.
fn analyse_text(text: &str, entry: &mut FileEntry) {
    entry.lines = text.lines().count();
    entry.estimated_tokens = estimate_tokens(text);

    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();

        // Markdown headings look like "# Title" — requiring the space
        // stops Rust attributes such as "#[derive(Debug)]" matching.
        if entry.headings.len() < 8 && is_markdown_heading(trimmed) {
            let heading = trimmed.trim_start_matches('#').trim();
            if !heading.is_empty() {
                entry.headings.push(heading.to_string());
            }
        }

        if entry.todos.len() < 10
            && (trimmed.contains("TODO") || trimmed.contains("FIXME") || trimmed.contains("HACK"))
        {
            let short: String = trimmed.chars().take(120).collect();
            entry.todos.push(format!("line {}: {}", index + 1, short));
        }

        if entry.symbols.len() < 12 {
            if let Some(symbol) = extract_symbol(trimmed) {
                entry.symbols.push(symbol);
            }
        }
    }
}

/// Recognise common declaration lines across languages without needing
/// a full parser: `fn name`, `struct Name`, `def name`, `class Name`, …
fn extract_symbol(line: &str) -> Option<String> {
    const KEYWORDS: &[&str] = &[
        "pub fn ",
        "fn ",
        "pub struct ",
        "struct ",
        "pub enum ",
        "enum ",
        "pub trait ",
        "trait ",
        "def ",
        "class ",
        "function ",
        "pub async fn ",
        "async fn ",
    ];

    for keyword in KEYWORDS {
        if let Some(rest) = line.strip_prefix(keyword) {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                let kind = keyword.trim().trim_start_matches("pub ").trim();
                return Some(format!("{kind} {name}"));
            }
        }
    }
    None
}

/// Scan a project folder according to `config`.
pub fn scan(config: &Config) -> io::Result<ScanReport> {
    let root = &config.root;
    if !root.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("path '{}' does not exist", root.display()),
        ));
    }
    if !root.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("path '{}' is not a folder", root.display()),
        ));
    }

    let root_name = root
        .canonicalize()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_else(|| root.display().to_string());

    let mut report = ScanReport {
        root_name,
        files: Vec::new(),
        skipped_files: 0,
        skipped_dirs: 0,
    };

    walk(root, root, 0, config, &mut report)?;

    // If there are more files than the limit, keep the most important
    // ones — that is the whole point of a context pack.
    if report.files.len() > config.max_files {
        report.files.sort_by(|a, b| {
            b.importance
                .cmp(&a.importance)
                .then_with(|| a.relative_path.cmp(&b.relative_path))
        });
        let removed = report.files.len() - config.max_files;
        report.files.truncate(config.max_files);
        report.skipped_files += removed;
    }

    report
        .files
        .sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

    Ok(report)
}

fn walk(
    dir: &Path,
    root: &Path,
    depth: usize,
    config: &Config,
    report: &mut ScanReport,
) -> io::Result<()> {
    if depth > config.max_depth {
        report.skipped_dirs += 1;
        return Ok(());
    }

    // Sort entries so the output is deterministic on every machine.
    let mut entries: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(dir)? {
        entries.push(entry?.path());
    }
    entries.sort();

    for path in entries {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();

        // Never follow symlinks: they can create cycles.
        let metadata = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => {
                report.skipped_files += 1;
                continue;
            }
        };
        if metadata.file_type().is_symlink() {
            report.skipped_files += 1;
            continue;
        }

        if metadata.is_dir() {
            if is_ignored_dir(&name) || (!config.include_hidden && name.starts_with('.')) {
                report.skipped_dirs += 1;
                continue;
            }
            walk(&path, root, depth + 1, config, report)?;
            continue;
        }

        if !config.include_hidden && name.starts_with('.') && name != ".gitignore" {
            report.skipped_files += 1;
            continue;
        }

        let extension = path
            .extension()
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_default();
        if is_binary_extension(&extension) || metadata.len() > MAX_FILE_BYTES {
            report.skipped_files += 1;
            continue;
        }

        let relative_path = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        let mut entry = FileEntry {
            importance: importance_score(&relative_path),
            language: classify(&path),
            bytes: metadata.len(),
            lines: 0,
            estimated_tokens: 0,
            headings: Vec::new(),
            symbols: Vec::new(),
            todos: Vec::new(),
            relative_path,
        };

        match fs::read_to_string(&path) {
            Ok(text) => analyse_text(&text, &mut entry),
            Err(_) => {
                // Not valid UTF-8 text: count it and move on.
                report.skipped_files += 1;
                continue;
            }
        }

        report.files.push(entry);
    }

    Ok(())
}

/// Render the report as Markdown — the format most agents read best.
pub fn render_markdown(report: &ScanReport, config: &Config) -> String {
    let mut out = String::new();

    out.push_str(&format!("# Context pack: {}\n\n", report.root_name));
    out.push_str(
        "Generated by ctxpack. Read this first, then open only the key files you need.\n\n",
    );

    out.push_str("## Summary\n\n");
    out.push_str(&format!("- Files included: {}\n", report.files.len()));
    out.push_str(&format!(
        "- Files/folders skipped (build output, binaries, hidden): {} files, {} folders\n",
        report.skipped_files, report.skipped_dirs
    ));
    out.push_str(&format!("- Total lines: {}\n", report.total_lines()));
    out.push_str(&format!(
        "- Estimated size: ~{} tokens (estimate: 4 characters ≈ 1 token)\n",
        report.total_tokens()
    ));

    let languages = report.language_counts();
    if !languages.is_empty() {
        let summary: Vec<String> = languages
            .iter()
            .map(|(lang, count)| format!("{lang} ({count})"))
            .collect();
        out.push_str(&format!("- Languages: {}\n", summary.join(", ")));
    }
    out.push('\n');

    if let Some(budget) = config.budget_tokens {
        let chosen = report.files_within_budget(budget);
        let used: usize = chosen.iter().map(|f| f.estimated_tokens).sum();
        out.push_str(&format!("## Token budget: {budget}\n\n"));
        out.push_str(&format!(
            "These {} key files fit in the budget (~{used} tokens). Read them first:\n\n",
            chosen.len()
        ));
        for file in chosen {
            out.push_str(&format!(
                "- `{}` (~{} tokens)\n",
                file.relative_path, file.estimated_tokens
            ));
        }
        out.push('\n');
    }

    out.push_str("## Key files (read these first)\n\n");
    for file in report.key_files().into_iter().take(15) {
        out.push_str(&format!(
            "- `{}` — {}, {} lines, ~{} tokens\n",
            file.relative_path, file.language, file.lines, file.estimated_tokens
        ));
        if !file.headings.is_empty() {
            out.push_str(&format!("  - Headings: {}\n", file.headings.join(" · ")));
        }
        if !file.symbols.is_empty() {
            out.push_str(&format!("  - Symbols: {}\n", file.symbols.join(", ")));
        }
    }
    out.push('\n');

    out.push_str("## All included files\n\n");
    for file in &report.files {
        let depth = file.relative_path.matches('/').count();
        out.push_str(&format!(
            "{}- `{}` ({}, {} lines)\n",
            "  ".repeat(depth),
            file.relative_path,
            file.language,
            file.lines
        ));
    }
    out.push('\n');

    let todos: Vec<(&FileEntry, &String)> = report
        .files
        .iter()
        .flat_map(|f| f.todos.iter().map(move |t| (f, t)))
        .collect();
    if !todos.is_empty() {
        out.push_str("## Open TODOs\n\n");
        for (file, todo) in todos.into_iter().take(30) {
            out.push_str(&format!("- `{}` — {}\n", file.relative_path, todo));
        }
        out.push('\n');
    }

    out.push_str("## Suggested agent prompt\n\n");
    out.push_str(
        "> Use the context pack above. Start with the key files, respect the token \
         budget, and ask before reading large or skipped files.\n",
    );

    out
}

/// Escape a string for JSON output.
pub fn json_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn json_string_list(items: &[String]) -> String {
    let inner: Vec<String> = items
        .iter()
        .map(|item| format!("\"{}\"", json_escape(item)))
        .collect();
    format!("[{}]", inner.join(", "))
}

/// Render the report as JSON for scripts and other tools.
pub fn render_json(report: &ScanReport, config: &Config) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!(
        "  \"project\": \"{}\",\n",
        json_escape(&report.root_name)
    ));
    out.push_str(&format!("  \"files_included\": {},\n", report.files.len()));
    out.push_str(&format!("  \"skipped_files\": {},\n", report.skipped_files));
    out.push_str(&format!("  \"skipped_dirs\": {},\n", report.skipped_dirs));
    out.push_str(&format!("  \"total_lines\": {},\n", report.total_lines()));
    out.push_str(&format!(
        "  \"estimated_tokens\": {},\n",
        report.total_tokens()
    ));
    match config.budget_tokens {
        Some(budget) => {
            out.push_str(&format!("  \"budget_tokens\": {budget},\n"));
            out.push_str(&format!(
                "  \"fits_budget\": {},\n",
                report.total_tokens() <= budget
            ));
        }
        None => out.push_str("  \"budget_tokens\": null,\n"),
    }

    out.push_str("  \"files\": [\n");
    for (index, file) in report.files.iter().enumerate() {
        let comma = if index + 1 < report.files.len() {
            ","
        } else {
            ""
        };
        out.push_str("    {\n");
        out.push_str(&format!(
            "      \"path\": \"{}\",\n",
            json_escape(&file.relative_path)
        ));
        out.push_str(&format!(
            "      \"language\": \"{}\",\n",
            json_escape(&file.language)
        ));
        out.push_str(&format!("      \"bytes\": {},\n", file.bytes));
        out.push_str(&format!("      \"lines\": {},\n", file.lines));
        out.push_str(&format!(
            "      \"estimated_tokens\": {},\n",
            file.estimated_tokens
        ));
        out.push_str(&format!("      \"importance\": {},\n", file.importance));
        out.push_str(&format!(
            "      \"headings\": {},\n",
            json_string_list(&file.headings)
        ));
        out.push_str(&format!(
            "      \"symbols\": {},\n",
            json_string_list(&file.symbols)
        ));
        out.push_str(&format!(
            "      \"todos\": {}\n",
            json_string_list(&file.todos)
        ));
        out.push_str(&format!("    }}{comma}\n"));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_estimate_rounds_up() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
    }

    #[test]
    fn ignored_dirs_are_recognised() {
        assert!(is_ignored_dir("target"));
        assert!(is_ignored_dir("node_modules"));
        assert!(!is_ignored_dir("src"));
    }

    #[test]
    fn binary_extensions_are_recognised() {
        assert!(is_binary_extension("PNG"));
        assert!(is_binary_extension("zip"));
        assert!(!is_binary_extension("rs"));
    }

    #[test]
    fn classify_uses_name_and_extension() {
        assert_eq!(classify(Path::new("src/main.rs")), "Rust");
        assert_eq!(classify(Path::new("Cargo.toml")), "Rust (Cargo)");
        assert_eq!(classify(Path::new("README.md")), "Documentation");
        assert_eq!(classify(Path::new("index.html")), "HTML");
    }

    #[test]
    fn entry_points_score_higher_than_tests() {
        assert!(importance_score("src/main.rs") > importance_score("tests/main_test.rs"));
        assert!(importance_score("README.md") > importance_score("notes/random.txt"));
    }

    #[test]
    fn symbols_are_extracted() {
        assert_eq!(
            extract_symbol("pub fn scan() {").as_deref(),
            Some("fn scan")
        );
        assert_eq!(
            extract_symbol("pub struct Config {").as_deref(),
            Some("struct Config")
        );
        assert_eq!(extract_symbol("let x = 1;"), None);
    }

    #[test]
    fn markdown_headings_need_a_space() {
        assert!(is_markdown_heading("# Title"));
        assert!(is_markdown_heading("### Details"));
        assert!(!is_markdown_heading("#[derive(Debug)]"));
        assert!(!is_markdown_heading("#hashtag"));
    }

    #[test]
    fn json_escaping_works() {
        assert_eq!(json_escape("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }

    #[test]
    fn argument_parsing_works() {
        let args: Vec<String> = ["./demo", "--format", "json", "--budget", "8000"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        match parse_args(&args).unwrap() {
            ParseResult::Run(config) => {
                assert_eq!(config.root, PathBuf::from("./demo"));
                assert_eq!(config.format, OutputFormat::Json);
                assert_eq!(config.budget_tokens, Some(8000));
            }
            _ => panic!("expected Run"),
        }
    }

    #[test]
    fn argument_parsing_rejects_bad_input() {
        let bad_format: Vec<String> = ["--format", "yaml"].iter().map(|s| s.to_string()).collect();
        assert!(parse_args(&bad_format).is_err());

        let bad_number: Vec<String> = ["--budget", "zero"].iter().map(|s| s.to_string()).collect();
        assert!(parse_args(&bad_number).is_err());

        let unknown: Vec<String> = ["--nope"].iter().map(|s| s.to_string()).collect();
        assert!(parse_args(&unknown).is_err());
    }

    #[test]
    fn scan_and_render_a_small_project() {
        let dir = std::env::temp_dir().join(format!("ctxpack-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("target")).unwrap();
        fs::write(dir.join("README.md"), "# Demo\n\nHello.\n").unwrap();
        fs::write(
            dir.join("src/main.rs"),
            "// TODO: improve this\nfn main() {}\n",
        )
        .unwrap();
        fs::write(dir.join("target/junk.txt"), "build output").unwrap();

        let config = Config {
            root: dir.clone(),
            budget_tokens: Some(1000),
            ..Config::default()
        };
        let report = scan(&config).unwrap();

        // target/ must be ignored, README + main.rs included.
        assert_eq!(report.files.len(), 2);
        assert!(report.skipped_dirs >= 1);
        assert!(report.total_tokens() > 0);

        let markdown = render_markdown(&report, &config);
        assert!(markdown.contains("Context pack"));
        assert!(markdown.contains("README.md"));
        assert!(markdown.contains("TODO"));

        let json = render_json(&report, &config);
        assert!(json.contains("\"project\""));
        assert!(json.contains("src/main.rs"));

        let _ = fs::remove_dir_all(&dir);
    }
}
