//! Interactive timing only decides when to take a step. Both runners apply
//! the same transition, deliver the same callback and count virtual time.
use super::*;
use crate::plugins::runtime::playground::scenario::{self, Checkpoint, Step};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Timeline {
    queue: VecDeque<Step>,
    step: usize,
    at_ms: u64,
    due: Option<Instant>,
}

impl Timeline {
    pub(super) fn load(path: &Path) -> Result<Self> {
        Ok(Self {
            queue: scenario::load(path)?.into(),
            ..Self::default()
        })
    }

    fn schedule(&mut self) {
        self.due = self
            .queue
            .front()
            .map(|step| Instant::now() + Duration::from_millis(step.after_ms));
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.due
    }
}

impl Playground {
    fn step(&mut self, step: Step) -> Result<Checkpoint> {
        let timeline = &mut self.state.timeline;
        let number = timeline.step + 1;
        let at_ms = timeline.at_ms + step.after_ms;
        let checkpoint = step.apply(&mut self.session.dashboard, number, at_ms)?;
        timeline.step = number;
        timeline.at_ms = at_ms;
        let row = self
            .session
            .dashboard
            .threads
            .iter()
            .find(|row| row.address() == checkpoint.target)
            .context("Missing scenario thread")?
            .clone();
        if checkpoint.action.starts_with("agent.") {
            self.session
                .dispatch(Job::Event(events::Event::ThreadStatusChanged(row.clone())))
                .map_err(|_| {
                    anyhow::anyhow!("Scenario step {number} · plugin rejected the event")
                })?;
        }
        self.state.thread.changed(&row);
        self.state.board.invalidate();
        self.filter()
            .map_err(|_| anyhow::anyhow!("Scenario step {number} · filter failed"))?;
        self.state.notice = format!(
            "Step {number} · {} · {} · {}",
            checkpoint.target,
            checkpoint.status,
            if checkpoint.online {
                "online"
            } else {
                "offline"
            }
        );
        Ok(checkpoint)
    }

    pub(super) fn play_command(&mut self, input: &str) -> Result<()> {
        let rows = &self.session.dashboard.threads;
        let target = if self.state.reading {
            Some(self.state.thread.address().to_owned())
        } else if let Some(panel) = &self.state.panel {
            if panel.kind() != PickerKind::Thread || panel.pending || panel.awaiting_selection {
                return Err(anyhow::anyhow!("Select a synthetic thread first"));
            }
            panel.rows.get(panel.selected).cloned()
        } else {
            // Offline cards remain valid destinations for host reconnect.
            self.state
                .board
                .window
                .as_ref()
                .and_then(|w| w.regions.as_ref())
                .and_then(|r| r.highlight(rows))
                .and_then(|index| rows.get(index))
                .map(Summary::address)
        }
        .context("Select a synthetic thread first")?;
        self.step(Step::command(input, &target)?)?;
        Ok(())
    }

    pub(super) fn advance(&mut self) -> Result<()> {
        // The terminal must draw the seed once even for a zero-delay step.
        // Time spent choosing an entry point does not consume its first delay.
        if self.state.timeline.deadline().is_none() {
            self.state.timeline.schedule();
            return Ok(());
        }
        if self
            .state
            .timeline
            .deadline()
            .is_some_and(|due| Instant::now() >= due)
            && let Some(step) = self.state.timeline.queue.pop_front()
        {
            self.step(step)?;
            self.state.timeline.schedule();
        }
        Ok(())
    }

    pub(super) fn headless(&mut self, path: &Path, width: usize, height: usize) -> Result<()> {
        ensure!(
            self.state.target.is_some(),
            "Choose one playground entry point for headless replay"
        );
        self.state.timeline = Timeline::load(path)?;
        let mut checkpoints = Vec::new();
        self.render_step(width, height, 0)?;
        while let Some(step) = self.state.timeline.queue.pop_front() {
            let checkpoint = self.step(step)?;
            self.render_step(width, height, checkpoint.step)?;
            checkpoints.push(checkpoint);
        }
        #[derive(serde::Serialize)]
        struct Report {
            width: usize,
            height: usize,
            checkpoints: Vec<Checkpoint>,
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&Report {
                width,
                height,
                checkpoints
            })?
        );
        Ok(())
    }

    fn render_step(&mut self, width: usize, height: usize, number: usize) -> Result<()> {
        let result = self.content(width, height - 1);
        let failed = self.state.board.window.as_ref().is_some_and(|w| {
            w.regions.as_ref().is_some_and(|r| r.error.is_some())
                || w.renderer
                    .as_ref()
                    .and_then(|r| r.result.as_ref())
                    .is_some_and(Result::is_err)
        });
        ensure!(
            result.is_ok() && !failed,
            "Scenario step {number} · draw failed"
        );
        Ok(())
    }
}
