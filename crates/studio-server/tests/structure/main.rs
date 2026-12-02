mod checks;
mod lexer;
mod workspace;

use std::error::Error;

use serde_json::json;

use crate::checks::{
    comment_lines, foreign_tables, names_identifier, plugin_dependencies, runs_sql,
};
use crate::lexer::{Syntax, scan};
use crate::workspace::{SourceFile, metadata, source_files};

type TestResult = Result<(), Box<dyn Error>>;

const HOST_ROUTER: &str = "crates/studio-server/src/router.rs";

fn rust_sources() -> Result<Vec<SourceFile>, Box<dyn Error>> {
    Ok(source_files()?
        .into_iter()
        .filter(|file| {
            file.syntax == Syntax::Rust
                && file.relative.starts_with("crates/")
                && file.relative.contains("/src/")
        })
        .collect())
}

fn plugin_id(relative: &str) -> Option<&str> {
    relative
        .strip_prefix("crates/plugins/studio-")?
        .split('/')
        .next()
}

#[test]
fn no_plugin_crate_depends_on_another_plugin_crate() -> TestResult {
    let violations = plugin_dependencies(&metadata()?);

    assert!(violations.is_empty(), "{violations:#?}");
    Ok(())
}

#[test]
fn plugin_sql_names_only_the_plugins_own_tables() -> TestResult {
    let mut violations = Vec::new();
    for file in rust_sources()?
        .iter()
        .filter(|file| file.relative.ends_with("/store.rs"))
    {
        if let Some(plugin) = plugin_id(&file.relative) {
            let strings = scan(&file.text, Syntax::Rust).strings;
            for table in foreign_tables(plugin, &strings) {
                violations.push(format!("{} names table {table}", file.relative));
            }
        }
    }

    assert!(violations.is_empty(), "{violations:#?}");
    Ok(())
}

#[test]
fn sql_lives_only_in_store_modules() -> TestResult {
    let violations: Vec<String> = rust_sources()?
        .into_iter()
        .filter(|file| !file.relative.ends_with("/store.rs"))
        .filter(|file| runs_sql(&scan(&file.text, Syntax::Rust).code))
        .map(|file| file.relative)
        .collect();

    assert!(
        violations.is_empty(),
        "SQL outside store.rs: {violations:#?}"
    );
    Ok(())
}

#[test]
fn routes_are_mounted_only_by_the_audited_host_router() -> TestResult {
    let violations: Vec<String> = rust_sources()?
        .into_iter()
        .filter(|file| file.relative != HOST_ROUTER)
        .filter(|file| names_identifier(&scan(&file.text, Syntax::Rust).code, "Router"))
        .map(|file| file.relative)
        .collect();

    assert!(
        violations.is_empty(),
        "only {HOST_ROUTER} may build an axum Router; plugins return Routes: {violations:#?}"
    );
    Ok(())
}

#[test]
fn source_files_carry_no_comments() -> TestResult {
    let violations: Vec<String> = source_files()?
        .into_iter()
        .flat_map(|file| {
            comment_lines(&file.relative, &file.text, file.syntax)
                .into_iter()
                .map(move |line| format!("{}:{line}", file.relative))
        })
        .collect();

    assert!(violations.is_empty(), "comments found at {violations:#?}");
    Ok(())
}

#[test]
fn finds_a_plugin_crate_that_depends_on_another() {
    let metadata = json!({
        "packages": [
            {
                "name": "studio-booking",
                "manifest_path": "/repo/crates/plugins/studio-booking/Cargo.toml",
                "dependencies": [
                    { "name": "studio-plugin", "path": "/repo/crates/studio-plugin" },
                    { "name": "studio-people", "path": "/repo/crates/plugins/studio-people" }
                ]
            },
            {
                "name": "studio-server",
                "manifest_path": "/repo/crates/studio-server/Cargo.toml",
                "dependencies": [{ "name": "studio-booking", "path": "/repo/crates/plugins/studio-booking" }]
            }
        ]
    });

    assert_eq!(
        plugin_dependencies(&metadata),
        ["studio-booking depends on studio-people"]
    );
}

#[test]
fn finds_sql_that_names_another_plugins_table() {
    let sql = [
        "SELECT v.id FROM labs_versions v JOIN booking_slices s ON s.id = v.slice_id".to_owned(),
        "INSERT INTO labs_assignments (id) VALUES ($1)".to_owned(),
    ];

    assert_eq!(foreign_tables("labs", &sql), ["booking_slices"]);
}

#[test]
fn reads_past_update_clauses_and_set_returning_functions() {
    let sql = [
        "INSERT INTO labs_runs (id, state) VALUES ($1, $2) ON CONFLICT (id) DO UPDATE SET state = $2".to_owned(),
        "SELECT id FROM unnest($1::uuid[]) AS id".to_owned(),
    ];

    assert_eq!(foreign_tables("labs", &sql), Vec::<String>::new());
}

#[test]
fn finds_sql_run_outside_a_store_module() {
    let checked = scan(
        r#"let labs = sqlx::query_as!(Lab, "SELECT id FROM labs_labs");"#,
        Syntax::Rust,
    );
    let imported = scan("use sqlx::query;", Syntax::Rust);
    let unrelated = scan("let query = params.query.trim();", Syntax::Rust);

    assert!(runs_sql(&checked.code));
    assert!(runs_sql(&imported.code));
    assert!(!runs_sql(&unrelated.code));
}

#[test]
fn finds_a_router_built_outside_the_host_router() {
    let mounted = scan(
        "let app = axum::Router::new().route(\"/x\", get(x));",
        Syntax::Rust,
    );
    let method_router = scan(
        "fn handler() -> MethodRouter<PluginState> { get(x) }",
        Syntax::Rust,
    );
    let quoted = scan(r#"let message = "Router";"#, Syntax::Rust);

    assert!(names_identifier(&mounted.code, "Router"));
    assert!(!names_identifier(&method_router.code, "Router"));
    assert!(!names_identifier(&quoted.code, "Router"));
}

#[test]
fn finds_line_and_block_comments_but_not_text_inside_strings() {
    let source = "let url = \"https://gpu.reva.edu.in\";\nlet slot = 3; // the third slot\n/* retired\n   block */\nlet quote = '\"';\n";

    assert_eq!(
        comment_lines("crates/studio-labs/src/lib.rs", source, Syntax::Rust),
        [2, 3]
    );
}

#[test]
fn tells_lifetimes_char_literals_and_raw_strings_from_comments() {
    let source = "fn label<'a>(name: &'a str) -> &'a str { name }\nconst SLASH: char = '/';\nconst SQL: &str = r#\"SELECT 1 -- \"// not a comment\"#;\n";

    assert_eq!(
        comment_lines("crates/studio-labs/src/lib.rs", source, Syntax::Rust),
        Vec::<usize>::new()
    );
}

#[test]
fn allows_rustdoc_only_in_the_contract_crates() {
    let source = "/// Books a slice.\npub fn book() {}\n";

    assert_eq!(
        comment_lines("crates/studio-plugin/src/jobs.rs", source, Syntax::Rust),
        Vec::<usize>::new()
    );
    assert_eq!(
        comment_lines("crates/studio-ports/src/compute.rs", source, Syntax::Rust),
        Vec::<usize>::new()
    );
    assert_eq!(
        comment_lines(
            "crates/plugins/studio-booking/src/lib.rs",
            source,
            Syntax::Rust
        ),
        [1]
    );
}

#[test]
fn finds_comments_in_typescript_but_not_in_template_strings() {
    let source = "const path = `/api/${id}//nav`;\n/** Shell navigation. */\nexport const nav = 1; // cached\n";

    assert_eq!(
        comment_lines("web/src/shell/nav.ts", source, Syntax::TypeScript),
        [2, 3]
    );
}
