//! The user documentation site (T208, ADR-T208-1): its content cannot drift
//! from the app, and its workflows stay pinned. mdBook itself runs only in
//! CI.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use draw_core::core::keymap::Topic;
use draw_core::core::sheet;

const CI: &str = ".github/workflows/ci.yml";
const SITE: &str = ".github/workflows/site.yml";
const GENERATED: &str = "site/src/generated/shortcuts.md";

const MDBOOK_URL: &str = "https://github.com/rust-lang/mdBook/releases/download/v0.5.4/\
                          mdbook-v0.5.4-x86_64-unknown-linux-gnu.tar.gz";
const MDBOOK_SHA256: &str = "3f28de05dafca9d0f2eab99c662116b0e37b89b1d96a08f8f430b9eeae958cd7";

const PAGES_ACTIONS: [&str; 3] = [
    "actions/configure-pages@45bfe0192ca1faeb007ade9deae92b16b8254a0d",
    "actions/upload-pages-artifact@fc324d3547104276b827a68afc52ff2a11cc49c9",
    "actions/deploy-pages@368f82528645a54fb793d4d04e342629a3f51346",
];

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

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// A repository file, with `\n` line endings on every platform.
fn read(path: impl AsRef<Path>) -> String {
    let path = root().join(path);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("{}: {err}", path.display()))
        .replace("\r\n", "\n")
}

/// Every `.md` file under `dir`, sorted.
fn markdown_files(dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
    let mut files = Vec::new();
    for entry in entries {
        let path = entry
            .unwrap_or_else(|err| panic!("{}: {err}", dir.display()))
            .path();
        if path.is_dir() {
            files.extend(markdown_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "md") {
            files.push(path);
        }
    }
    files.sort();
    files
}

/// `line` without its inline code spans.
fn without_code(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        out.push_str(&rest[..start]);
        let ticks = rest[start..].chars().take_while(|&c| c == '`').count();
        let after = &rest[start + ticks..];
        let mut offset = 0;
        let mut end = None;
        while let Some(found) = after[offset..].find('`') {
            let at = offset + found;
            let run = after[at..].chars().take_while(|&c| c == '`').count();
            if run == ticks {
                end = Some(at + run);
                break;
            }
            offset = at + run;
        }
        rest = end.map_or(after, |end| &after[end..]);
    }
    out.push_str(rest);
    out
}

/// Targets of the inline Markdown links outside code.
fn links(text: &str) -> Vec<String> {
    let mut fenced = false;
    let mut targets = Vec::new();
    for line in text.lines() {
        if line.trim_start().starts_with("```") && !line.trim_start()[3..].contains("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let line = without_code(line);
        for part in line.split("](").skip(1) {
            if let Some((target, _)) = part.split_once(')') {
                let target = target.split_whitespace().next().unwrap_or("");
                targets.push(target.to_owned());
            }
        }
    }
    targets
}

/// Paths of the `{{#include …}}` directives, without line ranges.
fn includes(text: &str) -> Vec<String> {
    text.split("{{#include ")
        .skip(1)
        .filter_map(|part| part.split_once("}}"))
        .map(|(path, _)| path.trim().split(':').next().unwrap_or("").to_owned())
        .collect()
}

/// The content of `site/src/generated/shortcuts.md`.
fn render_shortcuts() -> String {
    let mut out = String::from("<!-- Generated from core::sheet; tests/site.rs checks it. -->\n");
    let pages = sheet::pages();
    for topic in Topic::ALL {
        let _ = write!(
            out,
            "\n## {}\n\n| Keys | Action |\n| --- | --- |\n",
            topic.name()
        );
        for row in pages
            .iter()
            .filter(|page| page.topic == topic)
            .flat_map(sheet::Page::rows)
        {
            let keys = row.keys.replace('|', "\\|");
            let keys = if keys.contains('`') {
                format!("`` {keys} ``")
            } else {
                format!("`{keys}`")
            };
            let text = row
                .text
                .replace('|', "\\|")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let _ = writeln!(out, "| {keys} | {text} |");
        }
    }
    out
}

/// The `--flag` tokens of a text.
fn flags(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|token| {
            token
                .strip_prefix("--")
                .is_some_and(|name| name.starts_with(|c: char| c.is_ascii_alphabetic()))
        })
        .collect()
}

/// Number of leading spaces.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// Lines nested under the line `header` at `level` spaces of indentation,
/// without blank lines and comments.
fn block<'a>(text: &'a str, level: usize, header: &str) -> Vec<&'a str> {
    let wanted = format!("{}{header}", " ".repeat(level));
    let mut lines = text.lines();
    assert!(
        lines.by_ref().any(|line| line.trim_end() == wanted),
        "no `{header}` at indent {level}"
    );
    lines
        .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
        .take_while(|line| indent(line) > level)
        .collect()
}

/// The actions of the `uses:` lines, without their version comments.
fn uses(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| line.trim().trim_start_matches("- ").strip_prefix("uses:"))
        .filter_map(|rest| rest.split_whitespace().next())
        .collect()
}

/// The text of a workflow job, comments removed.
fn job(text: &str, name: &str) -> String {
    block(text, 2, &format!("{name}:")).join("\n")
}

#[test]
fn site_book_config_uses_coal_and_kanagawa_css() {
    // Arrange
    let config = read("site/book.toml");
    let css = read("site/theme/kanagawa.css").to_lowercase();

    // Assert
    for line in [
        "title = \"draw\"",
        "language = \"en\"",
        "src = \"src\"",
        "[output.html]",
        "default-theme = \"coal\"",
        "preferred-dark-theme = \"coal\"",
        "additional-css = [\"theme/kanagawa.css\"]",
    ] {
        assert!(
            config.lines().any(|l| l.trim() == line),
            "book.toml lacks `{line}`"
        );
    }
    assert!(!config.contains("multilingual"), "gone in mdBook 0.5");
    assert!(
        css.contains(".coal"),
        "the rules must target the coal theme"
    );
    // Kanagawa Dragon background and foreground (docs/architecture/Theme.md).
    for needle in ["--bg:", "--fg:", "--links:", "#181616", "#c5c9c5"] {
        assert!(css.contains(needle), "kanagawa.css lacks `{needle}`");
    }
}

#[test]
fn site_summary_lists_every_page_and_only_existing_ones() {
    // Arrange
    let src = root().join("site/src");
    let summary = read("site/src/SUMMARY.md");

    // Act
    let listed: BTreeSet<String> = links(&summary)
        .iter()
        .map(|target| target.trim_start_matches("./").to_owned())
        .collect();
    let present: BTreeSet<String> = markdown_files(&src)
        .iter()
        .filter_map(|path| path.strip_prefix(&src).ok())
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .filter(|path| path != "SUMMARY.md" && !path.starts_with("generated/"))
        .collect();

    // Assert
    assert_eq!(listed, present);
    for page in PAGES {
        assert!(present.contains(page), "missing page {page}");
    }
    assert!(!root().join("site/CNAME").exists());
    assert!(!src.join("CNAME").exists());
}

#[test]
fn site_contributing_page_covers_build_gates_and_vault() {
    // Arrange
    let page = read("site/src/contributing.md");
    let index = read("site/src/index.md");

    // Assert
    for needle in [
        "cargo build",
        "scripts/check.sh",
        "https://github.com/UmBender/draw/blob/main/docs/Home.md",
    ] {
        assert!(page.contains(needle), "contributing.md lacks `{needle}`");
    }
    assert!(index.contains("draw"), "index.md introduces draw");
}

#[test]
fn shortcuts_generated_file_matches_the_sheet() {
    // Arrange
    let expected = render_shortcuts();

    // Act
    let committed = std::fs::read_to_string(root().join(GENERATED))
        .unwrap_or_default()
        .replace("\r\n", "\n");

    // Assert
    assert!(
        committed == expected,
        "{GENERATED} is out of date; it must be exactly:\n\n{expected}"
    );
}

#[test]
fn shortcuts_page_includes_the_generated_tables() {
    let page = read("site/src/shortcuts.md");
    assert!(page.contains("{{#include generated/shortcuts.md}}"));
}

#[test]
fn configuration_page_documents_every_help_flag() {
    // Arrange
    let output = Command::new(env!("CARGO_BIN_EXE_draw"))
        .arg("--help")
        .output()
        .unwrap_or_else(|err| panic!("draw --help: {err}"));
    assert!(output.status.success(), "{output:?}");
    let help = String::from_utf8_lossy(&output.stdout).into_owned();
    let page = read("site/src/configuration.md");

    // Act
    let listed = flags(&help);
    let documented = flags(&page);
    let missing: Vec<_> = listed.difference(&documented).collect();

    // Assert
    assert!(listed.contains("--from-md"), "{help}");
    assert!(missing.is_empty(), "configuration.md lacks {missing:?}");
}

#[test]
fn site_relative_links_resolve() {
    // Arrange
    let files = markdown_files(&root().join("site/src"));
    assert!(files.len() >= PAGES.len(), "{files:?}");

    // Act
    let mut broken = Vec::new();
    for file in &files {
        let text = read(file);
        let dir = file.parent().unwrap_or_else(|| root());
        for target in links(&text).into_iter().chain(includes(&text)) {
            let external = ["http://", "https://", "mailto:"]
                .iter()
                .any(|scheme| target.starts_with(scheme));
            let path = target.split('#').next().unwrap_or("");
            if !external && !path.is_empty() && !dir.join(path).is_file() {
                broken.push(format!("{}: {target}", file.display()));
            }
        }
    }

    // Assert
    assert!(broken.is_empty(), "broken links: {broken:#?}");
}

#[test]
fn install_page_has_the_install_commands() {
    let page = read("site/src/install.md");
    for needle in [
        "Install on NixOS",
        "nix run github:UmBender/draw",
        "nix profile install",
        "environment.systemPackages",
        "Install on Arch Linux (AUR)",
        "yay -S draw",
        "Install on Fedora (COPR)",
        "dnf copr enable",
        "Install via Flatpak",
        "flatpak remote-add",
        "draw.flatpakrepo",
        "Windows support is coming",
    ] {
        assert!(page.contains(needle), "install.md lacks `{needle}`");
    }
}

#[test]
fn ci_site_job_builds_the_book_without_deploying() {
    // Arrange
    let ci = read(CI);

    // Act
    let site = job(&ci, "site");

    // Assert
    assert!(site.contains("mdbook build site"), "{site}");
    assert!(!site.contains("deploy-pages"), "{site}");
    assert!(!site.contains("upload-pages-artifact"), "{site}");
}

#[test]
fn workflows_check_the_pinned_mdbook_sha256() {
    let ci = job(&read(CI), "site");
    let site = read(SITE);
    for text in [ci.as_str(), site.as_str()] {
        for needle in [
            MDBOOK_URL,
            MDBOOK_SHA256,
            "sha256sum --check",
            "mdbook build site",
        ] {
            assert!(text.contains(needle), "lacks `{needle}`:\n{text}");
        }
    }
}

#[test]
fn site_workflow_triggers_only_on_version_tags_and_dispatch() {
    // Arrange
    let site = read(SITE);

    // Act
    let on = block(&site, 0, "on:");
    let events: Vec<&str> = on
        .iter()
        .filter(|line| indent(line) == 2)
        .map(|line| line.trim())
        .collect();
    let push = block(&site, 2, "push:").join("\n");

    // Assert
    assert_eq!(events, ["push:", "workflow_dispatch:"]);
    assert!(push.contains("tags:") && push.contains("v*"), "{push}");
    assert!(!push.contains("branches"), "{push}");
}

#[test]
fn site_workflow_pins_actions_by_sha() {
    // Arrange
    let site = read(SITE);

    // Act
    let actions = uses(&site);

    // Assert
    for action in &actions {
        let pinned = action
            .split_once('@')
            .is_some_and(|(_, sha)| sha.len() == 40 && sha.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(pinned, "not pinned by SHA: {action}");
    }
    for action in PAGES_ACTIONS {
        assert!(actions.contains(&action), "missing {action}: {actions:?}");
    }
    assert!(
        site.lines().any(|line| line.trim() == "path: site/book"),
        "the Pages artifact is site/book"
    );
}

#[test]
fn site_workflow_permissions_are_only_what_pages_needs() {
    // Arrange
    let site = read(SITE);

    // Act
    let granted: BTreeSet<&str> = block(&site, 0, "permissions:")
        .iter()
        .map(|line| line.split('#').next().unwrap_or("").trim())
        .collect();
    let blocks = site
        .lines()
        .filter(|line| line.trim_start().starts_with("permissions:"))
        .count();

    // Assert
    assert_eq!(
        granted,
        BTreeSet::from(["contents: read", "pages: write", "id-token: write"])
    );
    assert_eq!(blocks, 1, "no job may widen the permissions");
}

#[test]
fn site_example_sources_convert_with_from_md() {
    // Arrange
    let examples = markdown_files(&root().join("site/examples"));
    assert!(examples.len() >= 3, "{examples:?}");
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));

    for example in examples {
        let name = example.file_stem().unwrap_or_default().to_string_lossy();
        let out = tmp.join(format!("site-{name}.draw"));
        let _ = std::fs::remove_file(&out);

        // Act
        let output = Command::new(env!("CARGO_BIN_EXE_draw"))
            .arg("--from-md")
            .arg(&example)
            .arg(&out)
            .output()
            .unwrap_or_else(|err| panic!("draw --from-md: {err}"));

        // Assert
        assert!(output.status.success(), "{example:?}: {output:?}");
        let size = std::fs::metadata(&out).map_or(0, |meta| meta.len());
        assert!(size > 0, "{example:?} produced no board");
    }
}
