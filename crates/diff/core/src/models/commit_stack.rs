use super::{BaseCandidate, BaseHealth, BaseSelection, CommitId, DiffScope, ReviewTarget};
use serde::{Deserialize, Serialize};
use std::{iter::Sum, ops::AddAssign};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineStat {
    pub added: usize,
    pub deleted: usize,
    #[serde(default)]
    pub files: usize,
}

impl AddAssign for LineStat {
    fn add_assign(&mut self, other: Self) {
        self.added += other.added;
        self.deleted += other.deleted;
        self.files += other.files;
    }
}

impl Sum for LineStat {
    fn sum<T: Iterator<Item = Self>>(stats: T) -> Self {
        stats.fold(Self::default(), |mut total, stat| {
            total += stat;
            total
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitSummary {
    pub id: CommitId,
    pub subject: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stat: Option<LineStat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub committed_at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitStack {
    pub base_ref: String,
    #[serde(default)]
    pub base: BaseSelection,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing_pin: bool,
    pub commits: Vec<CommitSummary>,
    #[serde(default)]
    pub omitted_commits: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<BaseCandidate>,
}

impl CommitStack {
    #[must_use]
    pub fn total_commits(&self) -> usize {
        self.omitted_commits.saturating_add(self.commits.len())
    }

    #[must_use]
    pub fn base_health(&self) -> BaseHealth {
        let behind = |candidate: &BaseCandidate| candidate.default && candidate.commits < self.total_commits();
        match self.base.pinned() {
            Some(_) if self.missing_pin => BaseHealth::Missing,
            None if self.candidates.iter().any(behind) => BaseHealth::Stale,
            _ => BaseHealth::Ok,
        }
    }

    #[must_use]
    pub fn page_count(&self) -> usize {
        self.commits.len() + 1
    }

    #[must_use]
    pub fn page_index(&self, target: &ReviewTarget) -> Option<usize> {
        match target {
            ReviewTarget::WorkingTree(_) => Some(self.commits.len()),
            ReviewTarget::Commit(id) => self.commits.iter().position(|commit| &commit.id == id),
        }
    }

    #[must_use]
    pub fn page(&self, index: usize, scope: DiffScope) -> Option<ReviewTarget> {
        match self.commits.get(index) {
            Some(commit) => Some(ReviewTarget::Commit(commit.id.clone())),
            None => (index == self.commits.len()).then_some(ReviewTarget::WorkingTree(scope)),
        }
    }
}
