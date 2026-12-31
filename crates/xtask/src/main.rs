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
mod made_up;
mod mobile_scope;
mod publish;
mod race;
mod requeue;
mod root_entries;
mod secret_words;
mod sql_schema;
mod systems;
#[cfg(test)]
mod workflow_contract;

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let args: Vec<String> = std::env::args().collect();
    let guard = args.get(1).map(String::as_str).unwrap_or_default();

    let violations = match guard {
        "forbidden-chars" => forbidden_chars::run(&workspace_root),
        "core-deps" => core_deps::run(&workspace_root),
        "made-up" => made_up::run(&workspace_root),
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
        "systems" => systems::run(
            &workspace_root,
            args.get(2).map(String::as_str) == Some("--main"),
        ),
        "mobile-scope" => mobile_scope::run(&workspace_root, args.get(2..).unwrap_or(&[])),
        "publish" => publish::run(&workspace_root),
        "caches" => caches::run(),
        "race" => race::run(args.get(2..).unwrap_or(&[])),
        "race-stop" => race::stop_run(args.get(2).cloned()),
        "requeue" => requeue::run(args.get(2).cloned()),
        "starved" => requeue::starved_run(args.get(2).cloned()),
        "release-run" => publish::check_source(args.get(2).cloned()),
        _ => {
            eprintln!(
                "usage: xtask <forbidden-chars|core-deps|root-entries|docs|docs-write|font|font-write|hooks|made-up|sql-schema|formats-kept|design-tokens|design-write|secret-words|secret-words-write|systems|mobile-scope|publish|release-run <run id>|caches|race <label>...|race-stop <work>|requeue <run id>|starved <run id>>"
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
