#[path = "support/repository_watcher_assertions.rs"]
mod repository_watcher_assertions;
#[path = "support/test_result.rs"]
mod test_result;
#[path = "support/wait.rs"]
mod wait;

use clankerdiff_core::{BaseSelection, DiffDocument, DiffScope, RepoPath, RepositoryAction, StageState};
use clankerdiff_git::testing::{RepoFixture, RepoFixtureBuilder};
use clankerdiff_watch::{RepositoryRequest, RepositoryState, RepositoryWatcher, WatchOptions};
use repository_watcher_assertions::{assert_snapshot_unchanged, healthy, wait_for_snapshot};
use std::time::Duration;
use test_result::TestResult;
use tokio::sync::{oneshot, watch};
use wait::{observe, wait_for, wait_until};

#[tokio::test]
async fn a_worktree_edit_publishes_a_snapshot_with_the_new_hunk() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("src/lib.rs", "fn main() {}\n").committed().build();
    let watcher = watcher(&repo).await?;
    let mut state = watcher.state_rx.clone();
    repo.write("src/lib.rs", "fn main() {}\nfn added() {}\n");
    let published = wait_for_snapshot(&mut state).await?;
    assert_eq!(added_lines(&published, "src/lib.rs"), vec!["fn added() {}"]);
    Ok(())
}

#[tokio::test]
async fn tracked_worktree_lock_files_are_not_filtered_as_metadata() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("Cargo.lock", "original\n").gitignore(&["*.lock"]).committed().build();
    repo.git(&["add", "--force", "Cargo.lock"]);
    repo.git(&["commit", "-m", "track lock file"]);
    let watcher = watcher(&repo).await?;
    let mut state = watcher.state_rx.clone();
    repo.write("Cargo.lock", "updated\n");
    let published = wait_for_snapshot(&mut state).await?;
    assert_eq!(added_lines(&published, "Cargo.lock"), vec!["updated"]);
    Ok(())
}

#[tokio::test]
async fn staging_is_observed_without_extra_notifications() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("src/lib.rs", "fn main() {}\n").committed().build();

    repo.write("src/lib.rs", "fn main() {}\nfn added() {}\n");
    let watcher = watcher(&repo).await?;
    repo.repository().await.apply(RepositoryAction::StagePaths(vec![RepoPath::new("src/lib.rs")?])).await?;

    let published = wait_for_snapshot(&mut watcher.state_rx.clone()).await?;
    assert_eq!(stage_state(&published, "src/lib.rs"), Some(StageState::Staged));
    assert_snapshot_unchanged(&mut watcher.state_rx.clone()).await;
    Ok(())
}

#[tokio::test]
async fn host_mutations_are_observed_through_filesystem_events() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("file.txt", "original\n").committed().build();
    repo.write("file.txt", "updated\n");

    let repository = repo.repository().await;
    let watcher = watcher(&repo).await?;
    let mut snapshots = watcher.state_rx.clone();
    repository.apply(RepositoryAction::StageAll).await?;
    let staged = wait_for_snapshot(&mut snapshots).await?;

    assert_eq!(stage_state(&staged, "file.txt"), Some(StageState::Staged));

    repository.apply(RepositoryAction::UnstageAll).await?;
    let unstaged = wait_for_snapshot(&mut snapshots).await?;

    assert_eq!(stage_state(&unstaged, "file.txt"), Some(StageState::Unstaged));

    repository
        .apply(RepositoryAction::Discard {
            path: RepoPath::new("file.txt")?,
            status: clankerdiff_core::FileStatus::Modified,
        })
        .await?;

    let discarded = wait_for_snapshot(&mut snapshots).await?;
    assert_eq!(discarded.files.len(), 0);

    repo.write("file.txt", "committed\n");
    wait_for_snapshot(&mut snapshots).await?;
    repository.apply(RepositoryAction::StageAll).await?;
    let staged = wait_for_snapshot(&mut snapshots).await?;

    assert_eq!(stage_state(&staged, "file.txt"), Some(StageState::Staged));

    repository.apply(RepositoryAction::Commit { message: "watched commit".into() }).await?;
    let committed = wait_for_snapshot(&mut snapshots).await?;
    assert_eq!(committed.files.len(), 0);
    Ok(())
}

#[tokio::test]
async fn ignored_edits_do_not_publish_or_hide_relevant_edits() -> TestResult {
    let repo = RepoFixtureBuilder::new()
        .file("src/lib.rs", "fn main() {}\n")
        .file("target/debug/existing.bin", "noise\n")
        .gitignore(&["target/"])
        .committed()
        .build();
    let watcher = watcher(&repo).await?;
    let mut state = watcher.state_rx.clone();
    for index in 0..5 {
        repo.write(&format!("target/debug/artifact-{index}.bin"), "noise\n");
    }
    assert_snapshot_unchanged(&mut state).await;
    repo.write(".git/index.lock", "scratch");
    assert_snapshot_unchanged(&mut state).await;
    repo.remove(".git/index.lock");
    repo.write("target/debug/existing.bin", "more noise\n");
    repo.write("src/lib.rs", "fn main() {}\nfn added() {}\n");
    let published = wait_for_snapshot(&mut state).await?;
    assert_eq!(added_lines(&published, "src/lib.rs"), vec!["fn added() {}"]);
    Ok(())
}

#[tokio::test]
async fn changing_the_scope_republishes_for_the_new_scope() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("src/lib.rs", "fn main() {}\n").committed().build();
    repo.write("src/lib.rs", "fn main() {}\nfn staged() {}\n");
    repo.git(&["add", "src/lib.rs"]);
    repo.write("src/lib.rs", "fn main() {}\nfn staged() {}\nfn unstaged() {}\n");
    let watcher = watcher(&repo).await?;
    let (result_tx, completion) = oneshot::channel();
    watcher.request_tx.send(RepositoryRequest::SetTarget { target: DiffScope::Staged.into(), result_tx }).await?;
    wait_for("scope acknowledgement", completion).await??;
    let published = healthy(&watcher.state_rx.borrow())?;
    assert_eq!(published.target.scope(), Some(DiffScope::Staged));
    assert!(watcher.state_rx.has_changed()?);
    assert_eq!(added_lines(&published, "src/lib.rs"), vec!["fn staged() {}"]);
    Ok(())
}

#[tokio::test]
async fn a_scope_only_change_notifies_but_repeated_scope_does_not() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("file.txt", "original\n").committed().build();
    let watcher = watcher(&repo).await?;
    let original = healthy(&watcher.state_rx.borrow())?;
    let (result_tx, completion) = oneshot::channel();
    watcher.request_tx.send(RepositoryRequest::SetTarget { target: DiffScope::Staged.into(), result_tx }).await?;
    wait_for("scope acknowledgement", completion).await??;
    let staged = healthy(&watcher.state_rx.borrow())?;
    assert_eq!(original.target.scope(), Some(DiffScope::Both));
    let mut updates = watcher.state_rx.clone();
    assert!(updates.has_changed()?);
    updates.borrow_and_update();
    assert_eq!(staged.target.scope(), Some(DiffScope::Staged));
    assert_eq!(original.files, staged.files);
    let (result_tx, completion) = oneshot::channel();
    watcher.request_tx.send(RepositoryRequest::SetTarget { target: DiffScope::Staged.into(), result_tx }).await?;
    wait_for("scope acknowledgement", completion).await??;
    assert!(!updates.has_changed()?);
    Ok(())
}

#[tokio::test]
async fn a_burst_of_edits_publishes_the_latest_contents_and_settles() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("file.txt", "original\n").committed().build();
    let watcher = watcher(&repo).await?;
    let mut snapshots = watcher.state_rx.clone();
    for index in 0..50 {
        repo.write("file.txt", format!("version {index}\n"));
    }
    let published = wait_for_snapshot(&mut snapshots).await?;
    assert_eq!(added_lines(&published, "file.txt"), vec!["version 49"]);
    assert_snapshot_unchanged(&mut snapshots).await;
    Ok(())
}

#[tokio::test]
async fn linked_worktree_index_head_and_shared_refs_are_watched() -> TestResult {
    let main = RepoFixtureBuilder::new().file("file.txt", "old\n").committed().build();
    let repo = main.linked_worktree("review");
    repo.write("file.txt", "new\n");
    let watcher = watcher(&repo).await?;
    let mut state = watcher.state_rx.clone();
    assert_eq!(stage_state(healthy(&state.borrow())?.as_ref(), "file.txt"), Some(StageState::Unstaged));
    repo.git(&["add", "file.txt"]);
    let staged = wait_for_snapshot(&mut state).await?;
    assert_eq!(stage_state(&staged, "file.txt"), Some(StageState::Staged));
    repo.git(&["commit", "-m", "linked change"]);
    let committed = wait_for_snapshot(&mut state).await?;
    assert_eq!(committed.files.len(), 0);
    main.git(&["branch", "saved-review", "review"]);
    main.git(&["update-ref", "refs/heads/review", "main"]);
    let reset = wait_for_snapshot(&mut state).await?;
    assert_eq!(stage_state(&reset, "file.txt"), Some(StageState::Staged));
    repo.git(&["symbolic-ref", "HEAD", "refs/heads/saved-review"]);
    let switched = wait_for_snapshot(&mut state).await?;
    assert_eq!(switched.files.len(), 0);
    Ok(())
}

#[tokio::test]
async fn background_recovery_publishes_success_even_with_unchanged_content() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("file.txt", "old\n").committed().build();
    let watcher = watcher(&repo).await?;
    let mut state = watcher.state_rx.clone();
    let original = healthy(&state.borrow())?;
    let index = std::fs::read(repo.root().join(".git/index"))?;
    repo.write(".git/index", "corrupt index");
    wait_for("background failure publication", async {
        loop {
            if state.borrow_and_update().error.is_some() {
                break;
            }
            state.changed().await?;
        }
        TestResult::Ok(())
    })
    .await?;
    let original_error = state.borrow().error_message();
    assert!(watcher.state_rx.clone().borrow().error.is_some());
    // The failed load keeps the last good snapshot in place.
    assert_eq!(state.borrow().snapshot, original);
    let (result_tx, completion) = oneshot::channel();
    watcher.request_tx.send(RepositoryRequest::SetTarget { target: DiffScope::Both.into(), result_tx }).await?;
    wait_for("repeated failure acknowledgement", completion).await?.expect_err("the index is still corrupt");
    assert_eq!(state.borrow().error_message(), original_error);
    assert!(!state.has_changed()?);
    repo.write(".git/index", index);
    wait_for("equal-content recovery notification", async {
        loop {
            state.changed().await?;
            if state.borrow_and_update().error.is_none() {
                break;
            }
        }
        TestResult::Ok(())
    })
    .await?;
    assert_eq!(healthy(&state.borrow())?, original);
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn changes_from_a_failed_mutation_are_observed() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("file.txt", "old\n").committed().build();
    repo.write("file.txt", "staged\n");
    repo.git(&["add", "file.txt"]);
    repo.write_executable(".git/hooks/pre-commit", "#!/bin/sh\nprintf 'hook changed\\n' > file.txt\nexit 1\n");
    let watcher = watcher(&repo).await?;
    let result = repo.repository().await.apply(RepositoryAction::Commit { message: "rejected by hook".into() }).await;
    assert!(result.is_err());
    let mut snapshots = watcher.state_rx.clone();
    wait_for("the failed hook's worktree edit", async {
        loop {
            let published = wait_for_snapshot(&mut snapshots).await?;
            if added_lines(&published, "file.txt").contains(&"hook changed".to_owned()) {
                return TestResult::Ok(());
            }
        }
    })
    .await?;
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn cancelling_a_host_owned_mutation_leaves_the_watcher_running() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("file.txt", "old\n").committed().build();
    repo.write("file.txt", "new\n");
    repo.git(&["add", "file.txt"]);
    repo.write_executable(".git/hooks/pre-commit", "#!/bin/sh\n: > .git/hook-started\ni=0\nwhile [ ! -f .git/hook-release ] && [ $i -lt 500 ]; do\n  sleep 0.01\n  i=$((i + 1))\ndone\n");
    let watcher = watcher(&repo).await?;
    let repository = repo.repository().await;
    let command = tokio::spawn(async move {
        repository.apply(RepositoryAction::Commit { message: "must be cancelled".into() }).await
    });
    wait_until("Git to enter the hook", || repo.root().join(".git/hook-started").exists()).await;
    command.abort();
    assert!(command.await.expect_err("the host task was cancelled").is_cancelled());
    repo.write("file.txt", "after cancellation\n");
    let published = wait_for_snapshot(&mut watcher.state_rx.clone()).await?;
    assert!(added_lines(&published, "file.txt").contains(&"after cancellation".to_owned()));
    repo.write(".git/hook-release", "");
    observe().await;
    let snapshot = repo.repository().await.snapshot(DiffScope::Staged).await?;
    assert!(!snapshot.files.is_empty(), "the cancelled commit must not finish after its owner is dropped");
    Ok(())
}

#[tokio::test]
async fn watched_snapshots_are_immutable_and_scope_requests_publish_before_acknowledging() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("file.txt", "old\n").committed().build();
    let repository = repo.repository().await;
    let watcher = watcher(&repo).await?;
    let mut snapshots = watcher.state_rx.clone();
    let original = healthy(&snapshots.borrow_and_update())?;
    for contents in ["first\n", "second\n", "third\n"] {
        repo.write("file.txt", contents);
        wait_for_snapshot(&mut snapshots).await?;
        assert_eq!(added_lines(healthy(&snapshots.borrow())?.as_ref(), "file.txt"), vec![contents.trim_end()]);
    }
    assert_eq!(original.files.len(), 0);
    assert!(!snapshots.has_changed()?);
    let published = healthy(&snapshots.borrow())?;
    let expected =
        DiffDocument { commits: published.commits.clone(), ..repository.snapshot_with_sources(DiffScope::Both).await? };
    assert_eq!(*published, expected);
    let (result_tx, completion) = oneshot::channel();
    watcher.request_tx.send(RepositoryRequest::SetTarget { target: DiffScope::Staged.into(), result_tx }).await?;
    wait_for("raw scope acknowledgement", completion).await??;
    assert_eq!(healthy(&snapshots.borrow())?.target.scope(), Some(DiffScope::Staged));
    assert_eq!(healthy(&snapshots.borrow())?.files.len(), 0);
    Ok(())
}

#[tokio::test]
async fn dropping_the_watcher_closes_queued_replies_and_channels() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("file.txt", "old\n").committed().build();
    let watcher = watcher(&repo).await?;
    let requests = watcher.request_tx.clone();
    let mut snapshots = watcher.state_rx.clone();
    let (result_tx, completion) = oneshot::channel();
    requests.send(RepositoryRequest::SetTarget { target: DiffScope::Staged.into(), result_tx }).await?;
    drop(watcher);
    wait_for("queued reply closure", completion)
        .await
        .expect_err("the stopped actor cannot acknowledge a scope change");
    wait_for("snapshot channel closure", snapshots.changed()).await.expect_err("the snapshot publisher must stop");
    let (result_tx, _completion) = oneshot::channel();
    requests
        .send(RepositoryRequest::SetTarget { target: DiffScope::Staged.into(), result_tx })
        .await
        .expect_err("a stopped watcher rejects requests");
    Ok(())
}

#[tokio::test]
async fn new_nested_directories_and_ignore_changes_are_observed() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("file.txt", "original\n").gitignore(&["generated/"]).committed().build();
    repo.write("generated/nested/file.txt", "hidden\n");
    let subscription = watcher(&repo).await?;
    let mut state = subscription.state_rx.clone();
    repo.write("new/deep/file.txt", "first\n");
    let snapshot = wait_for_snapshot(&mut state).await?;
    assert_eq!(added_lines(&snapshot, "new/deep/file.txt"), vec!["first"]);
    repo.write("new/deep/file.txt", "second\n");
    let snapshot = wait_for_snapshot(&mut state).await?;
    assert_eq!(added_lines(&snapshot, "new/deep/file.txt"), vec!["second"]);
    repo.write(".gitignore", "");
    let snapshot = wait_for_snapshot(&mut state).await?;
    assert_eq!(added_lines(&snapshot, "generated/nested/file.txt"), vec!["hidden"]);
    repo.write("generated/nested/file.txt", "visible\n");
    let snapshot = wait_for_snapshot(&mut state).await?;
    assert_eq!(added_lines(&snapshot, "generated/nested/file.txt"), vec!["visible"]);
    drop(subscription);
    assert!(wait_for("old subscription closed", state.changed()).await.is_err());
    let reopened = watcher(&repo).await?;
    repo.write("new/deep/file.txt", "reopened\n");
    let snapshot = wait_for_snapshot(&mut reopened.state_rx.clone()).await?;
    assert_eq!(added_lines(&snapshot, "new/deep/file.txt"), vec!["reopened"]);
    Ok(())
}

#[tokio::test]
async fn explicit_refresh_and_shutdown_still_work_after_the_file_watcher_closes() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("file.txt", "original\n").committed().build();
    let (watcher, notifications) =
        RepositoryWatcher::spawn_with_fake_watcher(repo.repository().await, DiffScope::Both, BaseSelection::Auto)
            .await?;
    drop(notifications);
    let mut state = watcher.state_rx.clone();
    repo.write("file.txt", "refreshed\n");
    assert_snapshot_unchanged(&mut state).await;
    wait_for("explicit refresh", watcher.handle().refresh(DiffScope::Both)).await?;
    let snapshot = wait_for_snapshot(&mut state).await?;
    assert_eq!(added_lines(&snapshot, "file.txt"), ["refreshed"]);
    wait_for("shutdown", watcher.shutdown()).await?;
    Ok(())
}

#[tokio::test]
async fn snapshots_carry_the_commit_stack_and_follow_new_commits() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("file.txt", "original\n").committed().build();
    repo.git(&["checkout", "-b", "feature"]);
    let first = repo.commit_file("file.txt", "first\n", "First");
    let watcher = watcher(&repo).await?;
    let mut commit_page = watcher.handle().subscribe(first).await?;
    assert_eq!(added_lines(healthy(&commit_page.borrow())?.as_ref(), "file.txt"), vec!["first"]);

    repo.commit_file("file.txt", "second\n", "Second");
    wait_for_commits(&mut watcher.state_rx.clone(), &["First", "Second"]).await;
    wait_for_commits(&mut commit_page, &["First", "Second"]).await;
    Ok(())
}

#[tokio::test]
async fn commits_made_after_the_session_starts_on_the_default_branch_are_listed() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("file.txt", "original\n").committed().build();
    let watcher = watcher(&repo).await?;
    repo.commit_file("file.txt", "on main\n", "On main");
    repo.git(&["checkout", "-b", "feature"]);
    repo.commit_file("file.txt", "on feature\n", "On feature");
    wait_for_commits(&mut watcher.state_rx.clone(), &["On main", "On feature"]).await;
    Ok(())
}

#[tokio::test]
async fn choosing_auto_again_redetects_the_default_without_reloading_files() -> TestResult {
    let repo = RepoFixtureBuilder::new().file("a", "original").committed().build();
    let watcher = RepositoryWatcher::spawn(
        repo.repository().await,
        DiffScope::Both,
        WatchOptions { debounce: Duration::from_secs(60), ..WatchOptions::default() },
    )
    .await?;
    let handle = watcher.handle();
    repo.commit_file("a", "new", "On main");
    handle.refresh(DiffScope::Both).await?;
    let before = healthy(&watcher.state_rx.borrow())?;
    assert_eq!(before.commits.as_ref().ok_or("anchored stack")?.commits.len(), 1);
    repo.write("a", "unobserved edit");
    handle.set_base(BaseSelection::Auto).await?;
    let after = healthy(&watcher.state_rx.borrow())?;
    assert_eq!(after.commits.as_ref().ok_or("redetected stack")?.commits, []);
    assert_eq!(before.files, after.files);
    handle.refresh(DiffScope::Both).await?;
    assert_ne!(healthy(&watcher.state_rx.borrow())?.files, before.files);
    Ok(())
}

fn options() -> WatchOptions {
    WatchOptions { debounce: Duration::from_millis(50), ..WatchOptions::default() }
}

async fn watcher(repo: &RepoFixture) -> TestResult<RepositoryWatcher> {
    Ok(RepositoryWatcher::spawn(repo.repository().await, DiffScope::Both, options()).await?)
}

fn added_lines(published: &DiffDocument, path: &str) -> Vec<String> {
    published
        .files
        .iter()
        .filter(|file| file.path.as_str() == path)
        .flat_map(|file| file.hunks.iter())
        .flat_map(|hunk| hunk.lines.iter())
        .filter(|line| line.new_line_no.is_some() && line.old_line_no.is_none())
        .map(|line| line.text.to_string())
        .collect()
}

async fn wait_for_commits(state: &mut watch::Receiver<RepositoryState>, subjects: &[&str]) {
    wait_until(&format!("the commit stack {subjects:?}"), || {
        let snapshot = &state.borrow_and_update().snapshot;
        snapshot.commits.iter().flat_map(|stack| &stack.commits).map(|commit| &commit.subject).eq(subjects)
    })
    .await;
}

fn stage_state(published: &DiffDocument, path: &str) -> Option<StageState> {
    published.files.iter().find(|file| file.path.as_str() == path).map(|file| file.staged)
}
