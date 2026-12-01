use crate::{BaseHealth, BaseSelection, CommitStack};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseOption {
    pub selection: BaseSelection,
    pub detail: String,
    pub current: bool,
    pub stale: bool,
}

impl BaseOption {
    #[must_use]
    pub fn name(&self) -> &str {
        self.selection.pinned().unwrap_or("Auto")
    }
}

#[must_use]
pub fn base_options(stack: &CommitStack, query: &str) -> Vec<BaseOption> {
    let query = query.trim();
    let needle = query.to_lowercase();
    let detected = stack.base == BaseSelection::Auto;
    let default = stack.candidates.iter().find(|candidate| candidate.default);
    let auto = BaseOption {
        selection: BaseSelection::Auto,
        detail: if detected { stack.base_ref.clone() } else { default.map_or_default(|default| default.name.clone()) },
        current: detected,
        stale: stack.base_health() == BaseHealth::Stale,
    };
    let candidates = stack.candidates.iter().map(|candidate| {
        let count = match candidate.commits {
            _ if candidate.head => "HEAD".to_owned(),
            1 => "1 commit".to_owned(),
            count => format!("{count} commits"),
        };
        BaseOption {
            selection: BaseSelection::Ref(candidate.name.clone()),
            detail: if candidate.default { format!("default · {count}") } else { count },
            current: stack.base.pinned() == Some(candidate.name.as_str()),
            stale: false,
        }
    });
    let mut options: Vec<_> =
        [auto].into_iter().chain(candidates).filter(|option| option.name().to_lowercase().contains(&needle)).collect();
    if !query.is_empty() && !options.iter().any(|option| option.selection.pinned() == Some(query)) {
        options.push(BaseOption {
            selection: BaseSelection::Ref(query.to_owned()),
            detail: "Use as base".to_owned(),
            current: false,
            stale: false,
        });
    }
    options
}
