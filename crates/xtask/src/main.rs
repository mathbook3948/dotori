#![forbid(unsafe_code)]
#![allow(
    clippy::disallowed_methods,
    reason = "the checks run cargo and git in a terminal, where no window opens"
)]

mod caches;
mod core_deps;
mod design_tokens;
mod docs;
mod font;
mod forbidden_chars;
mod formats_kept;
mod hooks;
mod publish;
mod requeue;
mod root_entries;
mod secret_words;
mod sql_schema;
mod systems;

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let guard = std::env::args().nth(1).unwrap_or_default();

    let violations = match guard.as_str() {
        "forbidden-chars" => forbidden_chars::run(&workspace_root),
        "core-deps" => core_deps::run(&workspace_root),
        "hooks" => hooks::check(&workspace_root),
        "root-entries" => root_entries::run(&workspace_root),
        "docs" => docs::check(&workspace_root),
        "sql-schema" => sql_schema::run(&workspace_root),
        "formats-kept" => formats_kept::run(&workspace_root),
        "design-tokens" => design_tokens::check(&workspace_root),
        "design-write" => design_tokens::write(&workspace_root),
        "docs-write" => docs::write(&workspace_root),
        "font" => font::check(&workspace_root),
        "font-write" => font::write(&workspace_root),
        "secret-words" => secret_words::check(&workspace_root),
        "secret-words-write" => secret_words::write(&workspace_root),
        "systems" => systems::run(&workspace_root),
        "publish" => publish::run(&workspace_root),
        "caches" => caches::run(),
        "requeue" => requeue::run(std::env::args().nth(2)),
        "starved" => requeue::starved_run(std::env::args().nth(2)),
        "release-run" => publish::check_source(std::env::args().nth(2)),
        _ => {
            eprintln!(
                "usage: xtask <forbidden-chars|core-deps|root-entries|docs|docs-write|font|font-write|hooks|sql-schema|formats-kept|design-tokens|design-write|secret-words|secret-words-write|systems|publish|release-run <run id>|caches|requeue <run id>|starved <run id>>"
            );
            return ExitCode::from(2);
        }
    };

    match violations {
        Ok(violations) if violations.is_empty() => ExitCode::SUCCESS,
        Ok(violations) => {
            for violation in violations {
                eprintln!("{guard}: {violation}");
            }
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("{guard}: {error}");
            ExitCode::FAILURE
        }
    }
}
