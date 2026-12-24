//! Scratch evaluation owns a VM separate from every plugin, draft and reader.
//! Only the public projection below crosses into it. No API handle, profile,
//! plugin source or diagnostic sink is installed here.
use super::lua;
use mlua::{
    ChunkMode, Error, HookTriggers, Lua, LuaSerdeExt, MultiValue, SerializeOptions, Value, VmState,
};
use serde::Serialize;

#[cfg(test)]
mod tests;

pub(crate) const MAX_SOURCE: usize = 16 * 1024;
const MAX_OUTPUT: usize = 4096;
const MAX_LINES: usize = 64;

#[derive(Default)]
pub(crate) struct Context {
    pub windows: Vec<Window>,
    pub threads: Vec<Thread>,
}

#[derive(Serialize)]
pub(crate) struct Window {
    pub id: u64,
    pub name: Option<String>,
    pub focused: bool,
    pub width: usize,
    pub height: usize,
}

#[derive(Serialize)]
pub(crate) struct Thread {
    pub execution_host: String,
    pub thread_id: String,
    pub thread_name: String,
    pub status: String,
    pub online: bool,
}

pub(crate) struct Output {
    pub text: String,
    pub failed: bool,
}

impl std::fmt::Debug for Output {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConsoleOutput")
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

pub(crate) struct Evaluator {
    vm: Lua,
}

// Lua 5.1 shares the process RNG across VMs and its native table helpers
// can traverse enormous sparse ranges without ever running the Lua hook.
// Scratch always enforces the limits. A local plugin gets a private switch
// so even aliases captured before orb.dev.expose obey them during a call.
pub(super) fn guard_natives(vm: &Lua, live: Option<&mlua::Table>) -> mlua::Result<()> {
    vm.load(
        r#"
        local live = ...
        local assert = assert
        if live then
            local random, seed = math.random, math.randomseed
            math.random = function(...)
                assert(not live[1], "random unavailable")
                return random(...)
            end
            math.randomseed = function(...)
                assert(not live[1], "randomseed unavailable")
                return seed(...)
            end
        else
            math.random, math.randomseed = nil, nil
        end

        -- Native tostring and non-string errors include process addresses.
        local kind, show, raise = type, tostring, error
        local function safe(v)
            local k = kind(v)
            if k == "function" or k == "table" then return "<" .. k .. ">" end
            return v
        end
        tostring = function(...)
            if live and not live[1] then return show(...) end
            return show(safe(...))
        end
        if not live then
            error = function(v, level)
                if level == nil then level = 1 end
                if level > 0 then level = level + 1 end
                raise(safe(v), level)
            end
        end

        local insert, remove, sort, expand = table.insert, table.remove, table.sort, unpack
        local function bounded(t)
            assert(#t <= 65536, "table limit exceeded")
            return t
        end
        table.insert = function(t, ...)
            if live and not live[1] then return insert(t, ...) end
            return insert(bounded(t), ...)
        end
        table.remove = function(t, ...)
            if live and not live[1] then return remove(t, ...) end
            return remove(bounded(t), ...)
        end
        local function less(a, b) return a < b end
        table.sort = function(t, compare)
            if live and not live[1] then return sort(t, compare) end
            if compare == nil then compare = less end
            return sort(bounded(t), compare)
        end
        unpack = function(t, first, last)
            if live and not live[1] then return expand(t, first, last) end
            if first == nil then first = 1 end
            if last == nil then last = #t end
            assert(first >= -65536 and first <= 65536 and last >= -65536 and last <= 65536,
                "table limit exceeded")
            return expand(t, first, last)
        end
        "#,
    )
    .set_name("=console helpers")
    .set_mode(ChunkMode::Text)
    .call::<()>(live)
}

pub(super) fn console_hook(vm: &Lua) -> mlua::Result<()> {
    // A tight loop of native calls can consume considerable time before
    // the instruction hook fires. Also check the clock at call boundaries.
    vm.set_hook(
        HookTriggers::new().on_calls().every_nth_instruction(1000),
        |lua, _| {
            lua::check_budget(lua).map_err(Error::external)?;
            Ok(VmState::Continue)
        },
    )
}

impl Evaluator {
    // The live console binds scoped functions in a fresh evaluator. Its
    // interpreter never shares globals or a registry with the plugin.
    pub(super) fn vm(&self) -> &Lua {
        &self.vm
    }

    pub fn new() -> anyhow::Result<Self> {
        let vm = lua::restricted()?;
        guard_natives(&vm, None)?;
        let orb = vm.create_table()?;
        orb.set("api_version", crate::plugins::API_VERSION)?;
        let context = vm.create_table()?;
        context.set(
            "windows",
            vm.create_function(|lua, ()| project(lua, |c| &c.windows))?,
        )?;
        context.set(
            "threads",
            vm.create_function(|lua, ()| project(lua, |c| &c.threads))?,
        )?;
        orb.set("context", context)?;
        vm.globals().set("orb", orb)?;
        vm.globals().set(
            "print",
            vm.create_function(|lua, args: MultiValue| {
                let mut capture = lua.app_data_mut::<Capture>().expect("active evaluation");
                capture.write(lua, args)?;
                capture.printed = capture.text.len();
                Ok(())
            })?,
        )?;
        console_hook(&vm)?;
        Ok(Self { vm })
    }

    pub fn evaluate(&mut self, source: &str, context: Context) -> Output {
        if source.len() > MAX_SOURCE {
            return failure("source limit exceeded (16 KiB)");
        }
        let expression;
        let chunk = if let Some(expr) = source.trim_start().strip_prefix('=') {
            if expr.trim().is_empty() {
                return failure("expected an expression after =");
            }
            expression = format!("return {expr}");
            &expression
        } else {
            source
        };
        let vm = &self.vm;
        vm.set_app_data(context);
        vm.set_app_data(Capture::default());
        let result = lua::reset_budget(vm)
            .map_err(Error::external)
            .and_then(|_| {
                vm.load(chunk)
                    .set_name("=scratch")
                    .set_mode(ChunkMode::Text)
                    .call::<MultiValue>(())
            });
        vm.remove_app_data::<Context>();
        let mut capture = vm.remove_app_data::<Capture>().expect("active evaluation");
        let result = result.and_then(|values| {
            if !values.is_empty() {
                capture.write(vm, values)?;
            }
            lua::check_budget(vm).map_err(Error::external)
        });
        if let Err(error) = result {
            let mut reason = &error;
            while let Some(cause) = reason.parent() {
                reason = cause;
            }
            let error = match reason {
                Error::MemoryError(_) => {
                    // A global can pin nearly the entire heap. Collecting
                    // unreachable values cannot make the next chunk usable.
                    if let Ok(fresh) = Self::new() {
                        *self = fresh;
                        failure("memory limit exceeded (16 MiB) · scratch globals reset")
                    } else {
                        failure("memory limit exceeded · reset the console")
                    }
                }
                Error::RuntimeError(message) | Error::SyntaxError { message, .. } => {
                    failure(message)
                }
                other => failure(&other.to_string()),
            };
            return capture.with_error(error);
        }
        Output {
            text: if capture.lines == 0 {
                "OK".into()
            } else {
                capture.text
            },
            failed: false,
        }
    }
}

// Read the current snapshot even when a previous chunk saved the query
// function. Each call returns an independent Lua table.
fn project<T: Serialize>(lua: &Lua, rows: fn(&Context) -> &T) -> mlua::Result<Value> {
    let context = lua.app_data_ref::<Context>().expect("active evaluation");
    lua.to_value_with(
        rows(&context),
        SerializeOptions::new()
            .serialize_none_to_null(false)
            .set_array_metatable(false),
    )
}

pub(super) fn failure(message: &str) -> Output {
    let text: String = message
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(512)
        .filter(|c| !c.is_control())
        .collect();
    Output {
        text: if text.trim().is_empty() {
            "evaluation failed".into()
        } else {
            text
        },
        failed: true,
    }
}

#[derive(Default)]
struct Capture {
    text: String,
    lines: usize,
    printed: usize,
}

fn overflow() -> Error {
    Error::runtime("output limit exceeded (4 KiB or 64 lines)")
}

impl Capture {
    fn write(&mut self, lua: &Lua, values: MultiValue) -> mlua::Result<()> {
        if self.lines == 0 {
            self.lines = 1;
        } else {
            self.push("\n")?;
        }
        for (i, value) in values.into_iter().enumerate() {
            if i != 0 {
                self.push(" ")?;
            }
            self.value(lua, value, 0)?;
        }
        Ok(())
    }

    fn with_error(self, mut error: Output) -> Output {
        // Keep only whole print calls. The diagnostic takes priority when
        // the two together would exceed either display budget.
        let printed = &self.text[..self.printed];
        if !printed.is_empty()
            && printed.len() + 1 + error.text.len() <= MAX_OUTPUT
            && printed.matches('\n').count() + 2 <= MAX_LINES
        {
            error.text = format!("{printed}\n{}", error.text);
        }
        error
    }

    fn push(&mut self, text: &str) -> mlua::Result<()> {
        if text.len() > MAX_OUTPUT - self.text.len() {
            return Err(overflow());
        }
        for c in text.chars() {
            if c == '\n' {
                self.lines += 1;
                if self.lines > MAX_LINES {
                    return Err(overflow());
                }
            } else if c.is_control() {
                continue;
            }
            self.text.push(c);
        }
        Ok(())
    }

    // Traverse plain entries only. Never invoke user-defined formatting or
    // retain a returned value, even when a table contains itself.
    fn value(&mut self, lua: &Lua, value: Value, depth: usize) -> mlua::Result<()> {
        // Lua hooks cannot interrupt Rust traversal. A sparse table can take
        // substantial time to scan even when it produces very little output.
        lua::check_budget(lua).map_err(Error::external)?;
        match value {
            Value::String(s) => {
                let bytes = s.as_bytes();
                if bytes.len() > MAX_OUTPUT {
                    return Err(overflow());
                }
                self.push(&String::from_utf8_lossy(&bytes))
            }
            Value::Table(t) if depth < 3 => {
                self.push("{")?;
                for (i, pair) in t.pairs::<Value, Value>().enumerate() {
                    let (key, value) = pair?;
                    if i != 0 {
                        self.push(", ")?;
                    }
                    self.value(lua, key, depth + 1)?;
                    self.push("=")?;
                    self.value(lua, value, depth + 1)?;
                }
                self.push("}")
            }
            Value::Nil | Value::Boolean(_) | Value::Integer(_) | Value::Number(_) => {
                self.push(&value.to_string()?)
            }
            _ => self.push(&format!("<{}>", value.type_name())),
        }
    }
}
