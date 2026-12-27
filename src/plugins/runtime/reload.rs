//! A named reload runs between jobs on the Lua worker. Until commit, all
//! factories and draws use candidate VMs and cannot mutate live panels.
use super::*;
use crate::ui::thread::{ComposerLayout, ReaderLayout};
use std::collections::HashSet;

pub(crate) const MAX_DOCUMENTS: usize = 64;

#[derive(Default)]
pub(crate) struct Request {
    pub name: String,
    pub watch: Option<[u8; 32]>,
    pub frames: BTreeMap<u64, Frame>,
    pub documents: HashSet<attachment::Document>,
    pub readers: BTreeMap<u64, (reader::View, Vec<reader::Entry>)>,
    pub composers: BTreeMap<u64, composer::View>,
    pub statuslines: BTreeMap<u64, (StatusCounts, usize)>,
}

// Only public inputs. Never transfer excerpt snapshots or private editor data.
#[derive(Clone, Default)]
pub(crate) struct Frame {
    pub width: usize,
    pub height: usize,
    pub counts: StatusCounts,
    pub dashboard: Option<Arc<dashboard::Snapshot>>,
    pub threads: Vec<Summary>,
    pub query: Option<String>,
    pub initial: bool,
    pub selected: Option<String>,
}

#[derive(Debug)]
pub(crate) struct Update {
    pub registry: Registry,
    pub changed: BTreeSet<String>,
    pub panels: BTreeMap<u64, Replacement>,
    pub roles: BTreeMap<u64, Roles>,
    pub error: Option<String>,
}

#[derive(Default)]
pub(crate) struct Roles {
    pub reader: Option<(reader::View, ReaderLayout)>,
    pub composer: Option<(composer::View, ComposerLayout)>,
    pub statusline: Option<String>,
}

impl std::fmt::Debug for Roles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Roles").finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub(crate) struct Replacement {
    pub id: u64,
    pub spec: BufferSpec,
    pub canvas: Option<canvas::Canvas>,
    pub regions: Option<regions::Layout>,
}

struct Candidate {
    decl: buffers::Declaration,
    canvas: Option<canvas::Canvas>,
    regions: Option<regions::Layout>,
}

fn dashboard_choice<'a>(
    info: &'a Registry,
    slot: &Option<String>,
) -> Result<(&'a config::Dashboard, bool)> {
    let page = slot
        .as_deref()
        .and_then(|s| s.split_once('/'))
        .map(|(p, _)| p);
    let (_, choice) = info
        .page_homes(page)?
        .into_iter()
        .find(|(name, _)| name == slot)
        .context("dashboard window changed")?;
    Ok((choice, page.is_some()))
}

fn dashboard_factory(
    info: &Registry,
    staged: &Instances,
    errors: &CallbackErrors,
    slot: &Option<String>,
    id: Option<uuid::Uuid>,
) -> Result<Option<buffers::Declaration>> {
    let (choice, attached) = dashboard_choice(info, slot)?;
    let Some(entry) = staged.entries.get(&choice.plugin) else {
        return Ok(None);
    };
    let callbacks = Callbacks {
        plugin: entry.plugin.as_ref().context("dashboard unloaded")?,
        errors,
    };
    let declaration = callbacks
        .dashboard_factory(&choice.view, attached, id)
        .with_context(|| format!("Dashboard {}/{}", choice.plugin, choice.view))?;
    Ok(Some(declaration.styled(&info.styles, slot.as_deref())?))
}

impl Candidate {
    fn draw(
        callbacks: Callbacks<'_>,
        old: &buffers::Declaration,
        decl: buffers::Declaration,
        mut frame: Frame,
    ) -> Result<Self> {
        // Named reload already pins the owner and source. Match the rest
        // of the client's view identity before Lua sees the old filter.
        // Keep initial=false for a cleared selection, even on a new board.
        if old.name != decl.name || old.threads != decl.threads || old.filter != decl.filter {
            frame.query = None;
            frame.selected = None;
        }
        let (canvas, regions) = Self::draw_frame(callbacks, &decl, frame)?;
        Ok(Self {
            decl,
            canvas,
            regions,
        })
    }

    fn draw_frame(
        callbacks: Callbacks<'_>,
        decl: &buffers::Declaration,
        frame: Frame,
    ) -> Result<(Option<canvas::Canvas>, Option<regions::Layout>)> {
        let visible = frame.width > 0 && frame.height > 0;
        let mut canvas = None;
        let mut regions = None;
        if visible && let Some(render) = &decl.render {
            canvas = Some(callbacks.render(
                render,
                canvas::Input {
                    width: frame.width,
                    height: frame.height,
                    counts: frame.counts,
                },
            )?);
        }
        if visible && decl.regions.is_some() {
            let mut input = regions::Input {
                dashboard: frame.dashboard,
                width: frame.width,
                height: frame.height,
                initial: frame.initial,
                selected: frame.selected,
                movement: None,
                threads: frame.threads,
                query: frame.query,
            };
            input.prepare(decl);
            regions = Some(callbacks.regions(decl, input)?);
        }
        Ok((canvas, regions))
    }
}

impl Worker {
    // Match homes by layout slot, even if the new revision changed owner or
    // view name. Another client may be able to draw this same disk revision.
    pub(super) fn draw_profile(
        &self,
        staged: &Instances,
        request: &Request,
        info: &Registry,
        prepared: &BTreeMap<Option<String>, buffers::Declaration>,
    ) -> Result<()> {
        self.stage_roles(staged, request, info)?;
        for (slot, decl) in prepared {
            if decl.render.is_none() && decl.regions.is_none() {
                continue;
            }
            let (choice, _) = dashboard_choice(info, slot)?;
            let plugin = staged
                .entries
                .get(&choice.plugin)
                .and_then(|entry| entry.plugin.as_ref())
                .context("dashboard unloaded")?;
            let draw = |frame| {
                Candidate::draw_frame(
                    Callbacks {
                        plugin,
                        errors: &self.errors,
                    },
                    decl,
                    frame,
                )
                .with_context(|| {
                    format!(
                        "Dashboard {}/{} first draw failed",
                        choice.plugin, choice.view
                    )
                })
            };
            let mut drawn = false;
            for (id, frame) in &request.frames {
                if frame.width > 0
                    && frame.height > 0
                    && self.panels.get(id).and_then(|p| p.dashboard.as_deref())
                        == Some(slot.as_deref().unwrap_or_default())
                {
                    // Even if this slot still has the same owner, the new
                    // revision has no right to its old filter or selection.
                    draw(Frame {
                        width: frame.width,
                        height: frame.height,
                        counts: frame.counts,
                        threads: frame.threads.clone(),
                        dashboard: frame.dashboard.clone(),
                        initial: true,
                        ..Default::default()
                    })?;
                    drawn = true;
                }
            }
            if !drawn {
                // A new slot has no mounted window until the layout commits.
                draw(Frame {
                    width: 80,
                    height: 24,
                    initial: true,
                    dashboard: Some(Arc::default()),
                    ..Default::default()
                })?;
            }
        }
        Ok(())
    }

    fn stage_roles(
        &self,
        staged: &Instances,
        request: &Request,
        registry: &Registry,
    ) -> Result<BTreeMap<u64, Roles>> {
        let mut roles = BTreeMap::<u64, Roles>::new();
        for (reader, role) in [(true, &registry.reader), (false, &registry.composer)] {
            let Some(Ok(choice)) = role else { continue };
            let Some(entry) = staged.entries.get(&choice.plugin) else {
                continue;
            };
            let plugin = entry.plugin.as_ref().context("provider unloaded")?;
            let callbacks = Callbacks {
                plugin,
                errors: &self.errors,
            };
            if reader {
                callbacks
                    .reader_check(&choice.view)
                    .with_context(|| format!("Reader {}/{}", choice.plugin, choice.view))?;
                for (&pane, (view, entries)) in &request.readers {
                    let layout = plugin
                        .reader(&choice.view, view, entries, None)
                        .map_err(|_| anyhow::anyhow!("Reader {} failed", choice.plugin))?;
                    roles.entry(pane).or_default().reader = Some((view.clone(), layout));
                }
            } else {
                callbacks
                    .composer_check(&choice.view)
                    .with_context(|| format!("Composer {}/{}", choice.plugin, choice.view))?;
                for (&pane, &view) in &request.composers {
                    let layout = plugin
                        .composer(&choice.view, view)
                        .map_err(|_| anyhow::anyhow!("Composer {} failed", choice.plugin))?;
                    roles.entry(pane).or_default().composer = Some((view, layout));
                }
            }
        }
        if let Some(owner) = &registry.statusline
            && let Some(plugin) = staged.entries.get(owner).and_then(|e| e.plugin.as_ref())
        {
            let callbacks = Callbacks {
                plugin,
                errors: &self.errors,
            };
            for (&pane, &(counts, width)) in &request.statuslines {
                roles.entry(pane).or_default().statusline =
                    Some(callbacks.statusline(counts, width)?);
            }
        }
        Ok(roles)
    }

    fn replace_local(&mut self, mut request: Request, update: &mut Update) -> Result<()> {
        ensure!(!self.clean, "Clean mode · user Lua disabled");
        if let Some(version) = request.watch {
            self.watch_pending(&request.name, version)
                .then_some(())
                .context(dev::Superseded)?;
        }
        let staged = self.instances.stage_reload(
            &self.roots,
            &self.info,
            &self.leases,
            &request.name,
            request.watch,
        )?;
        let changed: BTreeSet<_> = staged.entries.keys().cloned().collect();
        let mut registry = self.info.clone();
        self.instances.bindings_with(&mut registry, &staged);
        let roles = self.stage_roles(&staged, &request, &registry)?;
        let mut prepared = BTreeMap::new();
        for (slot, old) in &self.prepared {
            if let Some(decl) =
                dashboard_factory(&self.info, &staged, &self.errors, slot, old.view_id)?
            {
                prepared.insert(slot.clone(), decl);
            }
        }
        let mut candidates = BTreeMap::new();
        for (&id, panel) in &self.panels {
            let Some(entry) = staged.entries.get(&panel.owner) else {
                continue;
            };
            let callbacks = Callbacks {
                plugin: entry.plugin.as_ref().context("view owner unloaded")?,
                errors: &self.errors,
            };
            let old = match &panel.view {
                View::Buffer(old) => old,
                _ => anyhow::bail!("{} · close the view and retry", panel.owner),
            };
            let decl = if let Some(slot) = &panel.dashboard {
                dashboard_factory(
                    &self.info,
                    &staged,
                    &self.errors,
                    &(!slot.is_empty()).then(|| slot.clone()),
                    old.view_id,
                )?
                .context("dashboard owner changed")?
            } else {
                let factory = old.factory.as_deref().with_context(|| {
                    format!(
                        "{} · close the view and retry or register a named factory",
                        panel.owner
                    )
                })?;
                callbacks.named_view_for(factory, old.view_id)?
            };
            if decl.panels.is_none() {
                request.documents.insert((
                    panel.owner.clone(),
                    entry.buffer_source(),
                    decl.name.clone(),
                ));
                ensure!(
                    request.documents.len() <= MAX_DOCUMENTS,
                    "Buffer limit reached · discard closed notes in :Plug buffers"
                );
            }
            let frame = request.frames.remove(&id).unwrap_or_default();
            candidates.insert(id, Candidate::draw(callbacks, old, decl, frame)?);
        }

        // All fallible work precedes the swap, including a fresh approval check.
        let versions = staged.watch_versions.clone();
        let retired =
            self.instances
                .commit_reload(&self.roots, &self.info, &self.leases, staged)?;
        for (name, version) in versions {
            self.watch_consumed(&name, version);
        }
        update.changed = changed;
        update.roles = roles;
        self.prepared.extend(prepared);
        for (old, mut candidate) in candidates {
            let mut panel = self.panels.remove(&old).expect("staged panel");
            let spec = self.buffer_spec(&panel.owner, &mut candidate.decl);
            panel.view = View::Buffer(Box::new(candidate.decl));
            self.next_id += 1;
            self.panels.insert(self.next_id, panel);
            update.panels.insert(
                old,
                Replacement {
                    id: self.next_id,
                    spec,
                    canvas: candidate.canvas,
                    regions: candidate.regions,
                },
            );
        }
        self.info.diagnostics.retain(|line| {
            !line
                .split_once(" on_unload:")
                .is_some_and(|(owner, _)| update.changed.contains(owner))
        });
        let cleanup = retired.unload(&self.roots, &self.info, &self.leases);
        self.info.diagnostics.extend(cleanup);
        Ok(())
    }

    pub(super) fn reload_local(&mut self, request: Request) {
        let name = request.name.clone();
        let mut update = Update {
            registry: Registry::default(),
            changed: BTreeSet::new(),
            panels: BTreeMap::new(),
            roles: BTreeMap::new(),
            error: None,
        };
        let watch = request.watch;
        let result = self.replace_local(request, &mut update);
        if result.as_ref().is_err_and(|e| e.is::<dev::Superseded>()) {
            update.registry = self.info.clone();
            let _ = self.tx.send(Reply::LocalReload(Box::new(update)));
            return;
        }
        let owner = if self.info.graph.get(&name).is_some() {
            &name
        } else {
            "client"
        };
        self.errors.messages.reload(owner, result.is_ok());
        // Keep only the current failure for each declared source. A repaired
        // dependency can also clear an earlier failure in a consumer.
        self.info.diagnostics.retain(|line| {
            !line
                .strip_prefix("Reload failed · ")
                .and_then(|line| line.split_once(" · "))
                .is_some_and(|(owner, _)| owner == name || update.changed.contains(owner))
        });
        if let Err(error) = result {
            if let Some(version) = watch {
                self.watch_consumed(&name, version);
            }
            let message = plain(&format!("Reload failed · {name} · {error:#}"));
            if self.info.graph.get(&name).is_some() {
                self.info.retained.insert(name.clone());
                self.info.diagnostics.push(message.clone());
            }
            update.error = Some(message);
            update.changed = self.revoke_invalid();
        } else {
            self.info.retained.retain(|id| !update.changed.contains(id));
        }
        self.retire_changed(&update.changed);
        self.errors.retain_active(&self.instances);
        self.instances.bindings(&mut self.info);
        update.registry = self.info.clone();
        let _ = self.tx.send(Reply::LocalReload(Box::new(update)));
    }

    pub(super) fn revoke_invalid(&mut self) -> BTreeSet<String> {
        let revoked = self
            .instances
            .revoke_invalid(&self.roots, &self.info, &self.leases);
        self.panels
            .retain(|_, panel| !revoked.contains(&panel.owner));
        self.prepared.retain(|slot, _| {
            let page = slot
                .as_deref()
                .and_then(|s| s.split_once('/'))
                .map(|(p, _)| p);
            self.info.page_homes(page).is_ok_and(|homes| {
                homes
                    .into_iter()
                    .any(|(s, home)| s == *slot && !revoked.contains(&home.plugin))
            })
        });
        for role in [&mut self.info.reader, &mut self.info.composer] {
            if let Some(Ok(choice)) = role
                && revoked.contains(&choice.plugin)
            {
                *role = Some(Err(format!("{} unloaded", choice.plugin)));
            }
        }
        revoked
    }

    pub(super) fn retire_changed(&mut self, changed: &BTreeSet<String>) {
        for owner in changed {
            if let Some(access) = self.info.previews.get(owner) {
                access.revoke();
            }
            if let Some(private) = self.private.remove(owner) {
                private.grant.revoke();
            }
        }
        if let Some(scope) = &self.scope
            && scope
                .windows
                .iter()
                .any(|w| w.panel.is_some_and(|id| !self.panels.contains_key(&id)))
        {
            scope.cancel();
            self.scope = None;
        }
    }
}
