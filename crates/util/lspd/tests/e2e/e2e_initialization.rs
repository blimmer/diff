use crate::common::{
    TYPESCRIPT_6, TestResult, TestWorkspace, fake, fake_binary, file_uri, hover_text, serve, workspace_error_count,
};
use clankerdiff_lspd::testing::TestDaemon;
use clankerdiff_lspd::{ClientError, LanguageId, LspClient, WorkspaceKey};
use futures::future::join_all;
use std::fs;
use std::time::Duration;
use tokio::time::timeout;

#[tokio::test]
async fn servers_that_exit_or_reject_initialize_fail_connect_with_installation_help() -> TestResult {
    for args in [["--crash-on", "initialize"], ["--fail-on", "initialize"]] {
        let project = TestWorkspace::new();
        let daemon = fake(project.root(), LanguageId::TypeScript, &args).spawn()?;
        let error = daemon.client().await.err().ok_or("connect should fail")?;
        daemon.shutdown()?;
        let ClientError::InitializationFailed(message) = error else {
            return Err(format!("expected an initialization failure, got {error}").into());
        };
        assert!(message.contains("failed to complete initialization"), "{args:?}: {message}");
        assert!(message.contains("typescript@^7"), "{args:?}: {message}");
    }
    Ok(())
}

#[tokio::test]
async fn tsc_runs_only_when_it_is_typescript_7_and_otherwise_typescript_language_server_runs() -> TestResult {
    for (global_tsc, pulls) in [(fake_binary("7"), true), (TYPESCRIPT_6.to_owned(), false)] {
        let project = TestWorkspace::new().file("index.ts", "const error = 1;\n");
        let project = project.executable("node_modules/.bin/tsc", TYPESCRIPT_6);
        let global = TestWorkspace::new().executable("tsc", global_tsc);
        let global = global.executable("typescript-language-server", fake_binary("5"));
        let builder = TestDaemon::builder(project.root(), LanguageId::TypeScript).search_path(&[global.root()]);
        let (_daemon, client) = serve(builder.diagnostics_settle(Duration::ZERO)).await?;
        let uri = file_uri(&project.path("index.ts"));

        assert_eq!(workspace_error_count(&client.get_diagnostics(Some(uri.clone())).await?), 1);
        let hover = hover_text(client.hover(uri, 0, 0).await?)?;
        assert_eq!(!hover.contains("pull_count=0;"), pulls, "{hover}");
    }
    Ok(())
}

#[tokio::test]
async fn a_failed_start_fails_queued_calls_fast_without_restarting_the_server() -> TestResult {
    let project = TestWorkspace::new();
    let checks = project.path("version-checks");
    let project =
        project.executable("node_modules/.bin/tsc", format!("{TYPESCRIPT_6}echo >> '{}'\n", checks.display()));
    let empty = TestWorkspace::new();
    let _daemon = TestDaemon::builder(project.root(), LanguageId::TypeScript).search_path(&[empty.root()]).spawn()?;
    let client = LspClient::new(WorkspaceKey::resolve(project.root(), LanguageId::TypeScript));

    let uri = file_uri(&project.path("index.ts"));
    let refreshes = join_all((0..5).map(|_| client.queue_diagnostic_refresh(uri.clone())));

    for refresh in timeout(Duration::from_secs(10), refreshes).await? {
        let message = refresh.err().ok_or("refresh should fail")?.to_string();
        assert!(message.contains("found no usable language server") && message.contains("typescript@^7"), "{message}");
    }
    assert_eq!(fs::read_to_string(checks)?.lines().count(), 1);
    Ok(())
}
