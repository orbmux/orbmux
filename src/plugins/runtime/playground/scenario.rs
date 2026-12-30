//! A scenario can describe local transitions and inspect a bounded summary.
//! Neither its Lua VM nor its checkpoints receive conversation contents.
use crate::{
    config::valid_id,
    model::lifecycle::Status,
    plugins::{
        config, lua,
        runtime::{api, dashboard::Snapshot},
        store,
    },
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use mlua::{Table, Value};
use serde::Serialize;
use std::path::Path;

const MAX_STEPS: usize = 256;
const MAX_DELAY_MS: u64 = 60_000;

#[derive(Clone, Debug)]
pub(crate) struct Step {
    pub after_ms: u64,
    action: String,
    target: String,
    expect: Expect,
}

#[derive(Clone, Debug, Default)]
struct Expect {
    status: Option<String>,
    online: Option<bool>,
    pending: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct Checkpoint {
    pub step: usize,
    pub at_ms: u64,
    pub action: String,
    pub target: String,
    pub status: String,
    pub online: bool,
    pub pending: Option<String>,
}

fn at<T>(step: usize, result: Result<T>) -> Result<T> {
    result.map_err(|error| anyhow!("Scenario step {step} · {error}"))
}

pub(crate) fn load(path: &Path) -> Result<Vec<Step>> {
    let bytes = store::read_bounded(path, 1024 * 1024)
        .map_err(|_| anyhow!("Scenario step 1 · cannot read scenario (maximum 1 MiB)"))?;
    let vm = lua::restricted()?;
    // Scenario declarations have no clock, random source or plugin API.
    let math = vm.globals().get::<Table>("math")?;
    math.raw_set("random", Value::Nil)?;
    math.raw_set("randomseed", Value::Nil)?;
    lua::reset_budget(&vm)?;
    let result = lua::load(&vm, &bytes, Path::new("scenario.lua")).eval::<mlua::MultiValue>();
    at(1, lua::check_budget(&vm))?;
    // A runtime error, source path or syntax error can quote arbitrary script text.
    let mut values = result.map_err(|_| anyhow!("Scenario step 1 · Lua evaluation failed"))?;
    ensure!(
        values.len() == 1,
        "Scenario step 1 · return one dense list of steps"
    );
    let value = values.pop_front().unwrap();
    ensure!(
        value.as_table().is_none_or(|t| t.raw_len() <= MAX_STEPS),
        "Scenario step {} · limit of {MAX_STEPS} steps exceeded",
        MAX_STEPS + 1
    );
    let items = api::array(value.clone(), MAX_STEPS).map_err(|_| {
        let missing = value.as_table().and_then(|table| {
            (1..=MAX_STEPS).find(|i| table.raw_get::<Value>(*i).is_ok_and(|item| item.is_nil()))
        });
        anyhow!(
            "Scenario step {} · return one dense list of steps",
            missing.unwrap_or(1)
        )
    })?;
    ensure!(!items.is_empty(), "Scenario step 1 · no steps");
    let mut steps = Vec::with_capacity(items.len());
    for (i, item) in items.into_iter().enumerate() {
        at(i + 1, lua::check_budget(&vm))?;
        steps.push(at(i + 1, Step::parse(item))?);
    }
    Ok(steps)
}

// Lua 5.1 can coerce numbers to strings. Use raw values to reject those
// conversions and cap each string before copying it out of the VM.
fn text(table: &Table, key: &str) -> Result<Option<String>> {
    match table.raw_get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::String(value) if value.as_bytes().len() <= 201 => {
            let text = value.to_str().map_err(|_| anyhow!("invalid {key}"))?;
            Ok(Some(text.to_owned()))
        }
        _ => bail!("invalid {key}"),
    }
}

fn valid_status(value: &str) -> bool {
    serde_json::from_value::<Status>(value.into()).is_ok()
}

impl Expect {
    fn parse(value: Value) -> Result<Self> {
        if value.is_nil() {
            return Ok(Self::default());
        }
        let t = value.as_table().context("expected an assertion table")?;
        config::fields(t, &["status", "online", "pending"], 0)
            .map_err(|_| anyhow!("unknown assertion field"))?;
        let status = text(t, "status")?;
        ensure!(
            status.as_deref().is_none_or(valid_status),
            "invalid expected status"
        );
        let pending = text(t, "pending")?;
        ensure!(
            matches!(
                pending.as_deref(),
                None | Some("none" | "question" | "approval")
            ),
            "invalid expected pending request"
        );
        let online = match t.raw_get::<Value>("online")? {
            Value::Nil => None,
            Value::Boolean(flag) => Some(flag),
            _ => bail!("expected a boolean for online"),
        };
        Ok(Self {
            status,
            online,
            pending,
        })
    }

    fn check(&self, result: &Checkpoint) -> Result<()> {
        if let Some(expected) = &self.status {
            ensure!(
                *expected == result.status,
                "expected status {expected}, observed {}",
                result.status
            );
        }
        if let Some(expected) = self.online {
            ensure!(
                expected == result.online,
                "expected online {expected}, observed {}",
                result.online
            );
        }
        if let Some(expected) = &self.pending {
            let observed = result.pending.as_deref().unwrap_or("none");
            ensure!(
                expected == observed,
                "expected pending {expected}, observed {observed}"
            );
        }
        Ok(())
    }
}

impl Step {
    pub(crate) fn command(input: &str, target: &str) -> Result<Self> {
        let (kind, verb) = input.split_once(' ').context("expected a Play command")?;
        ensure!(
            !kind.contains('.') && !verb.contains('.'),
            "unknown Play command"
        );
        Self::new(format!("{kind}.{verb}"), target.to_owned())
    }

    fn new(action: String, target: String) -> Result<Self> {
        ensure!(
            matches!(
                action.as_str(),
                "agent.start"
                    | "agent.question"
                    | "agent.finish"
                    | "host.disconnect"
                    | "host.reconnect"
            ),
            "unknown action"
        );
        ensure!(
            target
                .split_once('/')
                .is_some_and(|(host, thread)| valid_id(host) && valid_id(thread)),
            "target must be host/thread"
        );
        Ok(Self {
            action,
            target,
            after_ms: 0,
            expect: Expect::default(),
        })
    }

    fn parse(value: Value) -> Result<Self> {
        let t = value.as_table().context("expected a step table")?;
        config::fields(t, &["action", "target", "after_ms", "expect"], 0)
            .map_err(|_| anyhow!("unknown step field"))?;
        let mut step = Self::new(
            text(t, "action")?.context("missing action")?,
            text(t, "target")?.context("missing target")?,
        )?;
        step.after_ms = match t.raw_get::<Value>("after_ms")? {
            Value::Nil => 0,
            Value::Integer(n) if (0..=MAX_DELAY_MS as i64).contains(&n) => n as u64,
            _ => bail!("after_ms must be an integer from 0 to {MAX_DELAY_MS}"),
        };
        step.expect = Expect::parse(t.raw_get("expect")?)?;
        Ok(step)
    }

    pub(crate) fn apply(
        &self,
        dashboard: &mut Snapshot,
        step: usize,
        at_ms: u64,
    ) -> Result<Checkpoint> {
        at(step, self.transition(dashboard, step, at_ms))
    }

    fn transition(&self, dashboard: &mut Snapshot, step: usize, at_ms: u64) -> Result<Checkpoint> {
        let (host, id) = self
            .target
            .split_once('/')
            .expect("validated scenario target");
        let mut targets = dashboard
            .threads
            .iter_mut()
            .filter(|t| t.execution_host == host && t.thread_id == id);
        let row = targets.next().context("unknown synthetic target")?;
        ensure!(targets.next().is_none(), "ambiguous synthetic target");
        let mut hosts = dashboard.hosts.iter_mut().filter(|h| h.host == host);
        let machine = hosts.next();
        ensure!(hosts.next().is_none(), "ambiguous synthetic host");
        ensure!(
            valid_status(&row.status)
                && matches!(
                    row.pending_request.as_deref(),
                    None | Some("question" | "approval")
                ),
            "invalid synthetic thread state"
        );
        let mut point = Checkpoint {
            step,
            at_ms,
            action: self.action.clone(),
            target: self.target.clone(),
            status: row.status.clone(),
            online: row.online,
            pending: row.pending_request.clone(),
        };
        let connected = machine.as_ref().is_none_or(|h| h.online);
        let host_change = match self.action.as_str() {
            "host.disconnect" => Some(false),
            "host.reconnect" => Some(true),
            _ => None,
        };
        if let Some(online) = host_change {
            ensure!(
                row.online != online && machine.as_ref().is_none_or(|h| h.online != online),
                "illegal transition · host already {}",
                if online { "online" } else { "offline" }
            );
            point.online = online;
            self.expect.check(&point)?;
            if let Some(machine) = machine {
                machine.online = online;
            }
            for thread in dashboard
                .threads
                .iter_mut()
                .chain(&mut dashboard.archived_threads)
            {
                if thread.execution_host == host {
                    thread.online = online;
                }
            }
            for session in dashboard
                .sessions
                .iter_mut()
                .chain(&mut dashboard.archived_sessions)
            {
                if session.session_host == host {
                    session.online = online;
                }
            }
        } else {
            ensure!(connected && row.online, "illegal transition · host offline");
            let (status, pending) = match (self.action.as_str(), row.status.as_str()) {
                ("agent.start", "parked" | "turn_finished") => ("working", None),
                ("agent.question", "working") => ("waiting_for_you", Some("question")),
                ("agent.finish", "working" | "waiting_for_you") => ("turn_finished", None),
                _ => bail!("illegal transition · {} from {}", self.action, row.status),
            };
            point.status = status.into();
            point.pending = pending.map(str::to_owned);
            self.expect.check(&point)?;
            row.status.clone_from(&point.status);
            row.pending_request.clone_from(&point.pending);
        }
        Ok(point)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::runtime::{Summary, dashboard::Host};

    fn parse(source: &str) -> Result<Vec<Step>> {
        let home = tempfile::tempdir()?;
        let path = home.path().join("steps.lua");
        std::fs::write(&path, source)?;
        load(&path)
    }

    fn fixture() -> Snapshot {
        let mut data = Snapshot::default();
        for host in ["laptop", "devbox"] {
            data.hosts.push(Host {
                host: host.into(),
                online: true,
            });
            data.threads.push(Summary {
                thread_id: "main".into(),
                execution_host: host.into(),
                online: true,
                status: "parked".into(),
                thread_name: "private-title".into(),
                last_user_message: Some("private-marker".into()),
                ..Default::default()
            });
        }
        data
    }

    #[test]
    fn repeated_replay_matches_manual_transitions_without_crossing_hosts() -> Result<()> {
        let script = r#"
            assert(io == nil and os == nil and require == nil and orb == nil)
            local target = "devbox/main"
            return {
                {action='agent.start',target=target, expect={status='working',pending='none'}},
                {action='agent.question',target=target, after_ms=150, expect={pending='question'}},
                {action='host.disconnect',target=target, expect={online=false, status='waiting_for_you'}},
                {action='host.reconnect',target=target, expect={online=true, pending='question'}},
                {action='agent.finish',target=target, expect={status='turn_finished',pending='none'}},
            }
        "#;
        let mut data = fixture();
        let mut manual = data.clone();
        let mut time = 0;
        for (i, event) in parse(script)?.iter().enumerate() {
            time += event.after_ms;
            let result = event.apply(&mut data, i + 1, time)?;
            let typed = Step::command(&result.action.replace('.', " "), "devbox/main")?;
            assert_eq!(typed.apply(&mut manual, i + 1, time)?, result);
            assert_eq!(data, manual);
            assert_eq!(data.threads[0], fixture().threads[0]);
            assert_eq!(data.hosts[0], fixture().hosts[0]);
            if i == 2 {
                assert_eq!(
                    serde_json::to_string(&result)?,
                    r#"{"step":3,"at_ms":150,"action":"host.disconnect","target":"devbox/main","status":"waiting_for_you","online":false,"pending":"question"}"#
                );
            }
        }
        Step::command("agent start", "devbox/main")?.apply(&mut data, 6, time)?;
        Ok(())
    }

    #[test]
    fn invalid_and_ambiguous_events_leave_the_simulation_unchanged() -> Result<()> {
        let mut data = fixture();
        for input in [
            "main",
            "devbox",
            "devbox/",
            "devbox/main/extra",
            "main\n/devbox",
        ] {
            assert!(Step::command("agent start", input).is_err());
        }
        for command in ["agent question", "agent finish", "host reconnect"] {
            let step = Step::command(command, "devbox/main")?;
            let error = step.apply(&mut data, 4, 0).unwrap_err().to_string();
            assert!(
                error.contains("step 4") && error.contains("illegal transition"),
                "{error}"
            );
            assert_eq!(data, fixture());
        }
        let start = Step::command("agent start", "devbox/main")?;
        let offline = Step::command("host disconnect", "devbox/main")?;
        offline.apply(&mut data, 1, 1)?;
        let before = data.clone();
        assert!(offline.apply(&mut data, 2, 2).is_err());
        assert!(start.apply(&mut data, 2, 2).is_err());
        assert_eq!(before, data);
        let mut duplicate = fixture();
        duplicate.threads.push(duplicate.threads[1].clone());
        assert!(start.apply(&mut duplicate, 1, 0).is_err());
        assert!(
            Step::command("agent start", "other/main")?
                .apply(&mut data, 2, 0)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn host_actions_preserve_every_thread_and_apply_only_to_the_execution_host() -> Result<()> {
        let mut data = fixture();
        data.threads[0].session_host = "devbox".into();
        data.threads.push(Summary {
            thread_id: "other".into(),
            session_host: "laptop".into(),
            status: "waiting_for_you".into(),
            pending_request: Some("approval".into()),
            ..data.threads[1].clone()
        });
        let before = data.clone();
        Step::command("host disconnect", "devbox/main")?.apply(&mut data, 1, 0)?;
        assert_eq!(data.threads[0], before.threads[0]);
        assert!(!data.hosts[1].online);
        assert!(!data.threads[1].online && !data.threads[2].online);
        let finish = Step::command("agent finish", "devbox/other")?;
        assert!(finish.apply(&mut data, 2, 0).is_err());
        Step::command("host reconnect", "devbox/other")?.apply(&mut data, 2, 0)?;
        assert_eq!(data, before);
        Ok(())
    }

    #[test]
    fn failed_expectations_show_only_the_validated_field_and_step() -> Result<()> {
        let step =
            parse("return {{action='agent.start',target='devbox/main',expect={status='parked'}}}")?;
        let mut data = fixture();
        let error = step[0].apply(&mut data, 7, 0).unwrap_err();
        assert_eq!(
            format!("{error:#}"),
            "Scenario step 7 · expected status parked, observed working"
        );
        assert_eq!(data, fixture());
        Ok(())
    }

    #[test]
    fn lua_is_bounded_and_does_not_echo_untrusted_data() -> Result<()> {
        let source =
            "local t={} for i=1,256 do t[i]={action='agent.start',target='a/b'} end return t";
        assert_eq!(parse(source)?.len(), 256);
        for (bad, expected) in [
            (source.replace("256","257"), "step 257"),
            ("while true do end".into(),"exceeded 100 ms"),
            ("error('private-marker')".into(),"step 1"),
            ("return {[2]={}}".into(), "step 1"),
            ("return {{action='agent.start',target='a/b'}, [3]={}}".into(), "step 2"),
            ("return {{action='agent.start',target='a/b'},{action='private-marker',target='a/b'}}".into(),"step 2"),
            ("return {{action='agent.start',target='a/b',expect={status='private-marker'}}}".into(),"step 1"),
            ("return {{action='agent.start',target='a/b',expect={online='true'}}}".into(),"step 1"),
            ("return {{action='agent.start',target='a/b',expect={pending='private-marker'}}}".into(),"step 1"),
            ("return {{action='agent.start',target='a/b',['private-marker']=true}}".into(),"step 1"),
            ("return {{action='agent.start',target='a/b',after_ms=0.5}}".into(),"step 1"),
            ("return {{action='agent.start',target='a/b',after_ms=-1}}".into(),"step 1"),
            ("return {{action='agent.start',target='a/b',after_ms=60001}}".into(),"step 1"),
        ] {
            let error = parse(&bad).unwrap_err();
            let message = format!("{error:#}");
            assert!(message.contains(expected) && !message.contains("private-marker"), "{message}");
        }
        Ok(())
    }
}
