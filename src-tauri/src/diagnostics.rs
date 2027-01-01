//! Per-lookup counts only. Never put socket addresses, URLs, identifiers or
//! error text from a remote peer into an IPC failure.
use crate::peer;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub(crate) struct Failure {
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<Box<Diagnostics>>,
}

impl From<&'static str> for Failure {
    fn from(message: &'static str) -> Self {
        Self {
            message: message.to_owned(),
            diagnostics: None,
        }
    }
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Diagnostics {
    pub dht_round: u8,
    pub dht_replies: usize,
    pub trackers: usize,
    pub tracker_replies: usize,
    pub peers: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reconnect_blocks: Option<usize>,
    pub system: Counts,
    pub direct: Counts,
}

impl Diagnostics {
    pub fn failure(self, message: impl Into<String>) -> Failure {
        Failure {
            message: message.into(),
            diagnostics: Some(Box::new(self)),
        }
    }
}

#[derive(Debug, Default, Serialize)]
#[serde(transparent)]
pub(crate) struct Counts(BTreeMap<&'static str, usize>);

impl Counts {
    pub fn record(&mut self, reason: peer::Failure) {
        *self.0.entry(reason.label()).or_default() += 1;
    }

    // Count only sockets actually started, never addresses still in the queue.
    pub fn expired(&mut self, pending: usize) {
        if pending > 0 {
            self.0.insert("阶段超时", pending);
        }
    }

    #[cfg(test)]
    pub fn count(&self, reason: peer::Failure) -> usize {
        self.0.get(reason.label()).copied().unwrap_or_default()
    }
}
