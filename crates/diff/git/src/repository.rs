//! Concrete native Git repository service.

use crate::{GitError, command, command::CatFileBatch, path};
use clankerdiff_core::{
    CommitId, CommitStack, CommitSummary, DiffDocument, DiffScope, DiffSide, FileDiff, FileStatus, Fingerprint,
    LineStat, RepoPath, RepositoryAction, ReviewTarget, SourceDocument, SourceResult, SourceUnavailable, UntrackedFile,
    parse_porcelain_v1_z,
};
use std::{
    collections::{HashMap, HashSet},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{fs::File, io::AsyncReadExt, time::sleep};

const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const STATUS_ARGS: [&str; 5] = ["--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=all"];
pub use clankerdiff_core::MAX_SOURCE_FILE_BYTES;
pub const MAX_SOURCE_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_UNTRACKED_SNAPSHOT_BYTES: u64 = MAX_SOURCE_ARCHIVE_BYTES;
const BASE_REFS: [&str; 5] = [
    "refs/remotes/origin/HEAD",
    "refs/remotes/origin/main",
    "refs/remotes/origin/master",
    "refs/heads/main",
    "refs/heads/master",
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    Empty,
    Revision(String),
    Index,
    Worktree,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ResolvedContentLocation {
    Absent,
    Blob(String),
    Worktree(RepoPath),
    Unavailable(SourceUnavailable),
}

enum Bounded {
    Content(Vec<u8>),
    TooLarge(u64),
}

#[derive(Debug, Clone, Copy)]
enum BlobRecordKind {
    Tree,
    Index,
}

#[derive(Debug)]
struct SnapshotInput {
    sources: [Source; 2],
    diff: Vec<u8>,
    status: Vec<u8>,
    document: DiffDocument,
}

#[derive(Debug)]
struct CapturedSources {
    /// Old and new results for each file, in document order.
    sides: Vec<[SourceResult; 2]>,
    worktree_ids: HashMap<RepoPath, Fingerprint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewBase {
    pub commit: CommitId,
    pub branch: Option<String>,
}

impl ReviewBase {
    #[must_use]
    pub fn label(&self) -> &str {
        self.branch.as_deref().unwrap_or_else(|| self.commit.short())
    }
}

/// A discovered Git worktree and its native operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRepository {
    root: PathBuf,
}

impl GitRepository {
    pub async fn apply(&self, action: RepositoryAction) -> Result<(), GitError> {
        match action {
            RepositoryAction::StagePaths(paths) => self.stage(&paths).await,
            RepositoryAction::UnstagePaths(paths) => self.unstage(&paths).await,
            RepositoryAction::StageAll => self.stage_all().await,
            RepositoryAction::UnstageAll => self.unstage_all().await,
            RepositoryAction::Commit { message } => self.commit(&message).await,
            RepositoryAction::Discard { path, status } => self.discard(&path, status).await,
        }
    }

    pub async fn discover(path: impl AsRef<Path>) -> Result<Self, GitError> {
        let candidate = path.as_ref();
        let output = match command::run(candidate, "discover repository", ["rev-parse", "--show-toplevel"]).await {
            Ok(output) => output,
            Err(GitError::CommandFailed { .. }) => return Err(GitError::NotRepository),
            Err(error) => return Err(error),
        };
        let root = parse_root(&output.stdout)?;
        let root =
            tokio::fs::canonicalize(&root).await.map_err(|source| GitError::Io { path: root.clone(), source })?;
        Ok(Self { root })
    }

    /// Returns the canonical worktree root.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub async fn metadata_directories(&self) -> Result<Vec<PathBuf>, GitError> {
        let mut directories = Vec::new();
        for argument in ["--git-dir", "--git-common-dir"] {
            let output = command::run(
                &self.root,
                "resolve Git metadata directory",
                ["rev-parse", "--path-format=absolute", argument],
            )
            .await?;
            let path = parse_root(&output.stdout)?;
            let directory = tokio::fs::canonicalize(&path).await.map_err(|source| GitError::Io { path, source })?;
            if !directories.contains(&directory) {
                directories.push(directory);
            }
        }
        Ok(directories)
    }

    pub async fn snapshot(&self, target: impl Into<ReviewTarget>) -> Result<DiffDocument, GitError> {
        Ok(self.load_snapshot_input(&target.into()).await?.document)
    }

    pub async fn snapshot_with_sources(&self, target: impl Into<ReviewTarget>) -> Result<DiffDocument, GitError> {
        let target = target.into();
        let mut retries = 0;
        let mut delay = Duration::from_millis(250);
        loop {
            match self.try_snapshot_with_sources(target.clone()).await {
                Err(GitError::UnstableSnapshot) if retries < 5 => {
                    retries += 1;
                    sleep(delay).await;
                    delay = delay.saturating_mul(2).min(Duration::from_secs(2));
                }
                result => return result,
            }
        }
    }

    pub async fn try_snapshot_with_sources(&self, target: impl Into<ReviewTarget>) -> Result<DiffDocument, GitError> {
        let target = target.into();
        for _ in 0..2 {
            let initial = self.load_snapshot_input(&target).await?;
            let initial_locations = self.resolve_content_locations(&initial).await;
            let captured = match self.capture_sources(&initial.document, &initial_locations).await {
                Ok(captured) => captured,
                Err(GitError::UnstableSnapshot) => continue,
                Err(error) => return Err(error),
            };
            let stable = match target {
                ReviewTarget::Commit(_) => true,
                ReviewTarget::WorkingTree(_) => {
                    let final_input = self.load_snapshot_input(&target).await?;
                    let final_locations = self.resolve_content_locations(&final_input).await;
                    let metadata_stable = initial.sources == final_input.sources
                        && initial.diff == final_input.diff
                        && initial.status == final_input.status
                        && initial.document == final_input.document
                        && initial_locations == final_locations;
                    metadata_stable && self.worktrees_match(&captured.worktree_ids).await
                }
            };
            if stable {
                let mut document = initial.document;
                document.files = document
                    .files
                    .into_iter()
                    .zip(captured.sides)
                    .map(|(file, [old, new])| file.with_sources(old, new))
                    .collect();
                return Ok(document);
            }
        }
        Err(GitError::UnstableSnapshot)
    }

    pub async fn review_base(&self, previous: Option<ReviewBase>) -> Result<Option<ReviewBase>, GitError> {
        let default_branch = self.default_branch().await?;
        let anchors = previous
            .map(|base| (base.commit.to_string(), base.branch))
            .into_iter()
            .chain(default_branch.map(|(reference, name)| (reference.to_owned(), Some(name))))
            .chain([("HEAD".to_owned(), None)]);
        for (anchor, branch) in anchors {
            if let Some(commit) = self.merge_base(&anchor, "HEAD").await? {
                return Ok(Some(ReviewBase { commit, branch }));
            }
        }
        Ok(None)
    }

    pub async fn commit_stack(&self, base: &ReviewBase) -> Result<Option<CommitStack>, GitError> {
        let range = format!("{}..HEAD", base.commit);
        let log = command::run(
            &self.root,
            "list branch commits",
            [
                "log",
                "--reverse",
                "--first-parent",
                "--numstat",
                "--format=%x1e%H%x1f%ct%x1f%s%x1f%b%x1d",
                "--max-count=200",
                &range,
                "--",
            ],
        )
        .await;
        match log {
            Ok(log) => {
                Ok(Some(CommitStack { base_ref: base.label().to_owned(), commits: parse_commit_log(&log.stdout)? }))
            }
            Err(GitError::CommandFailed { .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn default_branch(&self) -> Result<Option<(&'static str, String)>, GitError> {
        let format = "--format=%(refname)%09%(if)%(symref)%(then)%(symref:short)%(else)%(refname:short)%(end)";
        let output =
            command::run(&self.root, "resolve base branch", ["for-each-ref", format].into_iter().chain(BASE_REFS))
                .await?;
        let output = String::from_utf8_lossy(&output.stdout);
        let found = output.lines().filter_map(|line| line.split_once('\t')).collect::<HashMap<_, _>>();
        Ok(BASE_REFS.iter().find_map(|candidate| found.get(candidate).map(|name| (*candidate, (*name).to_owned()))))
    }

    async fn merge_base(&self, left: &str, right: &str) -> Result<Option<CommitId>, GitError> {
        match command::run(&self.root, "resolve merge base", ["merge-base", left, right]).await {
            Ok(output) => Ok(Some(parse_commit_id(&output.stdout)?)),
            Err(GitError::CommandFailed { .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn sources(&self, target: &ReviewTarget) -> Result<[Source; 2], GitError> {
        Ok(match target {
            ReviewTarget::WorkingTree(DiffScope::Unstaged) => [Source::Index, Source::Worktree],
            ReviewTarget::WorkingTree(DiffScope::Staged) => {
                [self.revision_or_empty("HEAD".to_owned()).await?, Source::Index]
            }
            ReviewTarget::WorkingTree(DiffScope::Both) => {
                [self.revision_or_empty("HEAD".to_owned()).await?, Source::Worktree]
            }
            ReviewTarget::Commit(id) => {
                [self.revision_or_empty(format!("{id}^1")).await?, Source::Revision(id.to_string())]
            }
        })
    }

    async fn revision_or_empty(&self, revision: String) -> Result<Source, GitError> {
        Ok(if self.resolves(&revision).await? { Source::Revision(revision) } else { Source::Empty })
    }

    async fn load_snapshot_input(&self, target: &ReviewTarget) -> Result<SnapshotInput, GitError> {
        let sources = self.sources(target).await?;
        let diff = command::run(&self.root, "load diff", Self::diff_args(&sources)).await?.stdout;
        let repo_root = self.root.to_str().ok_or(GitError::UnsupportedRepositoryPath)?;
        let (status, document) = match target {
            ReviewTarget::Commit(id) => (Vec::new(), DiffDocument::from_commit_diff(repo_root, id.clone(), &diff)?),
            ReviewTarget::WorkingTree(scope) => {
                let status = command::run(&self.root, "load status", STATUS_ARGS).await?.stdout;
                let untracked = if *scope == DiffScope::Staged { Vec::new() } else { self.read_untracked().await? };
                let document =
                    DiffDocument::from_git_outputs_with_untracked(repo_root, &diff, &status, *scope, &untracked)?;
                (status, document)
            }
        };
        Ok(SnapshotInput { sources, diff, status, document })
    }

    /// Resolves where each file's old and new versions live, in document order.
    async fn resolve_content_locations(&self, input: &SnapshotInput) -> Vec<[ResolvedContentLocation; 2]> {
        let document = &input.document;
        if document.files.is_empty() {
            return Vec::new();
        }
        let mut blobs = Vec::with_capacity(2);
        for source in &input.sources {
            let resolved = match source {
                Source::Revision(revision) => self.resolve_tree_blobs(revision, document).await,
                Source::Index => self.resolve_index_blobs().await,
                Source::Empty | Source::Worktree => {
                    blobs.push(None);
                    continue;
                }
            };
            blobs.push(Some(resolved.map_err(source_error)));
        }
        document
            .files
            .iter()
            .map(|file| {
                [DiffSide::Old, DiffSide::New].map(|side| {
                    let index = usize::from(side == DiffSide::New);
                    let path = file.path_for_side(side);
                    match (&input.sources[index], &blobs[index]) {
                        _ if !has_side(file, side) => ResolvedContentLocation::Absent,
                        (Source::Worktree, _) => ResolvedContentLocation::Worktree(path.clone()),
                        (_, Some(blobs)) => resolve_blob(blobs, path),
                        (_, None) => ResolvedContentLocation::Absent,
                    }
                })
            })
            .collect()
    }

    async fn capture_sources(
        &self,
        document: &DiffDocument,
        locations: &[[ResolvedContentLocation; 2]],
    ) -> Result<CapturedSources, GitError> {
        let mut sides = Vec::with_capacity(document.files.len());
        let mut worktree_ids = HashMap::new();
        let mut loaded = 0_u64;
        let mut blobs =
            if locations.iter().flatten().any(|location| matches!(location, ResolvedContentLocation::Blob(_))) {
                Some(CatFileBatch::start(&self.root)?)
            } else {
                None
            };
        for (file, file_locations) in document.files.iter().zip(locations) {
            let mut results = Vec::with_capacity(2);
            for location in file_locations {
                let (result, exact_id) = if file.binary {
                    (Err(SourceUnavailable::Binary), None)
                } else {
                    self.capture_location(location, &mut loaded, blobs.as_mut()).await
                };
                if let (ResolvedContentLocation::Worktree(path), Some(exact_id)) = (location, exact_id) {
                    worktree_ids.insert(path.clone(), exact_id);
                }
                results.push(result);
            }
            let [old, new] =
                <[SourceResult; 2]>::try_from(results).unwrap_or_else(|_| unreachable!("two sides per file"));
            sides.push([old, new]);
        }
        Ok(CapturedSources { sides, worktree_ids })
    }

    async fn capture_location(
        &self,
        location: &ResolvedContentLocation,
        loaded: &mut u64,
        blobs: Option<&mut CatFileBatch>,
    ) -> (SourceResult, Option<Fingerprint>) {
        let bytes = match location {
            ResolvedContentLocation::Absent => return (Err(SourceUnavailable::Absent), None),
            ResolvedContentLocation::Unavailable(reason) => return (Err(reason.clone()), None),
            ResolvedContentLocation::Blob(oid) => {
                let Some(blobs) = blobs else {
                    return (Err(SourceUnavailable::Error("source blob reader was not initialized".to_owned())), None);
                };
                match blobs.read_blob(oid, MAX_SOURCE_FILE_BYTES).await {
                    Ok(Ok(bytes)) => bytes,
                    Ok(Err(bytes)) => {
                        return (Err(SourceUnavailable::TooLarge { bytes }), None);
                    }
                    Err(error) => return (Err(source_error(error)), None),
                }
            }
            ResolvedContentLocation::Worktree(path) => match self.read_bounded_worktree(path).await {
                Ok(bytes) => bytes,
                Err(error) => return (Err(source_error(error)), None),
            },
        };
        let exact_id =
            matches!(location, ResolvedContentLocation::Worktree(_)).then(|| Fingerprint::of([bytes.as_slice()]));
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if size > MAX_SOURCE_FILE_BYTES {
            return (Err(SourceUnavailable::TooLarge { bytes: size }), exact_id);
        }
        let text = match source_text(bytes) {
            Ok(text) => text,
            Err(reason) => return (Err(reason), exact_id),
        };
        if loaded.saturating_add(size) > MAX_SOURCE_ARCHIVE_BYTES {
            return (Err(SourceUnavailable::SnapshotBudgetExceeded), exact_id);
        }
        let source = match SourceDocument::new(&text) {
            Ok(source) => Arc::new(source),
            Err(reason) => return (Err(reason), exact_id),
        };
        *loaded = loaded.saturating_add(size);
        (Ok(source), exact_id)
    }

    pub async fn read_worktree_source(&self, path: &RepoPath) -> SourceResult {
        source_document(self.read_bounded_worktree(path).await.map_err(source_error)?)
    }

    pub async fn worktree_files(&self) -> Result<Vec<RepoPath>, GitError> {
        let (listed, deleted) = tokio::try_join!(
            command::run(
                &self.root,
                "list worktree files",
                ["ls-files", "-z", "--cached", "--others", "--exclude-standard"]
            ),
            command::run(&self.root, "list deleted files", ["ls-files", "-z", "--deleted"]),
        )?;
        let deleted: HashSet<&[u8]> = deleted.stdout.split(|byte| *byte == 0).collect();
        let mut files: Vec<RepoPath> = listed
            .stdout
            .split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty() && !deleted.contains(entry))
            .filter_map(|entry| str::from_utf8(entry).ok())
            .filter_map(|entry| RepoPath::new(entry).ok())
            .collect();
        files.sort_unstable();
        files.dedup();
        Ok(files)
    }

    async fn worktrees_match(&self, expected: &HashMap<RepoPath, Fingerprint>) -> bool {
        for (path, expected_id) in expected {
            let Ok(bytes) = self.read_bounded_worktree(path).await else {
                return false;
            };
            if Fingerprint::of([bytes.as_slice()]) != *expected_id {
                return false;
            }
        }
        true
    }

    async fn resolve_tree_blobs(
        &self,
        revision: &str,
        document: &DiffDocument,
    ) -> Result<HashMap<RepoPath, String>, GitError> {
        let mut paths = document
            .files
            .iter()
            .flat_map(|file| [file.path.as_str(), file.path_for_side(DiffSide::Old).as_str()])
            .map(str::to_owned)
            .collect::<Vec<_>>();
        paths.sort_unstable();
        paths.dedup();
        let mut args =
            vec!["ls-tree".to_owned(), "-r".to_owned(), "-z".to_owned(), revision.to_owned(), "--".to_owned()];
        args.extend(paths);
        let output = command::run(&self.root, "resolve tree sources", args).await?;
        Ok(parse_blob_records(&output.stdout, BlobRecordKind::Tree))
    }

    async fn resolve_index_blobs(&self) -> Result<HashMap<RepoPath, String>, GitError> {
        let output = command::run(&self.root, "resolve index sources", ["ls-files", "--stage", "-z"]).await?;
        Ok(parse_blob_records(&output.stdout, BlobRecordKind::Index))
    }

    async fn read_bounded_worktree(&self, path: &RepoPath) -> Result<Vec<u8>, GitError> {
        match self.read_worktree_bytes(path).await? {
            Bounded::Content(bytes) => Ok(bytes),
            Bounded::TooLarge(bytes) => Err(GitError::SourceTooLarge { bytes }),
        }
    }

    async fn read_worktree_bytes(&self, path: &RepoPath) -> Result<Bounded, GitError> {
        let joined = path::lexical_path(&self.root, path)?;
        let metadata = tokio::fs::symlink_metadata(&joined)
            .await
            .map_err(|source| GitError::Io { path: joined.clone(), source })?;
        if metadata.file_type().is_symlink() {
            let target = tokio::fs::read_link(&joined).await.map_err(|source| GitError::Io { path: joined, source })?;
            return target
                .to_str()
                .map(|target| Bounded::Content(target.as_bytes().to_vec()))
                .ok_or(GitError::UnsupportedRepositoryPath);
        }
        let host_path = path::readable_path(&self.root, path).await?;
        read_bounded(&host_path).await.map_err(|source| GitError::Io { path: host_path, source })
    }

    pub async fn ignored_paths(&self, relative: &[String]) -> Result<HashSet<String>, GitError> {
        if relative.is_empty() {
            return Ok(HashSet::new());
        }
        let mut stdin = Vec::new();
        for path in relative {
            stdin.extend_from_slice(path.as_bytes());
            stdin.push(0);
        }
        let output = command::run_with_stdin(
            &self.root,
            "check ignored paths",
            ["check-ignore", "-z", "--stdin"],
            &stdin,
            &[0, 1],
        )
        .await?;
        Ok(output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty())
            .map(|entry| String::from_utf8_lossy(entry).into_owned())
            .collect())
    }

    /// Stages selected paths. An empty slice is a no-op.
    ///
    /// # Errors
    ///
    /// Returns an error when a path is invalid or Git cannot stage it.
    async fn stage(&self, paths: &[RepoPath]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        let paths = self.mutation_paths(paths).await?;
        let mut args = vec!["--literal-pathspecs", "ls-files", "--cached", "-z", "--"];
        args.extend(paths.iter().map(RepoPath::as_str));
        let output = command::run(&self.root, "resolve staged paths", args).await?;
        let mut tracked = HashSet::new();
        for entry in output.stdout.split(|byte| *byte == 0).filter(|entry| !entry.is_empty()) {
            tracked.insert(entry);
            for (index, byte) in entry.iter().enumerate() {
                if *byte == b'/' {
                    tracked.insert(&entry[..index]);
                }
            }
        }
        let mut actionable = Vec::new();
        for path in paths {
            if tracked.contains(path.as_str().as_bytes()) {
                actionable.push(path);
                continue;
            }
            let joined = path::lexical_path(&self.root, &path)?;
            match tokio::fs::symlink_metadata(&joined).await {
                Ok(_) => actionable.push(path),
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(source) => {
                    return Err(GitError::Io { path: joined, source });
                }
            }
        }
        self.run_paths("stage paths", &["add"], &actionable).await
    }

    /// Unstages selected paths while preserving their worktree contents.
    /// An empty slice is a no-op.
    ///
    /// # Errors
    ///
    /// Returns an error when a path is invalid or Git cannot update the index.
    async fn unstage(&self, paths: &[RepoPath]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        let paths = self.mutation_paths(paths).await?;
        if self.has_head().await? {
            self.run_paths("unstage paths", &["reset", "--quiet", "HEAD"], &paths).await
        } else {
            self.run_paths("unstage paths", &["rm", "--cached", "-f", "--quiet", "--ignore-unmatch"], &paths).await
        }
    }

    /// Stages all tracked, untracked, and deleted paths.
    ///
    /// # Errors
    ///
    /// Returns an error when Git cannot update the index.
    async fn stage_all(&self) -> Result<(), GitError> {
        command::run(&self.root, "stage all", ["add", "-A", "--"]).await.map(drop)
    }

    /// Unstages the complete index while preserving worktree contents.
    ///
    /// # Errors
    ///
    /// Returns an error when Git cannot update the index.
    async fn unstage_all(&self) -> Result<(), GitError> {
        let args: &[&str] = if self.has_head().await? {
            &["reset", "--quiet", "HEAD", "--"]
        } else {
            &["rm", "--cached", "-r", "-f", "--quiet", "--ignore-unmatch", "--", "."]
        };
        command::run(&self.root, "unstage all", args).await.map(drop)
    }

    /// Commits the current index with the supplied non-empty message.
    ///
    /// # Errors
    ///
    /// Returns [`GitError::EmptyCommitMessage`] for a blank message, or an
    /// execution error when Git cannot create the commit.
    async fn commit(&self, message: &str) -> Result<(), GitError> {
        if message.trim().is_empty() {
            return Err(GitError::EmptyCommitMessage);
        }
        command::run(&self.root, "commit", ["commit", "-m", message]).await.map(drop)
    }

    /// Discards all staged and unstaged changes for one path.
    ///
    /// Untracked paths are removed with `git clean`; tracked paths are restored
    /// from `HEAD`. In an unborn repository an added path is removed from the
    /// index and worktree.
    ///
    /// # Errors
    ///
    /// Returns an error when the path is invalid, status metadata cannot be
    /// parsed, or Git cannot restore or remove the path.
    async fn discard(&self, path: &RepoPath, status: FileStatus) -> Result<(), GitError> {
        path::lexical_path(&self.root, path)?;
        if status == FileStatus::Untracked {
            return self.run_paths("discard untracked path", &["clean", "-f"], std::slice::from_ref(path)).await;
        }
        if !self.has_head().await? {
            if status != FileStatus::Added {
                return Err(GitError::CommandFailed {
                    operation: "discard path",
                    status: None,
                    stderr: "cannot restore a tracked path in a repository without HEAD".to_owned(),
                });
            }
            self.run_paths(
                "discard added path",
                &["rm", "--cached", "-f", "--ignore-unmatch"],
                std::slice::from_ref(path),
            )
            .await?;
            return self.run_paths("discard added path", &["clean", "-f"], std::slice::from_ref(path)).await;
        }
        let mut restore_paths = vec![path.clone()];
        if status == FileStatus::Renamed {
            let output = command::run(&self.root, "resolve renamed path", STATUS_ARGS).await?;
            if let Some(old_path) = parse_porcelain_v1_z(&output.stdout)?
                .into_iter()
                .find(|entry| entry.path == *path)
                .and_then(|entry| entry.old_path)
            {
                restore_paths.push(old_path);
            }
        }
        self.run_paths("discard path", &["restore", "--source=HEAD", "--staged", "--worktree"], &restore_paths).await
    }

    async fn read_untracked(&self) -> Result<Vec<UntrackedFile>, GitError> {
        let output = command::run(
            &self.root,
            "list untracked files",
            ["ls-files", "--others", "--exclude-standard", "-z", "--"],
        )
        .await?;
        let mut files = Vec::new();
        let mut loaded_bytes = 0_u64;
        for raw_path in output.stdout.split(|byte| *byte == 0).filter(|path| !path.is_empty()) {
            let text = std::str::from_utf8(raw_path).map_err(clankerdiff_core::DiffError::UnsupportedPathEncoding)?;
            let path = RepoPath::new(text)?;
            let captured = self.read_worktree_bytes(&path).await?;
            let (contents, size) = match captured {
                Bounded::Content(contents) => {
                    let size = u64::try_from(contents.len()).unwrap_or(u64::MAX);
                    if loaded_bytes.saturating_add(size) > MAX_UNTRACKED_SNAPSHOT_BYTES {
                        (Vec::new(), size)
                    } else {
                        loaded_bytes = loaded_bytes.saturating_add(size);
                        (contents, size)
                    }
                }
                Bounded::TooLarge(size) => (Vec::new(), size),
            };
            let omitted = contents.is_empty() && size != 0;
            files.push(UntrackedFile { path, contents, omitted_bytes: omitted.then_some(size) });
        }
        Ok(files)
    }

    async fn has_head(&self) -> Result<bool, GitError> {
        self.resolves("HEAD").await
    }

    async fn resolves(&self, revision: &str) -> Result<bool, GitError> {
        match command::run(&self.root, "resolve revision", ["rev-parse", "--verify", "--quiet", revision]).await {
            Ok(_) => Ok(true),
            Err(GitError::CommandFailed { status: Some(1), .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn diff_args(sources: &[Source; 2]) -> Vec<String> {
        // Diff has its own stat-cache refresh setting, independent of status.
        let mut args = [
            "-c",
            "diff.autoRefreshIndex=false",
            "diff",
            "--no-ext-diff",
            "--no-color",
            "--find-renames",
            "--find-copies",
            "--find-copies-harder",
        ]
        .map(str::to_owned)
        .to_vec();
        if sources[1] == Source::Index {
            args.push("--cached".to_owned());
        }
        args.extend(sources.iter().filter_map(|source| match source {
            Source::Empty => Some(EMPTY_TREE.to_owned()),
            Source::Revision(revision) => Some(revision.clone()),
            Source::Index | Source::Worktree => None,
        }));
        args.push("--".to_owned());
        args
    }

    async fn mutation_paths(&self, paths: &[RepoPath]) -> Result<Vec<RepoPath>, GitError> {
        for path in paths {
            path::lexical_path(&self.root, path)?;
        }
        let args = STATUS_ARGS.into_iter().chain(["--renames", "--untracked-files=no"]);
        let output = command::run(&self.root, "resolve selected paths", args).await?;
        let selected = paths.iter().collect::<HashSet<_>>();
        let mut seen = HashSet::new();
        let mut resolved = Vec::new();
        for path in paths {
            if seen.insert(path.clone()) {
                resolved.push(path.clone());
            }
        }
        for entry in parse_porcelain_v1_z(&output.stdout)? {
            if entry.index != Some('R') && entry.worktree != Some('R') {
                continue;
            }
            let Some(old_path) = entry.old_path else {
                continue;
            };
            if !selected.contains(&entry.path) && !selected.contains(&old_path) {
                continue;
            }
            for path in [entry.path, old_path] {
                if seen.insert(path.clone()) {
                    resolved.push(path);
                }
            }
        }
        Ok(resolved)
    }

    async fn run_paths<'a>(
        &self,
        operation: &'static str,
        prefix: &[&'a str],
        paths: &'a [RepoPath],
    ) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut args = vec!["--literal-pathspecs"];
        args.extend_from_slice(prefix);
        args.push("--");
        for path in paths {
            path::lexical_path(&self.root, path)?;
            args.push(path.as_str());
        }
        command::run(&self.root, operation, args).await.map(drop)
    }
}

fn has_side(file: &FileDiff, side: DiffSide) -> bool {
    match side {
        DiffSide::Old => !matches!(file.status, FileStatus::Added | FileStatus::Untracked),
        DiffSide::New => file.status != FileStatus::Deleted,
    }
}

fn parse_commit_log(output: &[u8]) -> Result<Vec<CommitSummary>, GitError> {
    output
        .split(|byte| *byte == 0x1e)
        .filter(|record| !record.is_empty())
        .map(|record| {
            let record = String::from_utf8_lossy(record);
            let (message, numstat) = record.split_once('\u{1d}').unwrap_or((&record, ""));
            let mut fields = message.splitn(4, '\u{1f}');
            let id = fields.next().unwrap_or_default();
            let committed_at = fields.next().and_then(|time| time.parse().ok());
            let subject = fields.next().unwrap_or_default().to_owned();
            let body = fields.next().unwrap_or_default().trim().to_owned();
            let stat = numstat.lines().filter_map(parse_numstat).fold(LineStat::default(), |stat, (added, deleted)| {
                LineStat { added: stat.added + added, deleted: stat.deleted + deleted, files: stat.files + 1 }
            });
            Ok(CommitSummary { id: CommitId::new(id)?, subject, body, stat: Some(stat), committed_at })
        })
        .collect()
}

fn parse_commit_id(stdout: &[u8]) -> Result<CommitId, GitError> {
    Ok(CommitId::new(String::from_utf8_lossy(stdout).trim())?)
}

fn parse_numstat(line: &str) -> Option<(usize, usize)> {
    let mut fields = line.split('\t');
    let added = fields.next()?;
    let deleted = fields.next()?;
    fields.next()?;
    Some((added.parse().unwrap_or(0), deleted.parse().unwrap_or(0)))
}

fn resolve_blob(
    blobs: &Result<HashMap<RepoPath, String>, SourceUnavailable>,
    path: &RepoPath,
) -> ResolvedContentLocation {
    match blobs {
        Ok(blobs) => blobs.get(path).cloned().map_or(ResolvedContentLocation::Absent, ResolvedContentLocation::Blob),
        Err(reason) => ResolvedContentLocation::Unavailable(reason.clone()),
    }
}

fn parse_blob_records(output: &[u8], kind: BlobRecordKind) -> HashMap<RepoPath, String> {
    output
        .split(|byte| *byte == 0)
        .filter_map(|record| {
            let tab = record.iter().position(|byte| *byte == b'\t')?;
            let header = std::str::from_utf8(&record[..tab]).ok()?;
            let path = std::str::from_utf8(&record[tab.saturating_add(1)..]).ok()?;
            let fields = header.split_ascii_whitespace().collect::<Vec<_>>();
            let oid = match kind {
                BlobRecordKind::Tree if fields.get(1) == Some(&"blob") => fields.get(2),
                BlobRecordKind::Index if fields.get(2) == Some(&"0") => fields.get(1),
                BlobRecordKind::Tree | BlobRecordKind::Index => None,
            }?;
            Some((RepoPath::new(path).ok()?, (*oid).to_owned()))
        })
        .collect()
}

pub async fn read_source_file(path: &Path) -> SourceResult {
    match read_bounded(path).await {
        Ok(Bounded::Content(bytes)) => source_document(bytes),
        Ok(Bounded::TooLarge(bytes)) => Err(SourceUnavailable::TooLarge { bytes }),
        Err(error) => Err(SourceUnavailable::Error(format!("{}: {error}", path.display()))),
    }
}

async fn read_bounded(path: &Path) -> io::Result<Bounded> {
    let file = File::open(path).await?;
    let size = file.metadata().await?.len();
    if size > MAX_SOURCE_FILE_BYTES {
        return Ok(Bounded::TooLarge(size));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or_default());
    let mut limited = file.take(MAX_SOURCE_FILE_BYTES + 1);
    limited.read_to_end(&mut bytes).await?;
    let read = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if read > MAX_SOURCE_FILE_BYTES {
        let size = limited.into_inner().metadata().await.map_or(read, |metadata| metadata.len().max(read));
        return Ok(Bounded::TooLarge(size));
    }
    Ok(Bounded::Content(bytes))
}

fn source_document(bytes: Vec<u8>) -> SourceResult {
    SourceDocument::new(source_text(bytes)?).map(Arc::new)
}

fn source_text(bytes: Vec<u8>) -> Result<String, SourceUnavailable> {
    if bytes.contains(&0) {
        return Err(SourceUnavailable::Binary);
    }
    String::from_utf8(bytes).map_err(|_| SourceUnavailable::Binary)
}

fn source_error(error: GitError) -> SourceUnavailable {
    match error {
        GitError::SourceTooLarge { bytes } => SourceUnavailable::TooLarge { bytes },
        GitError::UnstableSnapshot => SourceUnavailable::UnstableSnapshot,
        other => SourceUnavailable::Error(other.to_string()),
    }
}

fn parse_root(stdout: &[u8]) -> Result<PathBuf, GitError> {
    let root =
        std::str::from_utf8(stdout).map_err(|_| GitError::UnsupportedRepositoryPath)?.trim_end_matches(['\r', '\n']);
    if root.is_empty() {
        return Err(GitError::NotRepository);
    }
    Ok(PathBuf::from(root))
}
