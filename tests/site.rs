//! The user documentation site (T208, ADR-T208-1): the book is well formed,
//! the shortcut tables are generated from the sheet, the configuration page
//! covers `draw --help`, links resolve, and the workflows are pinned. None of
//! it needs mdBook.

#![cfg(target_os = "linux")]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use draw_core::core::keymap::Topic;
use draw_core::core::sheet;

const MDBOOK_URL: &str = "https://github.com/rust-lang/mdBook/releases/download/v0.5.4/mdbook-v0.5.4-x86_64-unknown-linux-gnu.tar.gz";
const MDBOOK_SHA256: &str = "3f28de05dafca9d0f2eab99c662116b0e37b89b1d96a08f8f430b9eeae958cd7";
const PAGES: [&str; 9] = [
    "index.md",
    "install.md",
    "quick-start.md",
    "shortcuts.md",
    "text-and-formulas.md",
    "recipes.md",
    "configuration.md",
    "limitations.md",
    "contributing.md",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &str) -> String {
    let path = root().join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

/// The `rust-version` of `Cargo.toml`.
fn rust_version() -> String {
    read("Cargo.toml")
        .lines()
        .find_map(|line| {
            let rest = line
                .strip_prefix("rust-version")?
                .trim_start()
                .strip_prefix('=')?;
            Some(rest.trim().trim_matches('"').to_owned())
        })
        .unwrap_or_else(|| panic!("Cargo.toml has no rust-version"))
}

fn is_markdown(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

/// Every `.md` file under `dir` (relative to the repository), recursively.
fn markdown_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let entries = std::fs::read_dir(dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(markdown_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "md") {
            found.push(path);
        }
    }
    found.sort();
    found
}

// ---- AC-1: the book ------------------------------------------------------

#[test]
fn book_toml_has_title_theme_and_css() {
    // Arrange
    let book = read("site/book.toml");

    // Act / Assert
    for needle in [
        "title =",
        "src = \"src\"",
        "default-theme = \"coal\"",
        "additional-css = [\"theme/kanagawa.css\"]",
        "git-repository-url =",
        "site-url = \"/draw/\"",
    ] {
        assert!(book.contains(needle), "site/book.toml lacks {needle}");
    }
    assert!(root().join("site/theme/kanagawa.css").is_file());
}

#[test]
fn summary_lists_every_page_and_each_exists() {
    // Arrange
    let summary = read("site/src/SUMMARY.md");
    let src = root().join("site/src");

    // Act
    let listed: BTreeSet<String> = link_targets(&summary)
        .into_iter()
        .filter(|target| is_markdown(target))
        .collect();
    let on_disk: BTreeSet<String> = markdown_files(&src)
        .iter()
        .map(|path| {
            path.strip_prefix(&src)
                .unwrap_or_else(|err| panic!("{}: {err}", path.display()))
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name != "SUMMARY.md" && !name.starts_with("generated/"))
        .collect();

    // Assert
    let expected: BTreeSet<String> = PAGES.iter().map(|page| (*page).to_owned()).collect();
    assert_eq!(listed, expected, "SUMMARY.md must list the nine pages");
    assert_eq!(on_disk, expected, "every page must be listed, none extra");
}

// ---- AC-2: generated shortcut tables -------------------------------------

fn escape_cell(text: &str) -> String {
    text.replace('|', "\\|")
}

/// The shortcut tables: one `###` heading per topic, then a table with every
/// row of the topic's sheet pages. Sections are separated by a blank line and
/// the text ends with one newline.
fn render_shortcuts() -> String {
    let pages = sheet::pages();
    let sections: Vec<String> = Topic::ALL
        .iter()
        .map(|&topic| {
            let mut section = format!("### {}\n\n| Keys | Action |\n| --- | --- |\n", topic.name());
            for page in pages.iter().filter(|page| page.topic == topic) {
                for row in page.rows() {
                    let _ = writeln!(
                        section,
                        "| {} | {} |",
                        escape_cell(&row.keys),
                        escape_cell(row.text)
                    );
                }
            }
            section
        })
        .collect();
    sections.join("\n")
}

#[test]
fn render_shortcuts_has_every_topic() {
    // Arrange / Act
    let rendered = render_shortcuts();

    // Assert
    let headings: Vec<&str> = rendered
        .lines()
        .filter_map(|line| line.strip_prefix("### "))
        .collect();
    let topics: Vec<&str> = Topic::ALL.iter().map(|topic| topic.name()).collect();
    assert_eq!(headings, topics);
    assert_eq!(rendered.matches("| Keys | Action |").count(), topics.len());
    assert!(rendered.ends_with("|\n"));
}

#[test]
fn generated_shortcuts_match_committed_file() {
    // Arrange
    let expected = render_shortcuts();

    // Act
    let committed = read("site/src/generated/shortcuts.md");

    // Assert
    assert!(
        committed == expected,
        "site/src/generated/shortcuts.md is out of date; it must be exactly:\n\
         ----8<----\n{expected}----8<----"
    );
}

#[test]
fn shortcuts_page_includes_generated_file() {
    // Arrange / Act
    let page = read("site/src/shortcuts.md");

    // Assert
    assert!(page.contains("{{#include generated/shortcuts.md}}"));
}

// ---- AC-3: configuration page vs `draw --help` ----------------------------

/// The `--flag` names that start an option line of the help text (usage
/// lines mention flags mid-line and are skipped).
fn help_flags(help: &str) -> Vec<String> {
    help.lines()
        .filter_map(|line| {
            let word = line
                .trim_start()
                .strip_prefix("--")?
                .split_whitespace()
                .next()?;
            Some(format!("--{word}"))
        })
        .collect()
}

#[test]
fn help_flags_are_found() {
    // Arrange
    let help = "Usage: draw [FILE.draw] [OPTIONS]\n\
                       draw --from-md FILE.md [OUT.draw]\n\n\
                Options:\n  --from-md <file>  Convert\n  --recover [prev]  Open\n  --help  Show\n\
                Debugging:\n  --log <level>        Log level\n";

    // Act
    let flags = help_flags(help);

    // Assert
    assert_eq!(flags, ["--from-md", "--recover", "--help", "--log"]);
}

#[test]
fn configuration_page_documents_every_help_flag() {
    // Arrange
    let output = Command::new(env!("CARGO_BIN_EXE_draw"))
        .arg("--help")
        .output()
        .unwrap_or_else(|err| panic!("run draw --help: {err}"));
    let help = String::from_utf8_lossy(&output.stdout).into_owned();
    let page = read("site/src/configuration.md");

    // Act
    let flags = help_flags(&help);

    // Assert
    assert!(flags.len() >= 8, "too few flags found in --help: {flags:?}");
    for flag in flags {
        assert!(page.contains(&flag), "configuration.md lacks {flag}");
    }
}

// ---- AC-4: links and install page ------------------------------------------

/// The targets of the Markdown links `[text](target)` in `text`.
fn link_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("](") {
        rest = &rest[at + 2..];
        if let Some(end) = rest.find(')') {
            targets.push(rest[..end].trim().to_owned());
            rest = &rest[end..];
        }
    }
    targets
}

/// The relative `.md` links of `page_text` that do not resolve from `dir`.
fn broken_links(page_text: &str, dir: &Path) -> Vec<String> {
    link_targets(page_text)
        .into_iter()
        .filter(|target| {
            !target.contains("://") && !target.starts_with("mailto:") && !target.starts_with('#')
        })
        .map(|target| target.split('#').next().unwrap_or("").to_owned())
        .filter(|file| is_markdown(file) && !dir.join(file).is_file())
        .collect()
}

#[test]
fn link_check_flags_a_broken_link() {
    // Arrange
    let dir = root().join("site/src");
    let text = "[a](https://example.com/x.md) [b](#top) [c](missing-page.md#h) [d](../nope.md)";

    // Act
    let broken = broken_links(text, &dir);

    // Assert
    assert_eq!(broken, ["missing-page.md", "../nope.md"]);
}

#[test]
fn relative_links_resolve() {
    // Arrange
    let files = markdown_files(&root().join("site/src"));
    assert!(files.len() >= PAGES.len(), "the site pages are missing");

    // Act / Assert
    for file in files {
        let text = std::fs::read_to_string(&file)
            .unwrap_or_else(|err| panic!("{}: {err}", file.display()));
        let parent = file
            .parent()
            .unwrap_or_else(|| panic!("{}: no parent", file.display()));
        let broken = broken_links(&text, parent);
        assert!(
            broken.is_empty(),
            "{}: broken links {broken:?}",
            file.display()
        );
    }
}

#[test]
fn install_page_names_rust_version() {
    // Arrange
    let expected = format!("Rust **{}** or newer", rust_version());

    // Act
    let page = read("site/src/install.md");

    // Assert
    assert!(page.contains(&expected), "install.md should say {expected}");
}

#[test]
fn recipes_list_the_markdown_conversion() {
    // Arrange
    let prose = |path: &str| {
        read(path)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let recipes = prose("site/src/recipes.md");
    let section = recipes
        .split_once("## turning markdown notes into a drawing")
        .map(|(_, rest)| rest.split(" ## ").next().unwrap_or(rest))
        .unwrap_or_else(|| panic!("recipes.md lacks the Markdown section"));

    // Act / Assert
    for needle in [
        "blockquotes",
        "lists",
        "task lists",
        "links",
        "images",
        "tables",
    ] {
        assert!(section.contains(needle), "recipes.md lacks {needle}");
    }
    assert!(
        !section.contains("plain lines"),
        "recipes.md still says constructs come out as plain lines"
    );
    let limitations = prose("site/src/limitations.md");
    for needle in ["wide table", "not wrapped"] {
        assert!(
            limitations.contains(needle),
            "limitations.md lacks {needle}"
        );
    }
}

#[test]
fn install_page_has_nixos_section() {
    // Arrange
    let page = read("site/src/install.md");

    // Act / Assert
    assert!(page.contains("### Install on NixOS"));
    for needle in [
        "nix run github:UmBender/draw",
        "nix profile install",
        "environment.systemPackages",
    ] {
        assert!(page.contains(needle), "install.md lacks {needle}");
    }
}

#[test]
fn install_page_has_aur_copr_and_flatpak_sections() {
    // Arrange
    let page = read("site/src/install.md");

    // Act / Assert
    for needle in [
        "### Install on Arch Linux (AUR)",
        "yay -S draw",
        "### Install on Fedora (COPR)",
        "dnf copr enable",
        "### Install via Flatpak",
        "flatpak remote-add",
        "draw.flatpakrepo",
    ] {
        assert!(page.contains(needle), "install.md lacks {needle}");
    }
}

// ---- AC-5: workflows ---------------------------------------------------------

const CI: &str = ".github/workflows/ci.yml";
const SITE: &str = ".github/workflows/site.yml";

/// The values of every `uses:` line.
fn uses(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let rest = line
                .trim_start()
                .trim_start_matches("- ")
                .strip_prefix("uses:")?;
            Some(rest.split('#').next()?.trim().to_owned())
        })
        .collect()
}

#[test]
fn site_workflow_triggers_on_tags_and_dispatch() {
    // Arrange
    let text = read(SITE);

    // Act / Assert
    assert!(text.contains("tags: [\"v*\"]") || text.contains("- \"v*\""));
    assert!(text.contains("workflow_dispatch:"));
    assert!(text.contains("pages: write"));
    assert!(text.contains("id-token: write"));
    assert!(
        !text.contains("pull_request"),
        "the site must not deploy from PRs"
    );
}

#[test]
fn site_workflow_pins_mdbook_with_sha256() {
    // Arrange
    let text = read(SITE);

    // Act / Assert
    assert!(
        text.contains(MDBOOK_URL),
        "site.yml must download {MDBOOK_URL}"
    );
    assert!(text.contains(MDBOOK_SHA256));
    assert!(text.contains("sha256sum -c"));
    assert!(text.contains("mdbook build"));
}

#[test]
fn site_workflow_pins_pages_actions() {
    // Arrange
    let used = uses(&read(SITE));

    // Act / Assert
    for pinned in [
        "actions/configure-pages@45bfe0192ca1faeb007ade9deae92b16b8254a0d",
        "actions/upload-pages-artifact@fc324d3547104276b827a68afc52ff2a11cc49c9",
        "actions/deploy-pages@368f82528645a54fb793d4d04e342629a3f51346",
    ] {
        assert!(
            used.iter().any(|action| action == pinned),
            "site.yml lacks {pinned}"
        );
    }
}

#[test]
fn workflows_pin_every_action_by_sha() {
    for path in [CI, SITE] {
        // Arrange
        let used = uses(&read(path));

        // Act / Assert
        assert!(!used.is_empty(), "{path}: no actions");
        for action in used {
            let (_, reference) = action
                .split_once('@')
                .unwrap_or_else(|| panic!("{path}: {action} has no ref"));
            assert!(
                reference.len() == 40 && reference.bytes().all(|b| b.is_ascii_hexdigit()),
                "{path}: {action} is not pinned to a commit SHA"
            );
        }
    }
}

#[test]
fn ci_has_site_job_without_deploy() {
    // Arrange
    let text = read(CI);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|line| *line == "  site:")
        .unwrap_or_else(|| panic!("ci.yml has no `site` job"));

    // Act
    let job: Vec<&str> = lines[start + 1..]
        .iter()
        .copied()
        .take_while(|line| !line.starts_with("  ") || line.starts_with("   ") || line.is_empty())
        .collect();
    let job = job.join("\n");

    // Assert
    assert!(job.contains("mdbook build site"));
    assert!(job.contains("sha256sum -c"));
    assert!(!job.contains("deploy-pages"));
    assert!(!job.contains("pages: write"));
}

// ---- AC-6: examples -----------------------------------------------------------

#[test]
fn examples_convert_with_from_md() {
    // Arrange
    let examples = markdown_files(&root().join("site/examples"));
    assert!(!examples.is_empty(), "site/examples has no .md sources");
    let out_dir = std::env::temp_dir().join(format!("draw-site-{}", std::process::id()));
    std::fs::create_dir_all(&out_dir).unwrap_or_else(|err| panic!("{}: {err}", out_dir.display()));

    for (i, example) in examples.iter().enumerate() {
        let out = out_dir.join(format!("example-{i}.draw"));

        // Act
        let status = Command::new(env!("CARGO_BIN_EXE_draw"))
            .arg("--from-md")
            .arg(example)
            .arg(&out)
            .status()
            .unwrap_or_else(|err| panic!("run draw --from-md: {err}"));

        // Assert
        assert!(status.success(), "{}: --from-md failed", example.display());
        let size = std::fs::metadata(&out).map_or(0, |meta| meta.len());
        assert!(size > 0, "{}: empty .draw output", example.display());
    }
    let _ = std::fs::remove_dir_all(&out_dir);
}
