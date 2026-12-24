//! A panel layout is pure data. Compile every page while staging the
//! dashboard factory so a broken archive page cannot replace a working home.
use super::api;
use crate::plugins::config;
use anyhow::{Context, Result, bail, ensure};
use mlua::{Function, Lua, LuaSerdeExt, Table, Value};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    Next,
    Previous,
    New,
    Pairs,
    Sessions,
    Panels,
    Archives,
    Back,
}

#[derive(Clone, Debug, Serialize)]
pub struct Page {
    pub title: Option<String>,
    pub empty: String,
    pub empty_session: Option<String>,
    pub keys: BTreeMap<String, Key>,
    pub hints: Vec<String>,
    pub activity: bool,
    pub model: bool,
}

// A Lua table can repeat references to one string. Bound each borrowed
// string before allocating any copies outside the plugin's memory budget.
fn text(value: &Value) -> Result<mlua::BorrowedStr<'_>> {
    let label = api::text(value).context("invalid panel text")?;
    ensure!(
        label.len() <= 256 && !label.contains(char::is_control),
        "invalid panel text"
    );
    Ok(label)
}

fn hints(page: &Table) -> Result<Vec<String>> {
    let Some(hints) = page.raw_get::<Option<Table>>("hints")? else {
        return Ok(Vec::new());
    };
    let len = hints.raw_len();
    ensure!(len <= 24, "too many panel hints");
    // Lua's length operator alone can miss holes and non-numeric keys.
    ensure!(
        config::fields(&hints, &[], len as i64).context("expected a dense panel hint list")? == len,
        "expected a dense panel hint list"
    );
    let mut result = Vec::with_capacity(len);
    for value in hints.sequence_values::<Value>() {
        let value = value?;
        let hint = text(&value)?;
        ensure!(
            !hint.starts_with('@')
                || matches!(
                    hint.as_ref(),
                    "@open" | "@archive" | "@new" | "@switch" | "@tab" | "@pairs" | "@delete"
                ),
            "unknown panel hint {hint}"
        );
        result.push(hint.to_owned());
    }
    Ok(result)
}

fn keys(lua: &Lua, page: &Table, mode: &str) -> Result<BTreeMap<String, Key>> {
    let mut result = BTreeMap::new();
    let Some(keys) = page.raw_get::<Option<Table>>("keys")? else {
        return Ok(result);
    };
    for pair in keys.pairs::<Value, Value>() {
        ensure!(result.len() < 32, "too many panel keys");
        let (lhs, rhs) = pair?;
        let lhs = text(&lhs)?;
        ensure!(
            matches!(lhs.as_ref(), "Tab" | "Esc")
                || lhs
                    .parse::<char>()
                    .is_ok_and(|c| !matches!(c, 'a' | 'r' | 'd' | 'q' | ':' | '?' | '0'..='9')),
            "reserved panel key {lhs:?}"
        );
        text(&rhs)?;
        let key = lua.from_value::<Key>(rhs)?;
        ensure!(
            match key {
                Key::Back => matches!(mode, "sessions" | "members"),
                Key::Pairs => mode != "sessions",
                Key::Panels | Key::Sessions => matches!(mode, "active" | "hosts"),
                _ => true,
            },
            "invalid panel key action for {mode}"
        );
        result.insert(lhs.to_owned(), key);
    }
    Ok(result)
}

impl Page {
    fn build(lua: &Lua, factory: &Function, mode: &str, archived: bool) -> Result<Self> {
        let page: Table = factory.call((mode, archived))?;
        config::fields(
            &page,
            &[
                "title",
                "empty",
                "empty_session",
                "keys",
                "hints",
                "activity",
                "model",
            ],
            0,
        )?;
        let label = |field: &str| -> Result<Option<String>> {
            match page.raw_get(field)? {
                Value::Nil => Ok(None),
                value => Ok(Some(text(&value)?.to_owned())),
            }
        };
        let flag = |field: &str| -> Result<bool> {
            match page.raw_get(field)? {
                Value::Nil => Ok(false),
                Value::Boolean(flag) => Ok(flag),
                _ => bail!("{field} must be a boolean"),
            }
        };
        Ok(Self {
            title: label("title")?,
            empty: label("empty")?.context("missing panel empty label")?,
            empty_session: label("empty_session")?,
            keys: keys(lua, &page, mode)?,
            hints: hints(&page)?,
            activity: flag("activity")?,
            model: flag("model")?,
        })
    }
}

#[derive(Debug, Serialize)]
pub struct Pages {
    active: Page,
    archived: Page,
}

impl Pages {
    pub fn page(&self, archived: bool) -> &Page {
        if archived {
            &self.archived
        } else {
            &self.active
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Panels {
    pub active: Pages,
    pub hosts: Pages,
    pub members: Pages,
    pub sessions: Pages,
}

impl Panels {
    pub(in crate::plugins::runtime) fn remap(
        &mut self,
        keys: &BTreeMap<char, Option<char>>,
    ) -> Result<()> {
        let pages = [
            &mut self.active,
            &mut self.hosts,
            &mut self.members,
            &mut self.sessions,
        ];
        for (&key, &binding) in keys {
            ensure!(
                !matches!(key, 'a' | 'r' | 'd' | '?' | '0'..='9'),
                "reserved panel key {key}"
            );
            let target = binding.unwrap_or(key);
            ensure!(
                pages.iter().any(|pair| [&pair.active, &pair.archived]
                    .iter()
                    .any(|page| page.keys.contains_key(&target.to_string()))),
                "unknown mapping {target} for {key}"
            );
        }
        for page in pages
            .into_iter()
            .flat_map(|pair| [&mut pair.active, &mut pair.archived])
        {
            let original = page.keys.clone();
            for (&key, &binding) in keys {
                let key = key.to_string();
                match binding {
                    None => {
                        page.keys.remove(&key);
                    }
                    Some(target) => {
                        if let Some(action) = original.get(&target.to_string()) {
                            page.keys.insert(key, *action);
                        }
                    }
                }
            }
            ensure!(page.keys.len() <= 32, "too many panel keys");
            // Keep literal hints such as "s sessions" aligned with the
            // resolved bindings. Dynamic @ tokens are filled in by the host.
            page.hints.retain_mut(|hint| {
                let Some((lhs, label)) = hint.split_once(' ') else {
                    return true;
                };
                let Some(action) = original.get(lhs) else {
                    return true;
                };
                if page.keys.get(lhs) == Some(action) {
                    return true;
                }
                let Some((replacement, _)) = page.keys.iter().find(|(_, a)| *a == action) else {
                    return false;
                };
                *hint = format!("{replacement} {label}");
                true
            });
        }
        Ok(())
    }

    pub(in crate::plugins::runtime) fn compile(lua: &Lua, factory: Function) -> Result<Box<Self>> {
        let pages = |mode| -> Result<Pages> {
            Ok(Pages {
                active: Page::build(lua, &factory, mode, false)?,
                archived: Page::build(lua, &factory, mode, true)?,
            })
        };
        Ok(Box::new(Self {
            active: pages("active")?,
            hosts: pages("hosts")?,
            members: pages("members")?,
            sessions: pages("sessions")?,
        }))
    }
}
