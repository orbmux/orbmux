//! User configuration and the command line share the same tab actions.
use super::{dashboard_name, field, fields, key, text};
use anyhow::{Context, Result, bail, ensure};
use mlua::{Table, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabAction {
    New(Option<String>),
    Rename(String),
    Select(String),
    Next,
    Prev,
    Resume,
    Close,
}

fn tab_name(name: &str) -> Result<String> {
    dashboard_name(name).context("invalid tab name")?;
    Ok(name.to_owned())
}

impl TabAction {
    pub fn parse(input: &str) -> Result<Self> {
        let parts: Vec<_> = input.split_whitespace().collect();
        Ok(match parts.as_slice() {
            ["new"] => Self::New(None),
            ["new", name] => Self::New(Some(tab_name(name)?)),
            ["rename", name] => Self::Rename(tab_name(name)?),
            ["select", name] => Self::Select(tab_name(name)?),
            ["next"] => Self::Next,
            ["prev"] => Self::Prev,
            ["resume"] => Self::Resume,
            ["close"] => Self::Close,
            _ => bail!(
                "Use :Tab new [name], rename <name>, select <name>, next, prev, resume or close"
            ),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabConfig {
    pub name: String,
    pub keys: BTreeMap<String, TabAction>,
}

impl Default for TabConfig {
    fn default() -> Self {
        Self {
            name: "main".into(),
            keys: BTreeMap::new(),
        }
    }
}

impl TabConfig {
    pub(super) fn parse(spec: &Table) -> Result<Self> {
        fields(spec, &["name", "keys"], 0)?;
        let mut tabs = Self::default();
        if let Some(name) = field(spec, "name")? {
            tabs.name = tab_name(&name)?;
        }
        if let Some(bindings) = spec.raw_get::<Option<Table>>("keys")? {
            for entry in bindings.pairs::<Value, Value>() {
                ensure!(tabs.keys.len() < 256, "too many tab mappings");
                let (lhs, rhs) = entry?;
                let lhs = text(&lhs)?;
                key(&lhs)?;
                tabs.keys.insert(lhs, TabAction::parse(&text(&rhs)?)?);
            }
        }
        Ok(tabs)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Declarations, Roots, TabAction, read};
    use anyhow::Result;
    use std::fs;

    fn config(body: &str) -> Result<Declarations> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        fs::write(
            roots.config.join("init.lua"),
            format!("local plug = require('plug')\n{body}"),
        )?;
        read(&roots)
    }

    #[test]
    fn tab_bindings_work_with_each_kind_of_home() -> Result<()> {
        for home in [
            "",
            "plug.dashboard({plugin='file.lua', view='home'})",
            "plug.layout({name='file', plugin='file.lua', view='home'})",
        ] {
            let tabs = r#"plug.tabs({name='work', keys={
                ['<prefix>T']='new',
                ['<prefix>R']='new review',
                ['<prefix>A']='rename backlog',
                ['<prefix>B']='select review',
                ['<prefix>N']='next',
                ['<prefix>P']='prev',
                ['<prefix>X']='close',
            }})"#;
            let input = config(&format!("{home}\n{tabs}"))?;
            assert_eq!(input.tabs.name, "work");
            let keys = input.tabs.keys;
            assert_eq!(keys["<prefix>T"], TabAction::New(None));
            assert_eq!(keys["<prefix>R"], TabAction::New(Some("review".into())));
            assert_eq!(keys["<prefix>A"], TabAction::Rename("backlog".into()));
            assert_eq!(keys["<prefix>B"], TabAction::Select("review".into()));
            assert_eq!(keys["<prefix>N"], TabAction::Next);
            assert_eq!(keys["<prefix>P"], TabAction::Prev);
            assert_eq!(keys["<prefix>X"], TabAction::Close);
        }
        let defaults = config("plug.tabs({})")?.tabs;
        assert_eq!(defaults.name, "main");
        assert!(defaults.keys.is_empty());
        Ok(())
    }

    #[test]
    fn tab_config_rejects_bad_names_keys_and_actions() {
        for invalid in [
            "plug.tabs()",
            "plug.tabs({},{})",
            "plug.tabs({}) plug.tabs({})",
            "plug.tabs({name='one two'})",
            "plug.tabs({name=string.rep('x', 129)})",
            "plug.tabs({start='work'})",
            "plug.tabs({keys='new'})",
            "plug.tabs({keys={T='new'}})",
            "plug.tabs({keys={['<prefix>T']='select'}})",
            "plug.tabs({keys={['<prefix>T']='new ../private'}})",
            "plug.tabs({keys={['<prefix>T']='rename one two'}})",
            "plug.tabs({keys={['<prefix>T']='close!'}})",
            "plug.tabs({keys={['<prefix>T']='window split'}})",
            "local k={} for i=1,257 do k['<prefix>'..string.char(196+math.floor(i/64),128+i%64)]='new' end plug.tabs({keys=k})",
        ] {
            assert!(config(invalid).is_err(), "{invalid}");
        }
    }
}
