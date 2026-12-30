//! Lua only chooses the arrangement. A pane keeps the plan until the kind,
//! available space or plugin generation changes, independently of edits.
use super::{Client, Job, Pane, mpsc};
use crate::{plugins::runtime::composer as bridge, ui::thread::ComposerLayout};

type Render = Result<ComposerLayout, &'static str>;
type Key = (u64, bridge::View);

#[derive(Default)]
pub(super) enum Mount {
    #[default]
    Idle,
    Pending(Key, mpsc::Receiver<Render>),
    Ready(Key, Render),
    Unavailable,
}

impl Pane {
    pub(in crate::ui::client) fn loading_composer(&self) -> bool {
        matches!(self.composer, Mount::Pending(..)) && !self.overlay()
    }

    pub(in crate::ui::client) fn composer_blocked(&self) -> bool {
        matches!(self.composer, Mount::Unavailable | Mount::Ready(_, Err(_)))
    }

    pub(in crate::ui::client) fn composer_disabled(&self) -> bool {
        matches!(self.registry.composer, Some(Err(_)))
    }

    pub(in crate::ui::client) fn composer_layout(
        &mut self,
        plugins: &Client,
        kind: Option<&'static str>,
        (width, height): (usize, usize),
    ) -> Result<ComposerLayout, String> {
        let Some(kind) = kind.filter(|_| !plugins.clean) else {
            self.composer = Mount::Idle;
            return Ok(ComposerLayout::default());
        };
        if !matches!(self.registry.composer, Some(Ok(_))) {
            self.composer = Mount::Unavailable;
            return Err(match &self.registry.composer {
                Some(Err(error)) => error.clone(),
                _ => "Composer unavailable".into(),
            });
        }
        let route = self.route();
        let view = bridge::View {
            kind,
            width,
            height,
        };
        let key = (route.generation, view);
        match &self.composer {
            Mount::Ready(previous, layout) if *previous == key => {
                layout.clone().map_err(String::from)
            }
            Mount::Pending(previous, pending) if *previous == key => {
                let layout = match pending.try_recv() {
                    Ok(layout) => layout,
                    Err(mpsc::TryRecvError::Disconnected) => Err("Composer unavailable"),
                    Err(mpsc::TryRecvError::Empty) => return Err("Loading composer…".into()),
                };
                self.composer = Mount::Ready(key, layout.clone());
                layout.map_err(String::from)
            }
            _ => {
                let (reply, pending) = mpsc::channel();
                if plugins
                    .send(Job::Composer(route, bridge::Job { view, reply }))
                    .is_err()
                {
                    self.composer = Mount::Ready(key, Err("Composer unavailable"));
                    return Err("Composer unavailable".into());
                }
                self.composer = Mount::Pending(key, pending);
                Err("Loading composer…".into())
            }
        }
    }
}
