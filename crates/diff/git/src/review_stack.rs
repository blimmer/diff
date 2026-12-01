use crate::{GitError, GitRepository, command};
use clankerdiff_core::{BaseCandidate, BaseSelection, CommitId, CommitStack, CommitSummary, LineStat};
use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    sync::Arc,
};

const BASE_REFS: [&str; 5] = [
    "refs/remotes/origin/HEAD",
    "refs/remotes/origin/main",
    "refs/remotes/origin/master",
    "refs/heads/main",
    "refs/heads/master",
];
const MAX_BASE_CANDIDATES: usize = 12;
const MAX_STACK_COMMITS: usize = 200;

#[derive(Debug)]
pub struct ReviewStack {
    repo: GitRepository,
    selection: BaseSelection,
    cached: Option<CachedStack>,
}

#[derive(Debug)]
struct CachedStack {
    refs: Refs,
    anchor: Anchor,
    stack: Arc<CommitStack>,
}

#[derive(Debug, Clone)]
struct Anchor {
    commit: CommitId,
    branch: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct Refs {
    head: Option<CommitId>,
    branches: Vec<Tip>,
    default: Option<Tip>,
    pin: Option<Tip>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Tip {
    name: String,
    oid: CommitId,
    head: bool,
}

impl ReviewStack {
    #[must_use]
    pub fn new(repo: GitRepository) -> Self {
        Self { repo, selection: BaseSelection::Auto, cached: None }
    }

    pub async fn update(&mut self, request: Option<BaseSelection>) -> Result<Option<Arc<CommitStack>>, GitError> {
        let selection = request.as_ref().unwrap_or(&self.selection);
        let refs = self.repo.refs(selection).await?;
        if request.is_none()
            && let Some(cached) = &self.cached
            && cached.refs == refs
        {
            return Ok(Some(cached.stack.clone()));
        }
        let sticky = self.cached.as_ref().filter(|_| request.is_none() && selection == &BaseSelection::Auto);
        let preferred = refs.pin.as_ref().map(Tip::anchor).or_else(|| sticky.map(|c| c.anchor.clone()));
        self.cached = if let Some(head) = &refs.head {
            let (anchor, stack) = self.repo.load_stack(&refs, head, selection, preferred, request.is_some()).await?;
            Some(CachedStack { refs, anchor, stack: Arc::new(stack) })
        } else if let Some(name) = request.as_ref().and_then(BaseSelection::pinned) {
            return Err(GitError::UnknownBase { name: name.to_owned() });
        } else {
            None
        };
        if let Some(selection) = request {
            self.selection = selection;
        }
        Ok(self.cached.as_ref().map(|c| c.stack.clone()))
    }
}

impl GitRepository {
    async fn refs(&self, selection: &BaseSelection) -> Result<Refs, GitError> {
        let format = "--format=%(refname)%09%(refname:short)%09%(objectname)%09%(HEAD)%09%(symref:short)";
        let output = command::run(
            self.root(),
            "list branches",
            ["for-each-ref", "--sort=-committerdate", format, "refs/heads", "refs/remotes"],
        )
        .await?;
        let mut branches = Vec::new();
        let mut default = None;
        let mut priority = BASE_REFS.len();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let fields: Vec<_> = line.split('\t').collect();
            let [full, short, oid, head, link] = fields[..] else { continue };
            let name = if link.is_empty() { short } else { link }.to_owned();
            let tip = Tip { name, oid: CommitId::new(oid)?, head: head == "*" };
            if let Some(rank) = BASE_REFS.iter().position(|&r| r == full)
                && rank < priority
            {
                priority = rank;
                default = Some(tip.clone());
            }
            if link.is_empty() {
                branches.push(tip);
            }
        }
        let head = match branches.iter().find(|branch| branch.head) {
            Some(branch) => Some(branch.oid.clone()),
            None => self.resolve_commit("HEAD").await?,
        };
        let pin = match selection.pinned() {
            Some(name) if !name.is_empty() && !name.starts_with('-') => self
                .resolve_commit(name)
                .await?
                .map(|oid| Tip { name: name.to_owned(), oid, head: branches.iter().any(|b| b.head && b.name == name) }),
            _ => None,
        };
        Ok(Refs { head, branches, default, pin })
    }

    async fn stack_at(&self, anchor: &Anchor, head: &CommitId) -> Result<CommitStack, GitError> {
        let range = format!("{}..{head}", anchor.commit);
        let limit = format!("--max-count={MAX_STACK_COMMITS}");
        let format = "--format=%x1e%H%x1f%ct%x1f%s%x1f%b%x1d";
        let args = ["log", "--reverse", "--first-parent", "--numstat", format, &limit, &range, "--"];
        let commits = parse_commit_log(&command::run(self.root(), "list commits", args).await?.stdout)?;
        let omitted_commits = if commits.len() < MAX_STACK_COMMITS {
            0
        } else {
            self.commit_count(&range).await?.saturating_sub(commits.len())
        };
        Ok(CommitStack {
            base_ref: anchor.branch.clone().unwrap_or_else(|| anchor.commit.short().to_owned()),
            commits,
            omitted_commits,
            ..CommitStack::default()
        })
    }

    async fn resolve_commit(&self, name: &str) -> Result<Option<CommitId>, GitError> {
        let rev = format!("{name}^{{commit}}");
        self.query_id("resolve commit", &["rev-parse", "--verify", "--quiet", "--end-of-options", &rev]).await
    }

    async fn query_id(&self, operation: &'static str, args: &[&str]) -> Result<Option<CommitId>, GitError> {
        match command::run(self.root(), operation, args).await {
            Ok(out) => Ok(Some(CommitId::new(String::from_utf8_lossy(&out.stdout).trim())?)),
            Err(GitError::CommandFailed { .. }) => Ok(None),
            Err(err) => Err(err),
        }
    }

    async fn commit_count(&self, range: &str) -> Result<usize, GitError> {
        let out =
            command::run(self.root(), "count branch commits", ["rev-list", "--first-parent", "--count", range]).await?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().parse()?)
    }
}

impl Tip {
    fn anchor(&self) -> Anchor {
        Anchor { commit: self.oid.clone(), branch: Some(self.name.clone()) }
    }
}

impl GitRepository {
    async fn load_stack(
        &self,
        refs: &Refs,
        head: &CommitId,
        selection: &BaseSelection,
        preferred: Option<Anchor>,
        explicit: bool,
    ) -> Result<(Anchor, CommitStack), GitError> {
        let mut forks = HashMap::from([(head.clone(), Some(head.clone()))]);
        let mut resolve = async |tip: Option<Anchor>| -> Result<Option<Anchor>, GitError> {
            let Some(tip) = tip else { return Ok(None) };
            let fork = match forks.entry(tip.commit) {
                Entry::Occupied(e) => e.into_mut(),
                Entry::Vacant(e) => {
                    let args = ["merge-base", &e.key().to_string(), &head.to_string()];
                    e.insert(self.query_id("resolve merge base", &args).await?)
                }
            };
            Ok(fork.clone().map(|commit| Anchor { commit, branch: tip.branch }))
        };
        let preferred = resolve(preferred).await?;
        let missing = selection.pinned().filter(|_| preferred.is_none());
        if explicit && let Some(name) = missing {
            return Err(GitError::UnknownBase { name: name.into() });
        }
        let anchor = match preferred {
            Some(anchor) => anchor,
            None => resolve(refs.default.as_ref().map(Tip::anchor))
                .await?
                .unwrap_or_else(|| Anchor { commit: head.clone(), branch: None }),
        };
        let mut stack = self.stack_at(&anchor, head).await?;
        stack.base = selection.clone();
        stack.missing_pin = missing.is_some();
        let ordered = refs
            .default
            .iter()
            .chain(&refs.pin)
            .chain(refs.branches.iter().filter(|b| !b.head))
            .chain(refs.branches.iter().filter(|b| b.head));
        let mut seen = HashSet::new();
        let mut counts = HashMap::from([(anchor.commit.clone(), stack.total_commits()), (head.clone(), 0)]);
        for tip in ordered {
            if (!tip.head && seen.len() >= MAX_BASE_CANDIDATES) || !seen.insert(&tip.name) {
                continue;
            }
            let Some(base) = resolve(Some(tip.anchor())).await? else { continue };
            let commits = match counts.entry(base.commit) {
                Entry::Occupied(e) => *e.get(),
                Entry::Vacant(e) => {
                    let count = self.commit_count(&format!("{}..{head}", e.key())).await?;
                    *e.insert(count)
                }
            };
            let default = refs.default.as_ref().is_some_and(|d| d.name == tip.name);
            stack.candidates.push(BaseCandidate {
                name: tip.name.clone(),
                commits,
                default,
                head: tip.head && !default,
            });
        }
        Ok((anchor, stack))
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

fn parse_numstat(line: &str) -> Option<(usize, usize)> {
    let mut fields = line.split('\t');
    let added = fields.next()?;
    let deleted = fields.next()?;
    fields.next()?;
    Some((added.parse().unwrap_or(0), deleted.parse().unwrap_or(0)))
}
