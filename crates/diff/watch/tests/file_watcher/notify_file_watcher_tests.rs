#[path = "../support/temp_dir_builder.rs"]
mod temp_dir_builder;

#[allow(dead_code)]
#[path = "../support/file_watcher_assertions.rs"]
mod file_watcher_assertions;
#[allow(dead_code)]
#[path = "../support/wait.rs"]
mod wait;

#[path = "../support/test_result.rs"]
mod test_result;

use clankerdiff_watch::file_watcher::{FileWatchError, NotifyFileWatcher};
use file_watcher_assertions::{assert_invalidated, assert_no_invalidation, wait_for_path};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{
    fs,
    future::pending,
    path::{Path, PathBuf},
    time::Duration,
};
use temp_dir_builder::TempDirBuilder;
use test_result::TestResult;
use tokio::{
    sync::{
        mpsc::{self, UnboundedReceiver},
        oneshot,
    },
    time::{interval, sleep},
};
use wait::wait_for;

#[tokio::test]
async fn filters_real_edits_and_observes_nested_overlapping_roots() -> TestResult {
    let (observed, mut batches) = mpsc::unbounded_channel();
    let directory = TempDirBuilder::new().entries([("nested", "")]).build()?;
    let root = directory.path().canonicalize()?;
    let mut watcher = NotifyFileWatcher::new(
        [root.clone(), root.join("nested"), root.clone()],
        Duration::from_millis(50),
        move |paths| {
            let is_watched = paths.iter().any(|path| path.extension().is_some_and(|ext| ext == "txt"));
            assert!(observed.send(paths).is_ok(), "batch receiver must remain open");
            async move { is_watched }
        },
    )?;

    fs::write(root.join("nested/ignored.bin"), "ignored")?;
    wait_for_path(&mut batches, &root.join("nested/ignored.bin")).await;
    assert_no_invalidation(&mut watcher).await;
    for index in 0..20 {
        fs::write(root.join("nested/wanted.txt"), format!("edit {index}"))?;
    }
    wait_for_path(&mut batches, &root.join("nested/wanted.txt")).await;
    assert_invalidated(&mut watcher).await;
    Ok(())
}

#[tokio::test]
async fn ignored_directories_never_reach_the_event_filter() -> TestResult {
    let directory = TempDirBuilder::new()
        .entries([
            (".git", ""),
            (".gitignore", "target/\n"),
            ("target/deep/file.txt", "ignored"),
            ("src/file.txt", "original"),
        ])
        .build()?;
    let root = directory.path().canonicalize()?;
    let mut watcher = NotifyFileWatcher::new([root.clone()], Duration::from_millis(50), |_| async { true })?;
    fs::write(root.join("target/deep/file.txt"), "noise")?;
    assert_no_invalidation(&mut watcher).await;
    fs::write(root.join("src/file.txt"), "changed")?;
    assert_invalidated(&mut watcher).await;
    Ok(())
}

#[tokio::test]
async fn an_overflow_during_a_slow_filter_still_invalidates() -> TestResult {
    let directory = TempDirBuilder::new().build()?;
    let root = directory.path().canonicalize()?;
    let (entered, ready) = oneshot::channel();
    let (release, gate) = oneshot::channel();
    let mut first = Some((entered, gate));
    let mut watcher = NotifyFileWatcher::new([root.clone()], Duration::from_millis(50), move |_| {
        let first = first.take();
        async move {
            if let Some((entered, gate)) = first {
                let _ = entered.send(());
                let _ = gate.await;
            }
            false
        }
    })?;
    fs::write(root.join("start.txt"), "start")?;
    wait_for("filter start", ready).await?;
    for index in 0..2000 {
        fs::write(root.join(format!("file-{index}.txt")), "changed")?;
    }
    release.send(()).map_err(|()| "filter stopped")?;
    assert_invalidated(&mut watcher).await;
    Ok(())
}

#[tokio::test]
async fn reading_files_does_not_invalidate() -> TestResult {
    let directory = TempDirBuilder::new().entries([("existing.txt", "content")]).build()?;

    let root = directory.path().canonicalize()?;
    let mut watcher = NotifyFileWatcher::new([root.clone()], Duration::from_millis(50), |_| async { true })?;

    for _ in 0..20 {
        assert_eq!(fs::read_to_string(root.join("existing.txt"))?, "content");
    }

    assert_no_invalidation(&mut watcher).await;
    Ok(())
}

#[tokio::test]
async fn rewatching_a_large_tree_does_not_invalidate_by_itself() -> TestResult {
    let directory = TempDirBuilder::new().entries((0..300).map(|index| (format!("dir-{index}"), ""))).build()?;
    let root = directory.path().canonicalize()?;
    let mut watcher = NotifyFileWatcher::new([root.clone()], Duration::from_millis(50), |_| async { false })?;
    fs::create_dir(root.join("new"))?;
    assert_no_invalidation(&mut watcher).await;
    Ok(())
}

#[tokio::test]
async fn directories_moved_into_the_tree_are_watched() -> TestResult {
    let outside = TempDirBuilder::new().entries([("moved/file.txt", "original")]).build()?;
    let directory = TempDirBuilder::new().build()?;
    let root = directory.path().canonicalize()?;
    let (mut watcher, mut batches) = observe_paths([root.clone()])?;
    fs::rename(outside.path().join("moved"), root.join("moved"))?;
    wait_for_path(&mut batches, &root.join("moved")).await;
    fs::write(root.join("moved/file.txt"), "changed")?;
    wait_for_path(&mut batches, &root.join("moved/file.txt")).await;
    assert_no_invalidation(&mut watcher).await;
    Ok(())
}

#[tokio::test]
async fn directories_vanishing_while_rewatching_do_not_stop_the_watcher() -> TestResult {
    let directory = TempDirBuilder::new()
        .entries([("watched", "")])
        .entries((0..50).map(|index| (format!("outside/{index}/nested"), "")))
        .build()?;
    let root = directory.path().join("watched").canonicalize()?;
    let outside = directory.path().join("outside");
    let inside = root.join("transient");
    let (_watcher, mut batches) = observe_paths([root.clone()])?;
    for _ in 0..20 {
        fs::rename(&outside, &inside)?;
        sleep(Duration::from_millis(10)).await;
        fs::rename(&inside, &outside)?;
        sleep(Duration::from_millis(10)).await;
    }
    assert_new_directory_watched(&root, &mut batches).await
}

#[cfg(unix)]
#[tokio::test]
async fn unreadable_directories_do_not_stop_the_watcher() -> TestResult {
    let directory = TempDirBuilder::new().entries([("locked", "")]).build()?;
    let root = directory.path().canonicalize()?;
    let (_watcher, mut batches) = observe_paths([root.clone()])?;
    let locked = root.join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
    assert_new_directory_watched(&root, &mut batches).await?;
    fs::remove_dir(locked)?;
    Ok(())
}

#[tokio::test]
async fn a_missing_root_rejects_new_watches_but_preserves_existing_ones() -> TestResult {
    let directory = TempDirBuilder::new().entries([("keep/nested", ""), ("remove", "")]).build()?;
    let root = directory.path().canonicalize()?;
    let roots = [root.join("keep"), root.join("remove")];
    let (_watcher, mut batches) = observe_paths(roots.clone())?;
    fs::remove_dir(&roots[1])?;
    assert!(observe_paths(roots.clone()).is_err());
    let new = roots[0].join("new");
    fs::create_dir(&new)?;
    wait_for_path(&mut batches, &new).await;
    let file = roots[0].join("nested/file.txt");
    fs::write(&file, "changed")?;
    wait_for_path(&mut batches, &file).await;
    Ok(())
}

#[tokio::test]
async fn dropping_watcher_cancels_the_callers_in_flight_filter() -> TestResult {
    let (entered, ready) = oneshot::channel();
    let (lifetime, cancelled) = oneshot::channel::<()>();
    let mut guards = Some((entered, lifetime));
    let directory = TempDirBuilder::new().build()?;
    let root = directory.path().canonicalize()?;
    let watcher = NotifyFileWatcher::new([root.clone()], Duration::from_millis(50), move |_| {
        let (entered, lifetime) = guards.take().expect("first filter never completes");
        async move {
            let _guard = lifetime;
            let _ = entered.send(());
            pending::<bool>().await
        }
    })?;
    fs::write(root.join("edit.txt"), "changed")?;
    wait_for("filter start", ready).await?;
    drop(watcher);
    assert!(wait_for("filter cancellation", cancelled).await.is_err());
    Ok(())
}

fn observe_paths(
    roots: impl IntoIterator<Item = PathBuf>,
) -> Result<(NotifyFileWatcher, UnboundedReceiver<Vec<PathBuf>>), FileWatchError> {
    let (observed, batches) = mpsc::unbounded_channel();
    let watcher = NotifyFileWatcher::new(roots, Duration::from_millis(50), move |paths| {
        let _ = observed.send(paths);
        async { false }
    })?;
    Ok((watcher, batches))
}

async fn assert_new_directory_watched(root: &Path, batches: &mut UnboundedReceiver<Vec<PathBuf>>) -> TestResult {
    let directory = root.join("after");
    fs::create_dir(&directory)?;
    let file = directory.join("file.txt");
    let observed = wait_for_path(batches, &file);
    tokio::pin!(observed);
    let mut edits = interval(Duration::from_millis(100));
    loop {
        tokio::select! {
            () = &mut observed => return Ok(()),
            _ = edits.tick() => fs::write(&file, "changed")?,
        }
    }
}
