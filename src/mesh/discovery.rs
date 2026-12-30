//! Poll configured peers independently of public requests. Previously seen
//! routes survive a short transport outage for inspection only.
use super::{
    Advertisement, Candidate, Destination, EXPECTED, Link, Node, ReadError, Table, decode,
    targets::Targets,
};
use crate::runtime::Runtime;
use futures_util::future::join_all;
use reqwest::{Client, StatusCode};
use std::time::{Duration, Instant};

const EXPIRES: Duration = Duration::from_secs(5);

enum Observation {
    Live(Vec<Destination>),
    Offline,
    Withdraw,
}

async fn observe(client: &Client, local: &Node, link: &Link) -> Observation {
    let source = link.clone();
    let Ok(Ok(token)) = tokio::task::spawn_blocking(move || source.token()).await else {
        return Observation::Withdraw;
    };
    let Ok(response) = client
        .get(format!("http://{}/api/v1/mesh", link.address))
        .header(EXPECTED, link.id.to_string())
        .bearer_auth(token)
        .timeout(Duration::from_millis(800))
        .send()
        .await
    else {
        return Observation::Offline;
    };
    if response.status() != StatusCode::OK {
        return Observation::Withdraw;
    }
    let ad = match decode::<Advertisement>(response, 4 * 1024 * 1024).await {
        Ok(ad) => ad,
        Err(ReadError::Transport) => return Observation::Offline,
        Err(_) => return Observation::Withdraw,
    };
    match ad.validate(local, &Node::new(&link.host, link.id)) {
        Ok(destinations) => Observation::Live(destinations),
        Err(_) => Observation::Withdraw,
    }
}

#[derive(Default)]
struct Branch {
    observed: Option<Instant>,
    paths: Vec<Candidate>,
}

impl Branch {
    fn update(&mut self, observation: Observation, now: Instant) {
        match observation {
            Observation::Live(destinations) => {
                self.observed = Some(now);
                self.paths = destinations
                    .into_iter()
                    .map(|destination| Candidate {
                        destination,
                        online: true,
                    })
                    .collect();
            }
            Observation::Offline
                if self
                    .observed
                    .is_some_and(|then| now.duration_since(then) < EXPIRES) =>
            {
                for candidate in &mut self.paths {
                    candidate.online = false;
                    for row in &mut candidate.destination.rows {
                        row.online = false;
                    }
                }
            }
            Observation::Offline | Observation::Withdraw => *self = Self::default(),
        }
    }
}

pub(crate) async fn poll(host: &Runtime) {
    let mesh = host.config.mesh.as_ref().expect("configured mesh");
    let local = Node::new(host.config.host(), mesh.id);
    let mut targets = Targets::open(&host.config).await;
    let mut branches: Vec<_> = mesh.links.iter().map(|_| Branch::default()).collect();
    loop {
        let observations = join_all(
            mesh.links
                .iter()
                .map(|link| observe(&host.hosts.client, &local, link)),
        )
        .await;
        let now = Instant::now();
        for (branch, observation) in branches.iter_mut().zip(observations) {
            branch.update(observation, now);
        }
        let paths = branches.iter().flat_map(|b| b.paths.iter().cloned());
        let table = Table::build(&local, &mesh.links, paths);
        if let Some(table) = &table {
            targets.observe(&host.config.directory, table).await;
        }
        host.events.mesh(table);
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Thread;
    use uuid::Uuid;

    #[test]
    fn only_transport_loss_keeps_a_bounded_offline_observation() {
        let now = Instant::now();
        let mut branch = Branch::default();
        let live = || {
            Observation::Live(vec![Destination {
                path: vec![
                    Node::new("root", Uuid::new_v4()),
                    Node::new("dev", Uuid::new_v4()),
                ],
                rows: vec![Thread {
                    thread: "dev/main".into(),
                    session: "dev/work".into(),
                    thread_name: "main".into(),
                    status: "parked".into(),
                    provider: None,
                    pending_request: None,
                    online: true,
                }],
            }])
        };
        branch.update(live(), now);
        branch.update(Observation::Offline, now + EXPIRES / 2);
        assert!(!branch.paths[0].online);
        assert!(!branch.paths[0].destination.rows[0].online);
        branch.update(Observation::Offline, now + EXPIRES);
        assert!(branch.paths.is_empty());
        branch.update(live(), now + EXPIRES);
        branch.update(Observation::Withdraw, now + EXPIRES);
        assert!(branch.paths.is_empty());
    }
}
