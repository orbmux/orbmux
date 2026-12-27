//! A grant lives exactly as long as one Lua VM. Cloned registries share
//! this handle so the client can revoke access even with a full worker queue.
use super::{Node, Source, Worker, source::SourceRoot};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

#[derive(Clone, Debug)]
pub struct Access {
    state: Arc<AtomicU8>,
    pub source: Arc<str>,
}

const OFF: u8 = 0;
const ON: u8 = 1;
const RETIRED: u8 = 2;

impl Access {
    // Keep the source that actually loaded. A failed replacement can
    // leave another revision in the lockfile or a changed local alias.
    pub(super) fn new(node: &Node, root: &SourceRoot) -> Self {
        let label = match &node.source {
            Source::Bundled => node.name.clone(),
            Source::Personal(_) => root
                .path
                .join("plugin")
                .join(&node.name)
                .display()
                .to_string(),
            Source::Local(_) => root.path.display().to_string(),
            Source::Git(url) => format!("{url} {}", root.commit.as_deref().unwrap_or_default()),
            Source::Script { source, path } => format!(
                "{source} · {} · {}",
                path.display(),
                root.commit.as_deref().unwrap_or_default()
            ),
        };
        Self {
            state: Arc::default(),
            source: label.into(),
        }
    }

    pub fn grant(&self) -> bool {
        self.state
            .compare_exchange(OFF, ON, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    pub fn granted(&self) -> bool {
        self.state.load(Ordering::SeqCst) == ON
    }

    pub fn revoke(&self) -> bool {
        self.state
            .compare_exchange(ON, RETIRED, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    pub fn retired(&self) -> bool {
        self.state.load(Ordering::SeqCst) == RETIRED
    }

    pub(super) fn unchanged(&self, granted: bool) -> bool {
        self.state.load(Ordering::SeqCst) == if granted { ON } else { OFF }
    }

    pub(super) fn retire(&self) {
        self.state.store(RETIRED, Ordering::SeqCst);
    }
}

impl Worker {
    // Drop callbacks as well as the VM. Even a failed reload must not
    // resurrect a closure that may have retained private text.
    pub(super) fn retire_previews(&mut self, reload: bool) {
        if self.remove_retired(reload) && !reload {
            self.announce();
        }
    }

    pub(super) fn remove_retired(&mut self, reload: bool) -> bool {
        let mut removed = false;
        for (name, access) in &self.info.previews {
            if reload {
                if let Some(plugin) = self
                    .instances
                    .entries
                    .get(name)
                    .and_then(|e| e.plugin.as_ref())
                {
                    super::debug::invalidate(&plugin.lua);
                }
                access.revoke();
            }
            if access.retired() {
                self.panels.retain(|_, panel| &panel.owner != name);
                self.instances.entries.remove(name);
                if matches!(&self.info.reader, Some(Ok(reader)) if &reader.plugin == name) {
                    self.info.reader = Some(Err(format!("Reader {name} unloaded")));
                }
                if matches!(&self.info.composer, Some(Ok(composer)) if &composer.plugin == name) {
                    self.info.composer = Some(Err(format!("Composer {name} unloaded")));
                }
                if let Some(policy) = &self.info.attachment {
                    for (page, layout) in &policy.layouts {
                        if layout
                            .windows()
                            .iter()
                            .any(|(_, home)| &home.plugin == name)
                        {
                            let prefix = format!("{page}/");
                            self.info
                                .attachment_errors
                                .insert(page.clone(), "OrbAttached layout unloaded".into());
                            self.prepared.retain(|slot, _| {
                                !slot.as_ref().is_some_and(|s| s.starts_with(&prefix))
                            });
                            self.panels.retain(|_, panel| {
                                !panel
                                    .dashboard
                                    .as_ref()
                                    .is_some_and(|s| s.starts_with(&prefix))
                            });
                        }
                    }
                }
                if self
                    .info
                    .homes()
                    .iter()
                    .any(|(_, choice)| &choice.plugin == name)
                {
                    self.prepared
                        .retain(|slot, _| slot.as_ref().is_some_and(|s| s.contains('/')));
                    self.panels.retain(|_, panel| {
                        panel.dashboard.as_ref().is_none_or(|s| s.contains('/'))
                    });
                    self.info.recovering_layout = self.info.layout.take().is_some();
                    self.info.dashboard = Some(Err(format!("Dashboard {name} unloaded")));
                }
                removed = true;
            }
        }
        removed
    }
}
