//! Settings have a precedence order. A repository, a version requirement
//! and a publisher's tested commit are separate decisions.
use super::{Origin, Origins};
use crate::plugins::{
    API_VERSION,
    config::Spec,
    git,
    graph::{Graph, Node, Source},
    store,
};
use std::{path::Path, sync::Arc};
type Advice<'a> = (&'a Path, &'a store::Entry);

pub(in crate::plugins) struct Claim<'a> {
    pub spec: &'a Spec,
    pub origin: Arc<Origin>,
    pub consumer: Option<&'a str>,
    pub personal: bool,
    pub advice: Vec<Advice<'a>>,
}

// Leave room for both files and the recovery hint on a 512-character report.
fn short(value: &str, limit: usize) -> String {
    let text = git::plain(value, usize::MAX);
    let len = text.chars().count();
    if len <= limit {
        return text;
    }
    let head: String = text.chars().take(limit / 3).collect();
    let tail: String = text.chars().skip(len - limit + 1 + limit / 3).collect();
    format!("{head}…{tail}")
}

impl Claim<'_> {
    fn describe(&self, lock: Option<Advice<'_>>) -> String {
        let origin = lock.map_or(self.origin.root.as_path(), |(publisher, _)| publisher);
        let full = origin.to_string_lossy();
        let root = full
            .strip_prefix("https://github.com/")
            .map(|slug| slug.trim_end_matches(".git"))
            .unwrap_or_else(|| {
                if origin.is_absolute() {
                    origin
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default()
                } else {
                    &full
                }
            });
        let file = if lock.is_some() {
            "plug-lock.json".into()
        } else {
            self.origin.file.to_string_lossy()
        };
        let source = match &self.spec.source {
            Source::Git(url) => short(url, 48),
            Source::Local(path) => short(&path.to_string_lossy(), 48),
            Source::Personal(_) => "personal script".into(),
            Source::Script { source, .. } => short(source, 48),
            Source::Bundled => "bundled".into(),
        };
        let mut description = format!("{}/{} · {source}", short(root, 16), short(&file, 32));
        if let Some(selector) = self.spec.requested.as_deref() {
            description.push_str(&format!(" {}", short(selector, 47)));
        }
        if let Some((_, entry)) = lock.or_else(|| self.advice.first().copied()) {
            description.push_str(&format!(" @{}", entry.commit));
        }
        description
    }
}

enum Conflict<'a> {
    Declarations,
    Recommendations(Advice<'a>, Advice<'a>),
    FixedAgainstLock(Advice<'a>),
}

fn dispute(name: &str, a: &Claim<'_>, b: &Claim<'_>, kind: Conflict<'_>) -> String {
    let name = short(name, 28);
    let (left_lock, right_lock) = match kind {
        Conflict::Declarations => (None, None),
        Conflict::Recommendations(a, b) => (Some(a), Some(b)),
        Conflict::FixedAgainstLock(b) => (None, Some(b)),
    };
    let left = a.describe(left_lock);
    let right = b.describe(right_lock);
    if let Some(owner) = a.consumer.or(b.consumer) {
        let owner = short(owner, 28);
        return format!(
            "{owner} -> {name} incompatible · {left} vs {right} · use an alias or edit the dependency · --clean"
        );
    }
    let repair = if left_lock.is_none() && right_lock.is_none() && a.origin.root == b.origin.root {
        "edit one declaration or use a distinct alias"
    } else if a.spec.source != b.spec.source {
        "choose a source with resolve=true or use a distinct alias"
    } else {
        "set resolve=true with a branch, tag or commit"
    };
    format!("conflicting declarations for {name} · {left} vs {right} · {repair} · --clean")
}

fn validate(name: &str, claims: &[Claim<'_>]) -> Result<(), String> {
    // Prefer a configured owner over a file that merely references it.
    let first = claims
        .iter()
        .filter(|c| c.consumer.is_none())
        .max_by_key(|c| !c.spec.bare)
        .unwrap_or(&claims[0]);
    if let Some(other) = claims.iter().find(|c| c.spec.source != first.spec.source) {
        return Err(dispute(name, first, other, Conflict::Declarations));
    }
    for claim in claims {
        if let Some(error) = &claim.spec.selection_error {
            return Err(format!(
                "{name} · {error} · {} · edit the declaration · --clean",
                claim.describe(None)
            ));
        }
        if let Some(api) = claim.spec.api
            && api != API_VERSION
        {
            return Err(format!(
                "{name} requires API {api}, client provides API {API_VERSION} · {} · choose a compatible release or client · --clean",
                claim.describe(None)
            ));
        }
    }
    Ok(())
}

fn same_ref(a: &str, b: &str) -> bool {
    a == b || (a.starts_with("commit:") && a.eq_ignore_ascii_case(b))
}

type Version<'a> = (&'a Claim<'a>, &'a str);

fn require<'a>(
    name: &str,
    history: &mut Origins,
    mut version: Option<Version<'a>>,
    claims: impl Iterator<Item = &'a Claim<'a>>,
) -> Result<Option<Version<'a>>, String> {
    for claim in claims {
        let Some(requested) = claim.spec.requested.as_deref() else {
            continue;
        };
        if let Some((prior, reference)) = version {
            if !same_ref(reference, requested) {
                return Err(dispute(name, prior, claim, Conflict::Declarations));
            }
            if prior.personal && !claim.personal {
                continue;
            }
        }
        version = Some((claim, requested));
        history.field("requested").set(&claim.origin);
    }
    Ok(version)
}

// Compare publishers' tested commits before filtering for the selected ref.
// A stale lock from another branch or tag cannot supply its revision.
fn advice(
    name: &str,
    claims: &[Claim<'_>],
    version: Option<Version<'_>>,
) -> Result<Option<store::Entry>, String> {
    let mut matched: Option<(&Claim<'_>, Advice<'_>)> = None;
    let requested = version.map_or("HEAD", |(_, requested)| requested);
    let mut selected = None;
    for (claim, advice) in claims
        .iter()
        .flat_map(|claim| claim.advice.iter().map(move |a| (claim, *a)))
    {
        let (_, entry) = advice;
        if !same_ref(
            claim.spec.requested.as_deref().unwrap_or("HEAD"),
            &entry.requested,
        ) {
            continue;
        }
        if let Some((prior, previous)) = matched
            && !previous.1.commit.eq_ignore_ascii_case(&entry.commit)
        {
            return Err(dispute(
                name,
                prior,
                claim,
                Conflict::Recommendations(previous, advice),
            ));
        }
        if let Some((owner, requested)) = version
            && let Some(id) = requested.strip_prefix("commit:")
            && !id.eq_ignore_ascii_case(&entry.commit)
        {
            return Err(dispute(
                name,
                owner,
                claim,
                Conflict::FixedAgainstLock(advice),
            ));
        }
        matched = Some((claim, advice));
        if same_ref(requested, &entry.requested) {
            selected = Some(entry);
        }
    }
    Ok(selected.map(|entry| store::Entry {
        source: entry.source.clone(),
        requested: if requested.starts_with("commit:") {
            requested.to_ascii_lowercase()
        } else {
            requested.to_owned()
        },
        commit: entry.commit.to_ascii_lowercase(),
    }))
}

pub(super) fn select(
    node: &mut Node,
    history: &mut Origins,
    claims: &[Claim<'_>],
    graph: &mut Graph,
) -> Result<(), String> {
    let name = &node.name;
    validate(name, claims)?;
    let owners = claims.iter().filter(|c| c.consumer.is_none());
    let mut personal = owners
        .clone()
        .filter(|c| c.personal && c.spec.error.is_none());
    let explicit = personal
        .clone()
        .any(|c| c.spec.resolve == Some(true) && c.spec.requested.is_some());
    let takeover = personal.any(|c| c.spec.inherit == Some(false));

    // Check competing owners before applying a reset. Recheck every retained
    // consumer afterwards, including requirements on an otherwise bare plugin.
    let mut version = require(
        name,
        history,
        None,
        owners.filter(|c| !explicit || c.personal),
    )?;
    if takeover && version.is_some_and(|(owner, _)| !owner.personal) {
        version = None;
        history.field("requested").clear();
    }
    let version = require(
        name,
        history,
        version,
        claims.iter().filter(|c| c.consumer.is_some()),
    )?;
    if !explicit
        && let Some(entry) = advice(name, claims, version)?
        && !takeover
    {
        graph.recommendations.insert(name.clone(), entry);
    }
    if let Some((claim, requested)) = version {
        // Keep the exact selector already used in the recipient's version 1 lock.
        node.requested = if !claim.personal && requested.starts_with("commit:") {
            requested.to_ascii_lowercase()
        } else {
            requested.to_owned()
        };
    }
    Ok(())
}
