//! The offline fixture has a single synthetic window and no other plugins.
use super::{
    Bus, CallbackErrors, LIMIT, Plugin, Queue, Scope, Signal, Source, Summary, Window, config,
};
use anyhow::{Context, Result, ensure};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::plugins::runtime) struct FixtureEvent {
    name: String,
    tab: Option<String>,
    window: Option<String>,
    index: Option<usize>,
    buffer: Option<String>,
    revision: Option<u64>,
}

pub(in crate::plugins::runtime) fn replay(
    plugin: &Plugin,
    errors: &CallbackErrors,
    threads: &[Summary],
    events: Vec<FixtureEvent>,
) -> Result<()> {
    ensure!(events.len() <= LIMIT, "too many fixture events");
    for e in events {
        let tab = e.tab.unwrap_or_else(|| "main".into());
        let window = e.window.unwrap_or_else(|| "main".into());
        config::dashboard_name(&tab)?;
        config::dashboard_name(&window)?;
        let index = || {
            e.index
                .and_then(|n| n.checked_sub(1))
                .filter(|&i| i < threads.len())
                .context("invalid fixture thread index")
        };
        let signal = match e.name.as_str() {
            "WindowFocused" => Signal::Focus,
            "ThreadSelected" => Signal::Selected(index()?),
            "BufferChanged" => {
                let name = e.buffer.as_deref().context("missing buffer")?;
                ensure!(
                    !name.trim().is_empty()
                        && name.len() <= 128
                        && !name.contains(char::is_control),
                    "invalid buffer"
                );
                Signal::Changed(0, e.revision.context("missing revision")?)
            }
            "ThreadEnter" | "ThreadStatusChanged" | "DashboardEnter" => {
                let thread = if e.name == "DashboardEnter" {
                    None
                } else {
                    Some(&threads[index()?])
                };
                for (topic, f) in &plugin.registrations.events {
                    if *topic == e.name {
                        plugin.event(f, thread)?;
                    }
                }
                continue;
            }
            _ => anyhow::bail!("unknown fixture event"),
        };
        let scope = Scope::new(
            1,
            tab,
            0,
            vec![Window {
                pane: 1,
                name: window,
                panel: None,
                pinned: false,
                visible: threads.to_vec(),
            }],
        );
        let bus = Bus {
            scope: &scope,
            script: plugin,
            errors,
            source: Source::Fixture(e.buffer.as_deref()),
            rules: &config::Connections::default(),
        };
        bus.run(Some(&signal), vec![], &mut Queue::new())?;
    }
    Ok(())
}
