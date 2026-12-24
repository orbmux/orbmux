//! One bounded history per interactive runtime. Only display text crosses
//! the worker boundary. No Lua values, panel rows or callback inputs are kept.
use super::{Instances, MAX_TEXT, Plugin, api::Callback, plain};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use unicode_segmentation::UnicodeSegmentation;

mod messages;
pub use messages::Message;
pub(super) use messages::{History, install, mark_input, private_input, restricted};

const LIMIT: usize = 32;

struct Failure {
    instance: usize,
    title: String,
    location: String,
    message: String,
    count: usize,
}

#[derive(Default, Clone)]
pub(super) struct CallbackErrors {
    failures: Arc<Mutex<VecDeque<Failure>>>,
    pub messages: History,
}

impl CallbackErrors {
    pub fn capture(
        &self,
        plugin: &Plugin,
        name: &str,
        callback: &Callback,
        error: anyhow::Error,
        query: Option<&str>,
    ) -> anyhow::Error {
        self.messages.callback(plugin, name, callback);
        // A VM can repeat earlier input in a later failure, including in
        // a forged source location. The current input can only be masked
        // while it is still known to the host.
        let private = super::payload::private(plugin);
        let retained = super::debug::evaluated(&plugin.lua)
            || (private_input(&plugin.lua) && query.is_none_or(str::is_empty));
        let (location, message) =
            if plugin.previews.granted() || plugin.previews.retired() || private {
                let (location, _) = describe(callback, "", None);
                (location, "details hidden for preview access".to_owned())
            } else if retained {
                let (location, _) = describe(callback, "", None);
                (location, "details hidden after private input".to_owned())
            } else {
                describe(callback, &format!("{error:#}"), query)
            };
        // A message or export name can itself be derived from an excerpt.
        let name = if private || retained {
            "callback"
        } else {
            name
        };
        let notice = anyhow::anyhow!("{} {name}: {location}: {message}", plugin.name);
        self.record(Failure {
            instance: plugin.order,
            title: plain(&format!("{} · {name}", plugin.name)),
            location,
            message,
            count: 1,
        });
        notice
    }

    fn record(&self, mut failure: Failure) {
        let mut history = self.failures.lock().unwrap();
        if let Some(index) = history.iter().position(|old| {
            old.instance == failure.instance
                && old.title == failure.title
                && old.location == failure.location
        }) {
            failure.count = history.remove(index).unwrap().count.saturating_add(1);
        }
        history.push_front(failure);
        history.truncate(LIMIT);
    }

    pub fn retain_active(&self, instances: &Instances) {
        // Load order uniquely identifies a VM, including a previous working
        // one retained when a replacement group fails to load.
        self.failures.lock().unwrap().retain(|failure| {
            instances.entries.values().any(|entry| {
                entry
                    .plugin
                    .as_ref()
                    .is_some_and(|p| p.order == failure.instance)
            })
        });
    }

    pub fn report(&self) -> Vec<String> {
        let history = self.failures.lock().unwrap();
        if history.is_empty() {
            return vec![];
        }
        let mut lines = vec!["Callback errors · this client".into()];
        for failure in history.iter() {
            lines.push(if failure.count > 1 {
                format!("{} (×{})", failure.title, failure.count)
            } else {
                failure.title.clone()
            });
            lines.push(format!("  {}", failure.location));
            lines.push(format!("  {}", failure.message));
        }
        lines.push(String::new());
        lines
    }
}

// Lua reports a source location on the first line for script errors, and
// in the traceback for errors raised by a Rust API called from Lua.
fn source_line(line: &str) -> Option<(&str, usize, &str)> {
    let line = line.trim_start();
    let (path, rest) = line.split_at(line.find(".lua:")? + ".lua".len());
    if path.contains('/')
        && !["plugin/", "lua/", "..."]
            .iter()
            .any(|prefix| path.starts_with(prefix))
    {
        return None;
    }
    let (number, message) = rest[1..].split_once(':')?;
    Some((path, number.parse().ok()?, message.trim_start()))
}

fn describe(callback: &Callback, error: &str, query: Option<&str>) -> (String, String) {
    let info = callback.function.info();
    let source = info.source.as_deref().and_then(|s| s.strip_prefix('@'));
    let mut lines = error.lines();
    let first = lines.next().unwrap_or_default();
    let first = first.strip_prefix("runtime error: ").unwrap_or(first);
    let origin = source_line(first);
    let message = origin.map_or(first, |(_, _, text)| text);
    // error(query .. ".lua:3: ...", 0) can forge a filename. With typed
    // input in scope only trust a path confirmed by the Lua callback.
    let reported = origin
        .or_else(|| lines.find_map(source_line))
        .filter(|(path, _, _)| {
            query.is_none_or(str::is_empty) || info.short_src.as_deref() == Some(*path)
        });
    let location = match reported {
        Some((path, line, _)) => {
            let file = source
                .filter(|_| info.short_src.as_deref() == Some(path))
                .unwrap_or(path);
            format!("{file}:{line}")
        }
        // A bad return value is diagnosed after the Lua stack has unwound.
        None => match (source, info.line_defined) {
            (Some(file), Some(line)) => format!("{file}:{line} (definition)"),
            _ => callback
                .registration
                .as_ref()
                .map(|site| format!("{site} (registration)"))
                .unwrap_or_else(|| "native callback".into()),
        },
    };
    // Rust result validation cannot echo a picker query. A query like
    // "duplicate" should leave "duplicate thread" readable.
    let message = if error.starts_with("runtime error: ")
        && let Some(q) = query.map(plain).filter(|q| !q.trim().is_empty())
    {
        // Include enough lookahead to mask a query straddling the cutoff.
        let prefix = crate::plugins::git::plain(message, 2 * MAX_TEXT);
        // While the user types, a short query like "a" also occurs inside
        // unrelated words in the diagnostic.
        if q.chars().count() <= 2 {
            let masked: String = prefix
                .split_word_bounds()
                .map(|word| if word == q { "<query>" } else { word })
                .collect();
            plain(&masked)
        } else {
            plain(&prefix.replace(&q, "<query>"))
        }
    } else {
        plain(message)
    };
    (plain(&location), message)
}
