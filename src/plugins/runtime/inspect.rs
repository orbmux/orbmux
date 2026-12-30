//! Inspect the actual mounted declaration and winning registrations. No callback
//! runs here, and a deferred plugin stays deferred.
use super::{Location, View, Worker, api::Callback, plain};
use std::collections::BTreeMap;

pub(crate) struct Entry {
    pub label: String,
    pub location: Option<Location>,
}

#[derive(Default)]
pub(crate) struct Snapshot {
    pub owner: Option<String>,
    pub buffer: Option<String>,
    pub local: Vec<Entry>,
    pub keys: BTreeMap<String, Entry>,
    pub handlers: Vec<Entry>,
}

// Only names registered at load time can leave the worker. Window titles,
// buffer labels and callback data may have come from private input.
pub(super) fn handler_names(regs: &super::api::Registrations) -> Vec<String> {
    let mut names = Vec::new();
    for (kind, factories) in [
        ("view", &regs.views),
        ("dashboard", &regs.dashboards),
        ("reader", &regs.readers),
        ("composer", &regs.composers),
    ] {
        names.extend(factories.keys().map(|name| format!("{kind} {name}")));
    }
    names.extend(regs.events.iter().map(|(name, _)| format!("event {name}")));
    if regs.lifecycle.is_some() {
        // Keep individual hook names for diagnostics about actual executions.
        names.push("lifecycle hooks registered".into());
    }
    names
}

impl Worker {
    fn command_entry(&self, name: &str, owner: &str) -> Entry {
        let command = self
            .instances
            .entries
            .get(owner)
            .and_then(|i| i.plugin.as_ref())
            .and_then(|p| p.registrations.commands.get(name));
        let label = format!(":{name} · {owner}");
        match command {
            Some((handler, _)) => self.entry(owner, &label, handler),
            None => Entry {
                label: plain(&format!("{label} · deferred")),
                location: None,
            },
        }
    }

    fn entry(&self, owner: &str, label: &str, callback: &Callback) -> Entry {
        // A renderer returned in a table is decoded after its factory returns.
        // There is no live registration frame in that case.
        let location = if callback.registration.is_some() {
            self.location(owner, callback.registration.as_deref())
        } else {
            self.definition(owner, callback)
        };
        Entry {
            label: plain(label),
            location,
        }
    }

    fn definition(&self, owner: &str, callback: &Callback) -> Option<Location> {
        let info = callback.function.info();
        let path = info.source.as_deref()?.strip_prefix('@')?;
        let site = format!("{path}:{}", info.line_defined?);
        let mut location = self.location(owner, Some(&site))?;
        location.label.push_str(" (definition)");
        Some(location)
    }

    pub(super) fn inspect(&self, pane: u64, panel: Option<u64>) -> Snapshot {
        let mut out = Snapshot::default();
        if let Some(panel) = panel
            .and_then(|id| self.panels.get(&id))
            .filter(|p| p.pane == pane)
            && let Ok(callbacks) = self.callbacks(&panel.owner)
        {
            let owner = &panel.owner;
            out.owner = Some(owner.clone());
            let regs = &callbacks.plugin.registrations;
            match &panel.view {
                View::Buffer(d) => {
                    out.buffer = Some(if d.public_labels {
                        d.name.clone()
                    } else {
                        "private".into()
                    });
                    // These are the styled bindings, after aliases, swaps and removals.
                    for (key, desc) in d.descriptions() {
                        if d.filter && key == '/' {
                            continue;
                        }
                        if let Ok(callback) = d.mapping(key) {
                            let key = if key == ' ' {
                                "Space".into()
                            } else {
                                key.to_string()
                            };
                            let label =
                                if !d.public_labels && super::payload::private(callbacks.plugin) {
                                    "local key".into()
                                } else if d.public_labels && !desc.is_empty() {
                                    format!("{key}  {desc}")
                                } else {
                                    key
                                };
                            out.local.push(self.entry(owner, &label, callback));
                        }
                    }
                    if let Some(name) = &d.factory
                        && let Some(factory) = regs.views.get(name)
                    {
                        out.local
                            .push(self.entry(owner, &format!("view {name}"), factory));
                    }
                    if let Some(slot) = &panel.dashboard {
                        let page = slot.split_once('/').map(|(page, _)| page);
                        if let Ok(homes) = self.info.page_homes(page)
                            && let Some((_, choice)) = homes
                                .iter()
                                .find(|(name, _)| name.as_deref().unwrap_or_default() == slot)
                            && let Some(factory) = regs.dashboards.get(&choice.view)
                        {
                            out.local.push(self.entry(
                                owner,
                                &format!("dashboard {}", choice.view),
                                factory,
                            ));
                        }
                    }
                    if let Some(callback) = d.regions.as_ref().or(d.render.as_ref()) {
                        out.local.push(self.entry(owner, "draw", callback));
                    }
                }
                View::Threads { filter, .. } => out.local.push(self.entry(owner, "filter", filter)),
                View::Picker {
                    items, on_select, ..
                } => {
                    out.local.push(self.entry(owner, "picker", items));
                    if let Some(select) = on_select {
                        out.local
                            .push(self.entry(owner, "picker.on_select", select));
                    }
                }
            }
        }
        for (lhs, binding) in &self.info.keys {
            let owner = &binding.owner;
            let instance = self.instances.entries.get(owner);
            // Plug declarations reserve their keys before Lua registrations.
            // Worker::key resolves the command through the winning command
            // table, even when the owner also mapped this chord in Lua.
            if let Some(command) = &binding.target
                && instance.is_some_and(|i| i.node.keys.iter().any(|key| key.lhs == *lhs))
            {
                let entry = match self.info.commands.get(command) {
                    Some(target) => self.command_entry(command, &target.owner),
                    None => Entry {
                        label: plain(&format!("{owner} → :{command} · deferred")),
                        location: None,
                    },
                };
                out.keys.insert(lhs.clone(), entry);
                continue;
            }
            let registration = instance
                .and_then(|instance| instance.plugin.as_ref())
                .and_then(|p| p.registrations.keys.get(lhs))
                .and_then(|(action, _)| action.registration());
            let label = match &binding.target {
                Some(command) => format!("{owner} → :{command}"),
                None => owner.clone(),
            };
            out.keys.insert(
                lhs.clone(),
                Entry {
                    label: plain(&label),
                    location: self.location(owner, registration),
                },
            );
        }
        for (owner, instance) in &self.instances.entries {
            let Some(plugin) = &instance.plugin else {
                continue;
            };
            let regs = &plugin.registrations;
            for (event, handler) in &regs.events {
                out.handlers
                    .push(self.entry(owner, &format!("{event} · {owner}"), handler));
            }
            if self.info.statusline.as_ref() == Some(owner)
                && let Some(handler) = &regs.statusline
            {
                out.handlers
                    .push(self.entry(owner, &format!("statusline · {owner}"), handler));
            }
            for (role, choice, factories) in [
                ("reader", &self.info.reader, &regs.readers),
                ("composer", &self.info.composer, &regs.composers),
            ] {
                if let Some(Ok(choice)) = choice
                    && &choice.plugin == owner
                    && let Some(handler) = factories.get(&choice.view)
                {
                    let label = if choice.view == role {
                        format!("{role} · {owner}")
                    } else {
                        format!("{role} {} · {owner}", choice.view)
                    };
                    out.handlers.push(self.entry(owner, &label, handler));
                }
            }
        }
        for (name, binding) in &self.info.commands {
            out.handlers.push(self.command_entry(name, &binding.owner));
        }
        out
    }
}
