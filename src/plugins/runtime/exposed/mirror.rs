//! Keep corresponding data tables in sync around each call. Remembering
//! identities preserves aliases, including nested tables captured by a Lua
//! closure before the operator attached. No remote function is a data value.
use super::{Error, Lua, MultiValue, Table, Value, lua, payload};
use mlua::{LuaSerdeExt, Result, SerializeOptions};

const LIVE: usize = 0;
const CONSOLE: usize = 1;
type Pair = [Table; 2];

pub(super) struct Mirror {
    roots: Pair,
    pairs: Vec<Pair>,
}

impl Mirror {
    pub(super) fn new(vm: &Lua, live: &Table) -> Result<Self> {
        let roots = [live.clone(), vm.create_table()?];
        let mut this = Self {
            pairs: vec![roots.clone()],
            roots,
        };
        this.refresh(vm)?;
        Ok(this)
    }

    pub(super) fn tables(&self) -> &Table {
        &self.roots[CONSOLE]
    }

    pub(super) fn commit(&mut self, live: &Lua) -> Result<()> {
        self.sync(live, LIVE)
    }

    pub(super) fn refresh(&mut self, vm: &Lua) -> Result<()> {
        self.sync(vm, CONSOLE)
    }

    fn sync(&mut self, target: &Lua, to: usize) -> Result<()> {
        let source = &self.roots[1 - to];
        // Validate the entire graph and its shape before changing a field.
        payload::copy(Value::Table(source.clone()))
            .map_err(|_| Error::runtime("expected bounded plain export data"))?;
        let mut plan = Plan::default();
        plan.table(target, to, source, &self.pairs)?;
        // A timeout during traversal must not partially clear a live table.
        // Leave unchanged entries untouched, especially on inspection.
        lua::check_budget(target).map_err(Error::external)?;
        if to == LIVE {
            super::check_target(target)?;
        }
        for (table, key, value) in plan.writes {
            table.raw_set(key, value)?;
        }
        self.pairs = plan.seen;
        Ok(())
    }
}

#[derive(Default)]
struct Plan {
    seen: Vec<Pair>,
    writes: Vec<(Table, Value, Value)>,
}

impl Plan {
    fn table(&mut self, target: &Lua, to: usize, src: &Table, known: &[Pair]) -> Result<Table> {
        let from = 1 - to;
        if let Some(pair) = self.seen.iter().find(|pair| pair[from] == *src) {
            return Ok(pair[to].clone());
        }
        let pair = match known.iter().find(|pair| pair[from] == *src) {
            Some(pair) => pair.clone(),
            None => {
                let mut pair = [src.clone(), src.clone()];
                pair[to] = target.create_table()?;
                pair
            }
        };
        let dest = pair[to].clone();
        self.seen.push(pair);
        let mut keys = Vec::new();
        for entry in src.pairs::<Value, Value>() {
            lua::check_budget(target).map_err(Error::external)?;
            let (key, value) = entry?;
            let key = scalar(target, key)?;
            let value = match value {
                Value::Table(table) => Value::Table(self.table(target, to, &table, known)?),
                v => scalar(target, v)?,
            };
            if dest.raw_get::<Value>(&key)? != value {
                self.writes.push((dest.clone(), key.clone(), value));
            }
            keys.push(key);
        }
        for key in dest.pairs::<Value, Value>() {
            let (key, _) = key?;
            if !keys.contains(&key) {
                self.writes.push((dest.clone(), key, Value::Nil));
            }
        }
        Ok(dest)
    }
}

fn scalar(target: &Lua, v: Value) -> Result<Value> {
    Ok(match v {
        Value::String(s) => Value::String(target.create_string(s.as_bytes())?),
        Value::Nil | Value::Integer(_) | Value::Boolean(_) | Value::Number(_) => v,
        _ => return Err(Error::runtime("expected a plain value")),
    })
}

pub(super) fn arguments(target: &Lua, values: MultiValue) -> Result<MultiValue> {
    if values.len() > 16 {
        return Err(Error::runtime("at most 16 live arguments or results"));
    }
    let mut out = MultiValue::new();
    for value in values {
        lua::check_budget(target).map_err(Error::external)?;
        let data = payload::copy(value)
            .map_err(|_| Error::runtime("expected bounded plain arguments or results"))?;
        out.push_back(
            target.to_value_with(
                &data,
                SerializeOptions::new()
                    .set_array_metatable(false)
                    .serialize_unit_to_null(false),
            )?,
        );
    }
    Ok(out)
}
