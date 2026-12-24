//! Only a personal script routes events. An installed plugin can chain
//! operations only along explicit, directed edges in the user's layout.
use super::{Layout, field, fields, list, text, valid_owner};
use anyhow::{Context, Result, ensure};
use mlua::{Table, Value};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Connections {
    pub script: String,
    pub reader: Option<String>,
    pub allow: BTreeSet<(String, String)>,
}

impl Connections {
    pub(super) fn parse(spec: &Table, layout: Option<&Layout>) -> Result<Self> {
        fields(spec, &["script", "reader", "allow"], 0)?;
        let script = field(spec, "script")?.context("missing personal connection script")?;
        ensure!(
            script.ends_with(".lua") && valid_owner(&script),
            "expected a personal .lua filename"
        );
        let windows = layout.map(Layout::windows).unwrap_or_default();
        let check = |name: &str| {
            ensure!(
                windows.iter().any(|(w, _)| *w == name),
                "unknown window {name}"
            );
            Ok::<_, anyhow::Error>(())
        };
        let reader = field(spec, "reader")?;
        if let Some(name) = &reader {
            check(name)?;
        }
        let mut allow = BTreeSet::new();
        if let Some(links) = spec.raw_get::<Option<Table>>("allow")? {
            for pair in links.pairs::<Value, Value>() {
                let (name, targets) = pair?;
                let from = text(&name)?;
                check(&from)?;
                for target in list(targets)? {
                    let to = text(&target)?;
                    check(&to)?;
                    ensure!(
                        from != to && allow.insert((from.clone(), to)),
                        "invalid or repeated connection"
                    );
                }
            }
        }
        Ok(Self {
            script,
            reader,
            allow,
        })
    }
}
