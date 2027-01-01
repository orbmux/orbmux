use crate::{config::Config, model::Control, protocol, provider::RequestReply, sessions::archive};
use anyhow::Result;
use reqwest::{Client, RequestBuilder};

use std::borrow::Cow;

pub struct Api<'a> {
    http: Client,
    url: String,
    token: Cow<'a, str>,
}

impl<'a> Api<'a> {
    pub fn new(config: &'a Config) -> Result<Self> {
        Ok(Self {
            http: protocol::http_client()?,
            url: format!(
                "http://{}{}",
                config.listen,
                if config.via_profile {
                    protocol::OPERATOR
                } else {
                    ""
                }
            ),
            token: Cow::Borrowed(&config.control_token),
        })
    }

    pub fn background(&self) -> Api<'static> {
        Api {
            http: self.http.clone(),
            url: self.url.clone(),
            token: Cow::Owned(self.token.to_string()),
        }
    }

    pub fn get(&self, path: &str) -> RequestBuilder {
        self.http
            .get(format!("{}{path}", self.url))
            .bearer_auth(&self.token)
    }

    pub fn post(&self, path: &str) -> RequestBuilder {
        self.http
            .post(format!("{}{path}", self.url))
            .bearer_auth(&self.token)
    }

    pub fn control(&self, action: Control) -> RequestBuilder {
        self.post("/control").json(&action)
    }

    pub fn respond(&self, reply: RequestReply) -> RequestBuilder {
        self.post("/control/respond").json(&reply)
    }

    pub fn set_archived(&self, session: String, archived: bool) -> RequestBuilder {
        self.post(archive::PATH)
            .json(&archive::Change { session, archived })
    }

    pub fn delete_session(
        &self,
        session: String,
        decision: crate::sessions::delete::Decision,
    ) -> RequestBuilder {
        use crate::sessions::delete::{PATH, Request};
        self.post(PATH)
            .json(&Request { session, decision })
            .timeout(std::time::Duration::from_secs(60))
    }
}

pub use orbmux_protocol::protocol::{Rejected, body, json};
