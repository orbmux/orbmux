//! A thread visible in two panes still has just one observed status.
use super::runtime::Summary;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    DashboardEnter,
    ThreadEnter(Summary),
    ThreadStatusChanged(Summary),
}

impl Event {
    pub(super) fn parts(&self) -> (&'static str, Option<&Summary>) {
        match self {
            Event::DashboardEnter => ("DashboardEnter", None),
            Event::ThreadEnter(row) => ("ThreadEnter", Some(row)),
            Event::ThreadStatusChanged(row) => ("ThreadStatusChanged", Some(row)),
        }
    }
}

#[derive(Clone, Default)]
pub struct Tracker {
    statuses: BTreeMap<String, String>,
}

impl Tracker {
    pub fn observe(&mut self, panes: &[Vec<Summary>]) -> Vec<Event> {
        let mut next = BTreeMap::new();
        let mut events = vec![];
        for row in panes.iter().flatten() {
            let address = row.address();
            if next.contains_key(&address) {
                continue;
            }
            if self
                .statuses
                .get(&address)
                .is_some_and(|s| s != &row.status)
            {
                events.push(Event::ThreadStatusChanged(row.clone()));
            }
            next.insert(address, row.status.clone());
        }
        self.statuses = next;
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_delivery_across_panes() {
        let mut tracker = Tracker::default();
        let row = Summary {
            thread_id: "x".into(),
            execution_host: "one".into(),
            status: "running".into(),
            ..Default::default()
        };
        let other = Summary {
            execution_host: "two".into(),
            ..row.clone()
        };
        let ready = Summary {
            status: "waiting_for_you".into(),
            ..row.clone()
        };
        assert!(
            tracker
                .observe(&[vec![row.clone(), other.clone()], vec![row]])
                .is_empty()
        );
        let next = [vec![ready.clone(), other], vec![ready.clone()]];
        assert_eq!(tracker.observe(&next), [Event::ThreadStatusChanged(ready)]);
        assert!(tracker.observe(&next).is_empty());
        assert!(tracker.observe(&[]).is_empty());
        assert!(tracker.observe(&next).is_empty());
    }
}
