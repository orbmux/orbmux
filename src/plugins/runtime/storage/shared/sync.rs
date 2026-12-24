//! Receipt recovery precedes fresh reads. A transport outage is the only
//! condition that permits continuing with a previously authorized snapshot.
use super::super::{
    direct::{OFFLINE, READ_ONLY, UNSUPPORTED},
    offline::Saved,
};
use super::{Change, DENIED, Scope};
use serde_json::Value;

type Result<T> = std::result::Result<T, &'static str>;

impl Scope {
    fn deny(&self) {
        // Closing a pane cancels delivery but is not a revocation.
        if self.lease.active()
            && let Some(journal) = &self.journal
        {
            let _ = journal.deny();
        }
    }

    fn local(&self) -> Result<()> {
        self.client.validate_local().inspect_err(|_| self.deny())
    }

    pub fn check(&mut self) -> Result<()> {
        self.remaining = super::MAX_WRITES;
        if self.offline {
            self.local()?;
            self.journal.as_ref().ok_or(DENIED)?.cached()?;
            return Ok(());
        }
        self.probe()
    }

    pub(super) fn downgrade(&mut self) -> Result<()> {
        self.lease.refresh(false);
        self.remote_write = false;
        if let Some(journal) = &self.journal {
            journal.inspect(Some(false))?;
        }
        Ok(())
    }

    fn disconnected(&mut self) -> Result<()> {
        self.local()?;
        let Some(journal) = &self.journal else {
            return Err(OFFLINE);
        };
        let saved = journal.cached()?;
        if saved.rows.is_empty() {
            return Err(super::super::offline::NO_CACHE);
        }
        self.offline = true;
        self.lease.refresh(saved.writable);
        self.project(&saved);
        Ok(())
    }

    fn probe(&mut self) -> Result<()> {
        match self.client.check() {
            Ok(writable) => {
                if self.journal.is_some() && !self.client.receipts() {
                    self.deny();
                    return Err(UNSUPPORTED);
                }
                if !writable && self.remote_write {
                    self.downgrade()?;
                }
                self.lease.refresh(writable);
                self.offline = false;
                Ok(())
            }
            Err(OFFLINE) => self.disconnected(),
            Err(error) => {
                self.deny();
                Err(error)
            }
        }
    }

    // Only copy rows for keys this VM has actually read or subscribed to.
    fn project(&mut self, saved: &Saved) {
        let (pending, blocked) = (saved.pending(), saved.blocked());
        let mut revisions = saved
            .rows
            .values()
            .filter(|row| row.pending() > 0)
            .map(|row| row.revision());
        let base = revisions
            .next()
            .filter(|n| revisions.all(|other| other == *n));
        self.dirty |= (self.pending, self.blocked, self.base) != (pending, blocked, base);
        self.base = base;
        self.pending = pending;
        self.blocked = blocked;
        for (key, slot) in &mut self.cache {
            if slot.project(saved.rows.get(key), self.offline) {
                self.dirty = true;
                self.watches.invalidate(key);
            }
        }
    }

    fn reload(&mut self) -> Result<()> {
        if let Some(journal) = &self.journal {
            let saved = journal.cached()?;
            self.project(&saved);
        }
        Ok(())
    }

    pub(super) fn synchronize(&mut self, lua: &mlua::Lua) -> Result<()> {
        self.probe()?;
        let Some(journal) = &self.journal else {
            return Ok(());
        };
        let saved = journal.cached()?;
        if !self.offline && self.lease.writable() && saved.writable && saved.pending() > 0 {
            let result = journal
                .replay(&self.client, &saved)
                .and_then(|_| journal.apply_policy(&self.client, &saved, lua, self.workspace));
            match result {
                Ok(()) => (),
                Err(OFFLINE) => return self.disconnected(),
                Err(READ_ONLY) => self.downgrade()?,
                Err(error) => {
                    self.deny();
                    return Err(error);
                }
            }
            self.reload()?;
        } else {
            self.project(&saved);
        }
        Ok(())
    }

    pub(super) fn lost_watch(&mut self, message: &'static str) -> Result<()> {
        if message == OFFLINE {
            self.disconnected()
        } else {
            self.deny();
            Err(message)
        }
    }

    pub(super) fn fetch(&mut self, key: &str) -> Result<()> {
        self.local()?;
        self.cache.entry(key.into()).or_default();
        self.reload()?;
        if self.offline || self.cache[key].queued() {
            if self.cache[key].loading() {
                return Err(super::super::offline::NO_CACHE);
            }
            return Ok(());
        }
        match self.client.get(key) {
            Ok(record) => {
                if let Some(journal) = &self.journal {
                    journal.remember(&[(key.into(), record.clone())])?;
                }
                self.cache.get_mut(key).unwrap().snapshot(record);
                Ok(())
            }
            Err(message) => self.lost_watch(message),
        }
    }

    pub(super) fn save(
        &mut self,
        key: &str,
        data: Option<Value>,
        expected: u64,
    ) -> Result<Option<Change>> {
        if self.journal.is_none() {
            return self.client.commit(key, data, expected).map(Some);
        }
        if self.cache.get(key).is_none_or(|slot| slot.loading()) {
            self.fetch(key)?;
        }
        let journal = self.journal.as_ref().unwrap();
        let saved = journal.cached()?;
        let row = saved.rows.get(key).ok_or(super::super::offline::NO_CACHE)?;
        if row.revision() != expected {
            return Ok(Some(Change::Conflict(row.revision())));
        }
        match journal.submit(
            &self.client,
            !self.offline,
            key,
            data,
            expected,
            self.cache[key].tail(),
        ) {
            Err(OFFLINE) => {
                self.disconnected()?;
                Ok(None)
            }
            Err(READ_ONLY) => {
                self.downgrade()?;
                Err(READ_ONLY)
            }
            Err(message) => {
                self.local()?;
                Err(message)
            }
            Ok(result) => {
                self.reload()?;
                Ok(result)
            }
        }
    }
}
