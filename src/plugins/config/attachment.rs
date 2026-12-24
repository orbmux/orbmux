//! init.lua selects a personal policy and declares the layouts it may choose.
use super::{Layout, dashboard_name, field, fields, text, valid_owner};
use anyhow::{Context, Result, ensure};
use mlua::{Table, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attachment {
    pub script: String,
    pub layouts: BTreeMap<String, Layout>,
}

impl Attachment {
    pub(super) fn parse(spec: &Table) -> Result<Self> {
        fields(spec, &["script", "layouts"], 0)?;
        let script = field(spec, "script")?.context("missing personal attachment script")?;
        ensure!(
            script.ends_with(".lua") && valid_owner(&script),
            "expected a personal .lua filename"
        );
        let mut layouts = BTreeMap::new();
        if let Some(choices) = spec.raw_get::<Option<Table>>("layouts")? {
            for pair in choices.pairs::<Value, Value>() {
                ensure!(layouts.len() < 16, "too many attachment layouts");
                let (name, tree) = pair?;
                let name = text(&name)?;
                dashboard_name(&name).context("invalid layout name")?;
                let layout = Layout::parse(tree.as_table().context("expected a layout")?)
                    .with_context(|| format!("layout {name}"))?;
                layouts.insert(name, layout);
            }
        }
        Ok(Self { script, layouts })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::config::{Roots, read};
    use std::fs;

    #[test]
    fn one_personal_script_can_select_only_bounded_named_layouts() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        let config = |body: &str| {
            fs::write(
                roots.config.join("init.lua"),
                format!("local plug = require('plug')\n{body}"),
            )?;
            read(&roots)
        };
        for invalid in [
            "plug.attach({})",
            "plug.attach({script='owner'})",
            "plug.attach({script='../secret.lua'})",
            "plug.attach({script='ok.lua', when='tmux'})",
            "plug.attach({script='ok.lua'}, {})",
            "plug.attach({script='ok.lua'}) plug.attach({script='ok.lua'})",
            "plug.attach({script='ok.lua',layouts={{}}})",
            "plug.attach({script='ok.lua',layouts={['one/two']={name='a',plugin='ok.lua',view='x'}}})",
            "plug.attach({script='ok.lua',layouts={one={name='a',plugin='ok.lua',view='x',focus='b'}}})",
        ] {
            assert!(config(invalid).is_err(), "{invalid}");
        }
        let layouts = |n| {
            format!(
                r#"
            local choices = {{}}
            for i=1,{n} do choices['name'..i]={{name='a',plugin='ok.lua',view='x'}} end
            plug.attach({{script='all views.lua', layouts=choices}})
        "#
            )
        };
        assert_eq!(config(&layouts(16))?.attachment.unwrap().layouts.len(), 16);
        assert!(config(&layouts(17)).is_err());
        Ok(())
    }
}
