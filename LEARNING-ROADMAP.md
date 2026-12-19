# ctxpack — Learning Roadmap

A step-by-step plan to understand this project and learn enough Rust
to build a tool like ctxpack yourself. Each step says **what to learn**,
**where it appears in ctxpack**, and **a small exercise** to prove you
understood it. Do the steps in order — each one uses the previous one.

Suggested pace: about 1 hour per day. Steps 1–4 in week 1, steps 5–7
in week 2, steps 8–10 in week 3. Slower is fine; skipping is not.

---

## Step 0 — Understand the problem before the code

**Learn:** What a command-line tool (CLI) is. A CLI is a program you run
in a terminal by typing its name plus options, for example:

```bash
ctxpack ./my-project --budget 8000
```

`ctxpack` is the program, `./my-project` is an *argument* (what to scan),
and `--budget 8000` is an *option* (how to behave).

**The problem ctxpack solves:** AI coding agents guess when they know too
little about a project, and waste tokens when you give them whole
folders full of build output. ctxpack makes a small "map" of the
project first.

**Exercise:** Say the problem in your own words in 2 sentences, without
looking. If you can explain the problem, you can explain the project.

## Step 1 — Set up your tools

**Learn:** Install Rust with rustup, then learn the four Cargo commands:

```bash
cargo new my-tool     # create a new Rust project
cargo run             # build and run it
cargo test            # run the tests
cargo build --release # build the fast final binary
```

**In ctxpack:** `Cargo.toml` is the project file Cargo reads. It holds
the name, version and description. ctxpack has **no dependencies**
(no external libraries) — everything uses Rust's standard library.

**Exercise:** Run `cargo new hello`, then `cargo run` inside it.
Change the printed text and run it again.

## Step 2 — Rust basics: variables, functions, printing

**Learn:**

- `let name = "Samuel";` — create a variable
- `fn greet(name: &str) -> String { ... }` — write a function
- `println!("Hello, {name}!");` — print text
- `if`, `for`, and `while` for decisions and loops

**In ctxpack:** Look at `estimate_tokens` and `is_ignored_dir` in
`src/lib.rs`. They are small functions: input in, answer out.

**Exercise:** Write a function that takes a word and returns how many
letters it has. Print the result.

## Step 3 — Strings and text handling

**Learn:** The difference between `String` (owned text you can change)
and `&str` (borrowed text you only read). Learn `trim()`, `contains()`,
`starts_with()`, `split()`, and `lines()`.

**In ctxpack:** `analyse_text` reads a file line by line and looks for
headings (`# Title`), TODO markers, and symbols (`fn main`, `struct
Config`). `json_escape` makes text safe for JSON output.

**Exercise:** Write a program that counts how many lines in a text
contain the word `TODO`.

## Step 4 — Structs and enums: modelling your data

**Learn:** A `struct` groups related data together. An `enum` is a
value that is exactly one of a few options.

**In ctxpack:**

- `struct Config` — everything the user chose on the command line
- `struct FileEntry` — everything known about one scanned file
- `struct ScanReport` — the result of scanning a whole folder
- `enum OutputFormat { Markdown, Json }` — the two output choices

**Exercise:** Make a `struct Student { name: String, marks: u32 }` and
print a student's name and marks.

## Step 5 — Ownership and borrowing (the famous Rust idea)

**Learn:** Every value has one owner. You can *borrow* a value with `&`
to read it, or `&mut` to change it, without taking ownership. This is
how Rust prevents whole classes of bugs without a garbage collector.

**In ctxpack:** `scan(&config)` borrows the config. `key_files(&self)`
borrows the report and returns borrowed files (`Vec<&FileEntry>`).
`analyse_text(text, &mut entry)` borrows an entry mutably to fill it in.

**Exercise:** Write a function that borrows a `Vec<String>` and returns
how many items it has — without taking ownership of the vector.

## Step 6 — Error handling with Result and Option

**Learn:** Rust has no exceptions. Functions that can fail return
`Result<T, E>`; values that may be missing are `Option<T>`. The `?`
operator means "if this failed, return the error now".

**In ctxpack:** `scan` returns `io::Result<ScanReport>` — scanning can
fail if the folder does not exist. `parse_args` returns
`Result<ParseResult, String>` so bad options produce a clear message.
`budget_tokens: Option<usize>` means the budget may or may not be set.

**Exercise:** Write a function that parses a number from text and
returns a friendly error message when the text is not a number.

## Step 7 — Files and folders

**Learn:** `std::fs::read_dir` lists a folder, `read_to_string` reads a
file, `Path` and `PathBuf` represent file paths safely.

**In ctxpack:** The `walk` function is *recursive* — it calls itself for
every sub-folder. It skips ignored folders (`target`, `node_modules`,
`.git`), hidden files, binaries, huge files and symlinks.

**Exercise:** Write a program that lists all files in a folder, then
extend it to also list files in sub-folders (recursion).

## Step 8 — Command-line arguments

**Learn:** `std::env::args()` gives the words typed in the terminal.
Parsing them by hand teaches you exactly how options work.

**In ctxpack:** `parse_args` in `src/lib.rs` handles `--format`,
`--budget`, `--max-files`, `--output`, `--help` and `--version`, and
rejects unknown options with a helpful error. `src/main.rs` is kept
thin: parse, scan, render, print.

**Exercise:** Add a `--shout` option to a small program that prints its
argument in capital letters.

## Step 9 — Sorting, scoring and rendering output

**Learn:** `Vec` (a growable list), sorting with `sort_by`, and building
a big `String` piece by piece with `push_str` and `format!`.

**In ctxpack:** `importance_score` gives README/entry-point files a
high score and tests/lock files a low one. `files_within_budget`
greedily picks the most important files that fit a token budget.
`render_markdown` and `render_json` turn the report into text.

**Exercise:** Sort a list of students by marks, highest first, and
print the top 3.

## Step 10 — Tests, Git, GitHub and releases

**Learn:**

- `#[test]` functions that check your code automatically (`cargo test`)
- Git basics: `git add`, `git commit`, `git push`, tags like `v0.1.0`
- GitHub Pages: publish `docs/index.html` as a website
- GitHub Actions: `.github/workflows/main.yml` cross-compiles static
  Linux binaries (x86_64 + aarch64) when you push a `v*` tag

**In ctxpack:** 11 unit tests in `src/lib.rs`, 4 end-to-end tests in
`tests/cli.rs`, a CI workflow that tests every push, and the release
workflow your professor provided.

**Exercise:** Break one function on purpose, run `cargo test`, watch a
test fail, then fix it. That feeling is why tests exist.

---

## Rebuild-it-yourself plan (the real exam preparation)

After the steps above, rebuild a mini-ctxpack from an empty folder,
without copying. Aim for these milestones, one per sitting:

1. Print `--help` and `--version`
2. List all files in a folder (recursive)
3. Skip `target`, `node_modules`, `.git` and hidden files
4. Count lines per file and print a Markdown list
5. Add importance scoring and a "key files" section
6. Add token estimation and `--budget`
7. Add `--format json`
8. Add tests until `cargo test` is green
9. Push to GitHub, enable Pages, tag `v0.1.0`, download your release

If you get stuck, look at the ctxpack code for that one part only,
close it, and write your version. Struggling first, checking second,
is how it becomes *your* knowledge.

## Questions your professor may ask — prepare these answers

1. **What problem does your tool solve, and for whom?**
   AI agents guessing / wasting tokens; developers and students who use
   coding agents.
2. **Why Rust?** One fast static binary, no runtime, memory safety,
   great CLI ecosystem, cross-compiles to aarch64 for the exam binary.
3. **Why no dependencies?** Smaller binary, faster builds, reliable
   cross-compilation, and I understand every line.
4. **How does the token estimate work?** Roughly 4 characters ≈ 1
   token. It is an estimate for planning, not an exact count.
5. **How do you decide which files are important?** Scoring: README,
   manifests and entry points high; tests, lock files and deep nesting
   low.
6. **What does the GitHub Action do?** On a `v*` tag it cross-compiles
   statically linked musl binaries for x86_64 and aarch64 and attaches
   them to a GitHub Release.
7. **How will you make money?** Free open-source CLI for adoption;
   Pro (€4/month) and Team (€9/user/month) for automation and
   collaboration features.
8. **What would you build next?** Respect `.gitignore`, watch mode,
   per-agent output presets, Windows/macOS binaries.
