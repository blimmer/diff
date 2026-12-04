use crate::uri::path_to_uri;
use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;
use lsp_types::{FileChangeType, FileEvent, FileSystemWatcher, GlobPattern, Uri, WatchKind};
use notify::event::{CreateKind, ModifyKind};
use notify::{Event, EventKind, PathOp, RecommendedWatcher, Watcher};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsStr;
use std::fs;
use std::future::pending;
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{Sleep, sleep};

const DEBOUNCE: Duration = Duration::from_millis(200);
const CLOSED_POLL: Duration = Duration::from_secs(1);

pub(crate) struct WatchedFiles {
    root: PathBuf,
    pub(crate) events: mpsc::UnboundedReceiver<Event>,
    pub(crate) debounce: Option<Pin<Box<Sleep>>>,
    registrations: HashMap<String, Vec<FileSystemWatcher>>,
    patterns: BTreeMap<String, WatchKind>,
    globs: GlobSet,
    kinds: Vec<WatchKind>,
    changes: BTreeMap<Uri, FileChangeType>,
    discovered: BTreeSet<Uri>,
}

pub(crate) struct WatchBatch {
    pub(crate) changes: Vec<FileEvent>,
    pub(crate) discovered: Vec<Uri>,
}

impl WatchedFiles {
    pub(crate) fn new(root: &Path) -> Self {
        let (tx, events) = mpsc::unbounded_channel();
        let watched = root.to_path_buf();
        thread::spawn(move || watch(&watched, &tx).inspect_err(|err| tracing::error!("File watcher failed: {err}")));
        Self {
            root: root.to_path_buf(),
            events,
            debounce: None,
            registrations: HashMap::new(),
            patterns: BTreeMap::new(),
            globs: GlobSet::empty(),
            kinds: Vec::new(),
            changes: BTreeMap::new(),
            discovered: BTreeSet::new(),
        }
    }

    pub(crate) fn register(&mut self, id: String, watchers: Vec<FileSystemWatcher>) {
        self.registrations.insert(id, watchers);
        self.rebuild();
    }

    pub(crate) fn unregister(&mut self, id: &str) {
        if self.registrations.remove(id).is_some() {
            self.rebuild();
        }
    }

    pub(crate) fn accumulate(&mut self, event: &Event) {
        for path in &event.paths {
            let relative = path.strip_prefix(&self.root).ok();
            let matches = self.globs.matches(relative.unwrap_or(path));
            let matches = if matches.is_empty() { self.globs.matches(path) } else { matches };
            if matches.is_empty() {
                if relative.is_some_and(|relative| tracks_implicitly(event.kind, relative, path))
                    && change_type(event.kind, WatchKind::all()).is_some()
                    && let Ok(uri) = path_to_uri(path)
                {
                    self.discovered.insert(uri);
                }
                continue;
            }
            let kinds = matches.iter().fold(WatchKind::empty(), |kinds, &index| kinds | self.kinds[index]);
            if let Some(change) = change_type(event.kind, kinds)
                && let Ok(uri) = path_to_uri(path)
            {
                self.changes.insert(uri, change);
            }
        }
        if !self.changes.is_empty() || !self.discovered.is_empty() {
            self.debounce = Some(Box::pin(sleep(DEBOUNCE)));
        }
    }

    pub(crate) fn ignores(&self, path: &Path) -> bool {
        path.strip_prefix(&self.root).is_ok_and(inside_ignored_directory)
    }

    pub(crate) fn take(&mut self) -> WatchBatch {
        self.debounce = None;
        let changes = std::mem::take(&mut self.changes).into_iter().map(|(uri, typ)| FileEvent { uri, typ }).collect();
        WatchBatch { changes, discovered: std::mem::take(&mut self.discovered).into_iter().collect() }
    }

    fn rebuild(&mut self) {
        let mut patterns = BTreeMap::new();
        for watcher in self.registrations.values().flatten() {
            let pattern = match &watcher.glob_pattern {
                GlobPattern::String(pattern) => pattern,
                GlobPattern::Relative(relative) => &relative.pattern,
            };
            *patterns.entry(pattern.clone()).or_insert(WatchKind::empty()) |= watcher.kind.unwrap_or(WatchKind::all());
        }
        if patterns == self.patterns {
            return;
        }
        let mut builder = GlobSetBuilder::new();
        self.kinds.clear();
        for (pattern, &kind) in &patterns {
            match Glob::new(pattern) {
                Ok(glob) => {
                    builder.add(glob);
                    self.kinds.push(kind);
                }
                Err(err) => tracing::warn!("Invalid glob pattern '{pattern}': {err}"),
            }
        }
        self.globs = builder.build().unwrap_or_else(|err| {
            tracing::error!("Failed to build glob set: {err}");
            GlobSet::empty()
        });
        self.patterns = patterns;
    }
}

pub(crate) fn walk(root: &Path) -> WalkBuilder {
    let mut walk = WalkBuilder::new(root);
    walk.standard_filters(false)
        .filter_entry(|entry| entry.depth() == 0 || !is_ignored_directory_name(entry.file_name()));
    walk
}

fn watch(root: &Path, events: &mpsc::UnboundedSender<Event>) -> notify::Result<()> {
    let (tx, received) = channel();
    let mut watcher = notify::recommended_watcher(tx)?;
    watch_tree(&mut watcher, root);
    while !events.is_closed() {
        let Ok(Ok(event)) = received.recv_timeout(CLOSED_POLL) else { continue };
        let created = event.paths.iter().filter(|path| {
            matches!(event.kind, EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_)))
                && fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
                && path.file_name().is_none_or(|name| !is_ignored_directory_name(name))
        });
        for directory in created.cloned().collect::<Vec<_>>() {
            watch_tree(&mut watcher, &directory);
            for entry in walk(&directory).build().filter_map(Result::ok).skip(1) {
                let _ = events.send(Event::new(EventKind::Create(CreateKind::Any)).add_path(entry.into_path()));
            }
        }
        let _ = events.send(event);
    }
    Ok(())
}

fn watch_tree(watcher: &mut RecommendedWatcher, root: &Path) {
    let directories =
        walk(root).build().filter_map(Result::ok).filter(|entry| entry.file_type().is_some_and(|kind| kind.is_dir()));
    let mut operations: Vec<_> = directories.map(|entry| PathOp::watch_non_recursive(entry.into_path())).collect();
    while let Err(err) = watcher.update_paths(operations) {
        tracing::debug!("Failed to watch {:?}: {}", err.origin, err.source);
        operations = err.remaining;
        if err.origin.is_none() {
            break;
        }
    }
}

pub(crate) async fn elapsed(debounce: &mut Option<Pin<Box<Sleep>>>) {
    match debounce {
        Some(timer) => timer.as_mut().await,
        None => pending().await,
    }
}

pub(crate) fn is_ignored_directory_name(name: &OsStr) -> bool {
    matches!(name.to_string_lossy().as_ref(), ".git" | "node_modules" | ".next" | "dist" | "build" | "target")
}

fn change_type(kind: EventKind, watched: WatchKind) -> Option<FileChangeType> {
    match kind {
        EventKind::Create(_) if watched.contains(WatchKind::Create) => Some(FileChangeType::CREATED),
        EventKind::Modify(_) if watched.contains(WatchKind::Change) => Some(FileChangeType::CHANGED),
        EventKind::Remove(_) if watched.contains(WatchKind::Delete) => Some(FileChangeType::DELETED),
        _ => None,
    }
}

fn tracks_implicitly(kind: EventKind, relative: &Path, absolute: &Path) -> bool {
    !inside_ignored_directory(relative) && (matches!(kind, EventKind::Remove(_)) || !absolute.is_dir())
}

fn inside_ignored_directory(relative: &Path) -> bool {
    relative
        .components()
        .any(|component| matches!(component, Component::Normal(name) if is_ignored_directory_name(name)))
}
