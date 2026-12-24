//! Validate the complete tree before it can request any Lua factories.
use super::{Dashboard, WindowAction, dashboard_name, field, fields, key, list, text};
use anyhow::{Context, Result, bail, ensure};
use mlua::{Table, Value};
use std::collections::BTreeMap;

pub const MAX_WINDOWS: usize = 16;
pub const MAX_SPLIT_DEPTH: usize = 8;
pub const MIN_WINDOW_WIDTH: usize = 25;
pub const MIN_WINDOW_HEIGHT: usize = 9;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub root: LayoutNode,
    pub focus: String,
    pub keys: BTreeMap<String, WindowAction>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutNode {
    pub size: Option<usize>,
    pub kind: LayoutKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutKind {
    Columns(Vec<LayoutNode>),
    Rows(Vec<LayoutNode>),
    Window { name: String, dashboard: Dashboard },
}

impl Layout {
    pub(super) fn parse(spec: &Table) -> Result<Self> {
        let mut names = Vec::new();
        let root = LayoutNode::parse(spec, 0, &mut names)?;
        let focus = field(spec, "focus")?.unwrap_or_else(|| names[0].clone());
        ensure!(names.contains(&focus), "unknown focus window {focus}");

        let mut keys = BTreeMap::new();
        if let Some(bindings) = spec.raw_get::<Option<Table>>("keys")? {
            for entry in bindings.pairs::<Value, Value>() {
                ensure!(keys.len() < 256, "too many window mappings");
                let (lhs, rhs) = entry?;
                let lhs = text(&lhs)?;
                key(&lhs)?;
                let action = WindowAction::parse(&text(&rhs)?)?;
                if let WindowAction::Focus(name) = &action {
                    ensure!(names.contains(name), "unknown focus window {name}");
                }
                keys.insert(lhs, action);
            }
        }
        Ok(Self { root, focus, keys })
    }

    pub fn windows(&self) -> Vec<(&str, &Dashboard)> {
        let mut windows = Vec::new();
        self.root.collect_windows(&mut windows);
        windows
    }
}

impl LayoutNode {
    fn parse(spec: &Table, depth: usize, names: &mut Vec<String>) -> Result<Self> {
        if depth > 0 {
            ensure!(
                !spec.contains_key("focus")? && !spec.contains_key("keys")?,
                "focus and keys belong on the layout root"
            );
        }
        let size = match spec.raw_get::<Value>("size")? {
            Value::Nil => None,
            _ if depth == 0 => bail!("the layout root cannot have a size"),
            Value::Integer(n) if (1..=65535).contains(&n) => Some(n as usize),
            _ => bail!("size must be an integer from 1 to 65535"),
        };
        let columns = spec.contains_key("columns")?;
        let rows = spec.contains_key("rows")?;
        let kind = if columns || rows {
            ensure!(!(columns && rows), "choose either columns or rows");
            let axis = if columns { "columns" } else { "rows" };
            fields(spec, &[axis, "size", "focus", "keys"], 0)?;
            ensure!(depth < MAX_SPLIT_DEPTH, "layout nesting limit exceeded");
            let parts = list(spec.raw_get(axis)?)?;
            ensure!(
                (2..=MAX_WINDOWS).contains(&parts.len()),
                "expected 2 to {MAX_WINDOWS} {axis}"
            );
            let mut children = Vec::with_capacity(parts.len());
            for part in parts {
                let child = Self::parse(
                    part.as_table().context("expected a window or split")?,
                    depth + 1,
                    names,
                )?;
                if let Some(size) = child.size {
                    let (width, height) = child.minimum();
                    let min = if columns { width } else { height };
                    ensure!(
                        size >= min,
                        "size {size} too small, expected at least {min} {axis}"
                    );
                }
                children.push(child);
            }
            ensure!(
                children.iter().any(|c| c.size.is_none()),
                "{axis} need at least one flexible child"
            );
            if columns {
                LayoutKind::Columns(children)
            } else {
                LayoutKind::Rows(children)
            }
        } else {
            fields(
                spec,
                &["name", "plugin", "view", "size", "focus", "keys"],
                0,
            )?;
            ensure!(
                names.len() < MAX_WINDOWS,
                "layout exceeds {MAX_WINDOWS} windows"
            );
            let name = field(spec, "name")?.context("missing window name")?;
            dashboard_name(&name).context("invalid window name")?;
            ensure!(
                !matches!(name.as_str(), "left" | "right" | "up" | "down" | "next"),
                "reserved window name {name}"
            );
            ensure!(!names.contains(&name), "duplicate window name {name}");
            names.push(name.clone());
            LayoutKind::Window {
                name,
                dashboard: Dashboard::parse(spec, "dashboard")?,
            }
        };
        Ok(Self { size, kind })
    }

    fn collect_windows<'a>(&'a self, windows: &mut Vec<(&'a str, &'a Dashboard)>) {
        match &self.kind {
            LayoutKind::Window { name, dashboard } => windows.push((name, dashboard)),
            LayoutKind::Columns(children) | LayoutKind::Rows(children) => {
                for child in children {
                    child.collect_windows(windows);
                }
            }
        }
    }

    /// Dimensions needed for every descendant to fit, before applying this node's size.
    fn minimum(&self) -> (usize, usize) {
        match &self.kind {
            LayoutKind::Window { .. } => (MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT),
            LayoutKind::Columns(children) => children.iter().fold((0, 0), |(w, h), child| {
                let (cw, ch) = child.minimum();
                (w + child.size.unwrap_or(cw), h.max(ch))
            }),
            LayoutKind::Rows(children) => children.iter().fold((0, 0), |(w, h), child| {
                let (cw, ch) = child.minimum();
                (w.max(cw), h + child.size.unwrap_or(ch))
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Declarations, LayoutKind, Roots, WindowAction, read};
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
            format!(
                r#"
                local plug = require('plug')
                local function window(name, size)
                    return {{name=name, plugin='My résumé.lua', view='home', size=size}}
                end
                {body}
            "#
            ),
        )?;
        read(&roots)
    }

    #[test]
    fn reader_selection_is_independent_of_dashboard_and_layout() -> Result<()> {
        config("plug.reader({plugin='mine.lua', view='book'}) plug.layout(window('solo'))")?;
        config("plug.dashboard(false) plug.reader(false)")?;
        for invalid in [
            "plug.reader()",
            "plug.reader(true)",
            "plug.reader(false, false)",
            "plug.reader(false) plug.reader(false)",
            "plug.reader({plugin='mine.lua'})",
            "plug.reader({plugin='bundled/reader', view='reader'})",
            "plug.reader({plugin='mine.lua', view='../bad'})",
            "plug.reader({plugin='mine.lua', view='book', grant=true})",
            "plug.reader(false) plug.dashboard(false) plug.layout(window('solo'))",
        ] {
            assert!(config(invalid).is_err(), "{invalid}");
        }
        Ok(())
    }

    #[test]
    fn composer_selection_is_independent_and_confers_no_permissions() -> Result<()> {
        config(
            "plug.reader(false) plug.composer({plugin='mine.lua',view='book'}) plug.layout(window('solo'))",
        )?;
        config("plug.composer(false) plug.dashboard(false) plug.reader(false)")?;
        for invalid in [
            "plug.composer()",
            "plug.composer(true)",
            "plug.composer(false, false)",
            "plug.composer(false) plug.composer(false)",
            "plug.composer({plugin='mine.lua'})",
            "plug.composer({plugin='bundled/composer', view='composer'})",
            "plug.composer({plugin='mine.lua', view='../bad'})",
            "plug.composer({plugin='mine.lua', view='book', grant=true})",
            "plug.composer({plugin='mine.lua', view='book', submit=true})",
        ] {
            assert!(config(invalid).is_err(), "{invalid}");
        }
        Ok(())
    }

    #[test]
    fn nested_windows_accept_fixed_and_shared_dimensions() -> Result<()> {
        let input = config(
            r#"
            plug.layout({
                columns={
                    window('files', 32),
                    {rows={window('main'), window('log', 10)}},
                },
                focus='log',
                keys={['<prefix>J']='focus main', ['<prefix>H']='resize width +4'},
            })
        "#,
        )?;
        assert!(input.dashboard.is_none());
        let layout = input.layout.unwrap();
        assert_eq!(layout.focus, "log");
        assert_eq!(layout.keys["<prefix>J"], WindowAction::Focus("main".into()));
        assert_eq!(layout.keys["<prefix>H"], WindowAction::Width(4));
        let names = layout
            .windows()
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>();
        assert_eq!(names, ["files", "main", "log"]);
        assert_eq!(layout.root.minimum(), (57, 19));
        let LayoutKind::Columns(children) = layout.root.kind else {
            panic!("expected columns")
        };
        assert_eq!(children[0].size, Some(32));
        assert!(children[1].size.is_none());
        assert_eq!(
            config("plug.layout(window('solo'))")?.layout.unwrap().focus,
            "solo"
        );
        assert_eq!(
            config("plug.layout({columns={window('z',65535),window('a')}})")?
                .layout
                .unwrap()
                .focus,
            "z"
        );
        Ok(())
    }

    #[test]
    fn limits_include_eight_splits_sixteen_leaves_and_256_bindings() -> Result<()> {
        let body = r#"
            local r = {}
            for i=1,9 do r[i]=window("w"..i) end
            local root = {rows=r}
            for i=10,16 do root={rows={root,window("w"..i)}} end
            root.keys = {}
            for i=1,256 do
                local ch = string.char(196+math.floor(i/64),128+i%64)
                root.keys['<prefix>'..ch] = 'zoom'
            end
            plug.layout(root)
        "#;
        let layout = config(body)?.layout.unwrap();
        assert_eq!(layout.windows().len(), 16);
        assert_eq!(layout.keys.len(), 256);
        assert!(config(&body.replace("1,256", "1,257")).is_err());
        assert!(config(&body.replace("1,9", "0,9").replace("r[i]", "r[i+1]")).is_err());
        Ok(())
    }

    #[test]
    fn layouts_reject_malformed_or_ambiguous_declarations() {
        for invalid in [
            "plug.layout()",
            "plug.layout(false)",
            "plug.layout(window('a'), {})",
            "plug.layout(window('a')) plug.layout(window('b'))",
            "plug.dashboard({plugin='p',view='x'}) plug.layout(window('a'))",
            "plug.layout(window('a')) plug.dashboard({plugin='p',view='x'})",
            "plug.layout({})",
            "plug.layout(window('a/b'))",
            "plug.layout(window('left'))",
            "plug.layout(window('next'))",
            "plug.layout({name='a', plugin='../p', view='v'})",
            "plug.layout({name='a', plugin='p', view='a/b'})",
            "plug.layout({name='a', view='v'})",
            "plug.layout({name='a', plugin='p', view='v', place='popup'})",
            "plug.layout(window('a',32))",
            "plug.layout({columns={window('a')}})",
            "plug.layout({rows={window('a'), true}})",
            "plug.layout({rows={window('a'), [3]=window('b')}})",
            "plug.layout({rows={window('a'), window('b'), extra=1}})",
            "plug.layout({columns={window('a'), window('b')}, rows={}})",
            "plug.layout({columns={window('a'), window('b')}, name='a'})",
            "plug.layout({rows={window('a'), {columns={window('b'), window('a')}}}})",
            "plug.layout({rows={window('a', 9), window('b', 10)}})",
            "plug.layout({rows={window('a', 8), window('b')}})",
            "plug.layout({columns={window('a', 24), window('b')}})",
            "plug.layout({columns={window('a', 32.5), window('b')}})",
            "plug.layout({columns={window('a', '32'), window('b')}})",
            "plug.layout({columns={window('a', 1/0), window('b')}})",
            "plug.layout({columns={window('a', 65536), window('b')}})",
            "plug.layout({columns={window('a'), {columns={window('b'),window('c')},size=30}}})",
            "plug.layout({rows={window('a'), window('b')}, focus='missing'})",
            "local w=window('a') w.focus='a' plug.layout({rows={w, window('b')}})",
            "local w=window('a') w.keys={} plug.layout({rows={w, window('b')}})",
            "local w=window('a') w.keys={x='zoom'} plug.layout(w)",
            "local w=window('a') w.keys={['<prefix>x']='bad'} plug.layout(w)",
            "local w=window('a') w.keys={['<prefix>x']='focus gone'} plug.layout(w)",
            "local r={} for i=1,17 do r[i]=window('w'..i) end plug.layout({rows=r})",
            "local r=window('w') for i=1,9 do r={rows={r,window('w'..i)}} end plug.layout(r)",
            "local r={} r.rows={r,window('b')} plug.layout(r)",
        ] {
            assert!(config(invalid).is_err(), "{invalid}");
        }
    }
}
