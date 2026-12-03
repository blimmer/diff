use super::FileWatcher;
use ignore::WalkBuilder;
use notify::{
    ErrorKind, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher,
    event::{CreateKind, Flag, ModifyKind, RenameMode},
};
use std::{
    collections::BTreeSet,
    future::Future,
    io,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    spawn,
    sync::{broadcast, broadcast::error::RecvError, mpsc},
    task::{JoinHandle, spawn_blocking},
    time::sleep,
};

const MAX_EVENTS: usize = 256;
const MAX_PATHS: usize = 1024;

#[derive(Debug)]
pub struct NotifyFileWatcher {
    rx: mpsc::Receiver<()>,
    task: JoinHandle<()>,
}

#[derive(Debug, thiserror::Error)]
pub enum FileWatchError {
    #[error("could not create filesystem watcher")]
    Create(#[source] notify::Error),
    #[error("could not watch {path}")]
    Watch {
        path: PathBuf,
        #[source]
        source: notify::Error,
    },
    #[error(transparent)]
    Walk(#[from] ignore::Error),
}

pub(crate) fn worktree_walk(root: impl AsRef<Path>) -> WalkBuilder {
    let mut walk = WalkBuilder::new(root);
    walk.hidden(false).ignore(false);
    walk
}

impl NotifyFileWatcher {
    pub fn new<T>(
        roots: impl IntoIterator<Item = PathBuf>,
        debounce: Duration,
        filter: impl FnMut(Vec<PathBuf>) -> T + Send + 'static,
    ) -> Result<Self, FileWatchError>
    where
        T: Future<Output = bool> + Send + 'static,
    {
        let walks = roots.into_iter().map(worktree_walk).collect();
        Self::with_walks(walks, debounce, filter)
    }

    pub(crate) fn with_walks<T>(
        walks: Vec<WalkBuilder>,
        debounce: Duration,
        filter: impl FnMut(Vec<PathBuf>) -> T + Send + 'static,
    ) -> Result<Self, FileWatchError>
    where
        T: Future<Output = bool> + Send + 'static,
    {
        let (events_tx, events_rx) = broadcast::channel(MAX_EVENTS);
        let watches = Watches::new(walks, events_tx)?;
        let (tx, rx) = mpsc::channel(1);
        Ok(Self { rx, task: spawn(process_events(tx, events_rx, watches, debounce, filter)) })
    }
}

impl FileWatcher for NotifyFileWatcher {
    async fn recv(&mut self) -> Option<()> {
        self.rx.recv().await
    }
}

impl Drop for NotifyFileWatcher {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Watches {
    walks: Vec<WalkBuilder>,
    events_tx: broadcast::Sender<Event>,
    watcher: RecommendedWatcher,
}

impl Watches {
    fn new(walks: Vec<WalkBuilder>, events_tx: broadcast::Sender<Event>) -> Result<Self, FileWatchError> {
        let watcher = watch_all(&walks, &events_tx)?;
        Ok(Self { walks, events_tx, watcher })
    }

    fn rebuild(mut self) -> Self {
        if let Ok(watcher) = watch_all(&self.walks, &self.events_tx) {
            self.watcher = watcher;
        }
        self
    }
}

fn watch_all(
    walks: &[WalkBuilder],
    events_tx: &broadcast::Sender<Event>,
) -> Result<RecommendedWatcher, FileWatchError> {
    let events_tx = events_tx.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        let event = event.unwrap_or_else(|_| Event::new(EventKind::Any).set_flag(Flag::Rescan));
        if !event.kind.is_access() {
            let _ = events_tx.send(event);
        }
    })
    .map_err(FileWatchError::Create)?;
    for entry in walks.iter().flat_map(WalkBuilder::build) {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error)
                if error.depth().is_some_and(|depth| depth > 0) && error.io_error().is_some_and(is_unavailable) =>
            {
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        let root = entry.depth() == 0;
        if root || entry.file_type().is_some_and(|kind| kind.is_dir()) {
            let path = entry.into_path();
            if let Err(source) = watcher.watch(&path, RecursiveMode::NonRecursive) {
                let unavailable = match &source.kind {
                    ErrorKind::PathNotFound => true,
                    ErrorKind::Io(error) => is_unavailable(error),
                    _ => false,
                };
                if root || !unavailable {
                    return Err(FileWatchError::Watch { path, source });
                }
            }
        }
    }
    Ok(watcher)
}

fn is_unavailable(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::PermissionDenied)
}

#[derive(Default)]
struct Batch {
    paths: BTreeSet<PathBuf>,
    rescan: bool,
    rewatch: bool,
}

impl Batch {
    fn push(&mut self, received: Result<Event, RecvError>) {
        let Ok(event) = received else {
            self.rescan = true;
            return;
        };
        if self.rescan {
            return;
        }
        if event.need_rescan() || event.paths.is_empty() {
            self.rescan = true;
            return;
        }
        self.rewatch |= needs_rewatch(&event);
        self.paths.extend(event.paths);
        self.rescan = self.paths.len() > MAX_PATHS;
    }
}

fn needs_rewatch(event: &Event) -> bool {
    let changes_ignore_rules = event
        .paths
        .iter()
        .any(|path| path.file_name().is_some_and(|name| name == ".gitignore" || name == "exclude" || name == "config"));
    changes_ignore_rules
        || match event.kind {
            EventKind::Modify(ModifyKind::Name(mode)) => {
                mode != RenameMode::From && event.paths.last().is_none_or(|path| !path.is_file())
            }
            EventKind::Create(CreateKind::File) | EventKind::Modify(_) => false,
            _ => true,
        }
}

async fn process_events<T>(
    tx: mpsc::Sender<()>,
    mut events_rx: broadcast::Receiver<Event>,
    mut watches: Watches,
    debounce: Duration,
    mut filter: impl FnMut(Vec<PathBuf>) -> T,
) where
    T: Future<Output = bool>,
{
    loop {
        let mut batch = Batch::default();
        batch.push(events_rx.recv().await);
        let deadline = sleep(debounce);
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                biased;
                () = &mut deadline => break,
                received = events_rx.recv() => batch.push(received),
            }
        }
        if batch.rescan || batch.rewatch {
            let Ok(rebuilt) = spawn_blocking(move || watches.rebuild()).await else { return };
            watches = rebuilt;
        }
        if batch.rescan || (!batch.paths.is_empty() && filter(batch.paths.into_iter().collect()).await) {
            let _ = tx.try_send(());
        }
    }
}
