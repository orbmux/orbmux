//! Only the selected script routes events. Validate the winning rule
//! against the final layout, including sources with no outgoing edges.
use super::{MAX_WINDOWS, dashboard_name, field, fields, list, text, valid_owner};
use anyhow::{Context, Result, ensure};
use mlua::{Table, Value};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Connections {
    pub script: String,
    pub reader: Option<String>,
    pub allow: BTreeSet<(String, String)>,
    pub(super) windows: BTreeSet<String>,
}

impl Connections {
    pub(super) fn parse(spec: &Table) -> Result<Self> {
        fields(spec, &["script", "reader", "allow"], 0)?;
        let script = field(spec, "script")?.context("missing connection script")?;
        ensure!(
            script.ends_with(".lua") && valid_owner(&script),
            "expected a .lua filename in plugin/"
        );
        let mut windows = BTreeSet::new();
        let mut check = |name: &str| {
            dashboard_name(name).context("invalid connection window name")?;
            windows.insert(name.to_owned());
            ensure!(windows.len() <= MAX_WINDOWS, "too many connected windows");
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
            windows,
        })
    }
}
