use super::{Declarations, Distribution, Roots, config};
use anyhow::{Context, Result, ensure};
use std::fs;

#[derive(Debug)]
pub(in crate::plugins) struct Bootstrap {
    source: String,
    declaration: String,
    pub init: String,
}

impl Bootstrap {
    pub fn new(source: &str) -> Result<Self> {
        // The Git source grammar excludes quotes, backslashes and controls.
        let canonical = config::git_source(source)?;
        let declaration = format!(r#"{{ distribution = "{source}" }}"#);
        let init = format!(
            "require(\"plug\").setup({{\n  {declaration},\n  {{ import = \"plugins\" }},\n}})\n"
        );
        Ok(Self {
            source: canonical,
            declaration,
            init,
        })
    }

    pub fn hint(&self) -> String {
        format!(
            "Use {} in your own plug.setup list and run :Plug install",
            self.declaration
        )
    }

    pub fn check(&self, roots: &Roots) -> Result<()> {
        self.fresh(roots).with_context(|| self.hint())
    }

    fn fresh(&self, roots: &Roots) -> Result<()> {
        let config = &roots.config;
        for dir in config.ancestors().collect::<Vec<_>>().into_iter().rev() {
            ensure!(!dir.is_symlink(), "symlink in configuration path");
        }
        crate::plugins::store::recover(roots)?;
        for file in ["init.lua", "plug-lock.json"] {
            let path = config.join(file);
            ensure!(
                !path.is_symlink() && !path.try_exists()?,
                "{file} already exists"
            );
        }
        for name in ["lua", "lua/config", "lua/plugins", "plugin"] {
            let dir = config.join(name);
            ensure!(!dir.is_symlink(), "symlink at {name}");
            if dir.try_exists()? {
                ensure!(
                    dir.is_dir() && (name == "lua" || fs::read_dir(dir)?.next().is_none()),
                    "personal configuration already exists at {name}"
                );
            }
        }
        Ok(())
    }

    pub fn input(&self, roots: &Roots) -> Result<Declarations> {
        self.check(roots)?;
        let mut input = Declarations::default();
        input.root = roots.config.clone();
        input.distributions.push(Distribution {
            source: self.source.clone(),
            requested: "HEAD".into(),
            origin: roots.config.join("init.lua"),
        });
        Ok(input)
    }
}
