//! Places for connections that keep the hub waiting: silent ones, half-open
//! handshakes, unfinished requests, and those resting between two requests.
//! Nobody queues for a place. When there are too many, the oldest one of the
//! address that has the most is closed, so whoever piles them up loses their
//! own. A connection whose request is being answered (a long-poll) is not
//! waiting and is never closed here.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

/// Each kind has places of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The worker, and this machine.
    Inside,
    Client,
    /// Not in the allowed ranges: gets no more than the page that says so.
    Refused,
}

impl Kind {
    /// More for clients than `aiscouter-front` has connections at all.
    pub const fn room(self) -> usize {
        match self {
            Kind::Inside => 256,
            Kind::Client => 2048,
            Kind::Refused => 256,
        }
    }
}

struct Waiting {
    kind: Kind,
    ip: IpAddr,
    /// Counts up: the smallest is the oldest.
    since: u64,
    out: Arc<Notify>,
}

#[derive(Default)]
struct Inner {
    next: u64,
    waiting: HashMap<u64, Waiting>,
}

#[derive(Default)]
pub struct Places(Mutex<Inner>);

/// One connection. Dropping it frees the place.
pub struct Place {
    all: Arc<Places>,
    id: u64,
    out: Arc<Notify>,
}

impl Places {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn take(self: &Arc<Places>, kind: Kind, ip: IpAddr) -> Place {
        let id = {
            let mut g = self.lock();
            g.next += 1;
            g.next
        };
        let p = Place { all: self.clone(), id, out: Arc::default() };
        p.wait(kind, ip);
        p
    }
}

impl Place {
    /// Waiting from now on, as this kind and for this address.
    pub fn wait(&self, kind: Kind, ip: IpAddr) {
        let mut g = self.all.lock();
        g.next += 1;
        let since = g.next;
        g.waiting.insert(self.id, Waiting { kind, ip: crate::limiter::key(aiscouter_core::front::plain(ip)), since, out: self.out.clone() });
        if g.waiting.values().filter(|w| w.kind == kind).count() <= kind.room() {
            return;
        }
        let mut by: HashMap<IpAddr, usize> = HashMap::new();
        for w in g.waiting.values().filter(|w| w.kind == kind) {
            *by.entry(w.ip).or_default() += 1;
        }
        let most = by.values().max().copied().unwrap_or(0);
        let oldest = g.waiting.iter().filter(|(_, w)| w.kind == kind && by.get(&w.ip) == Some(&most)).min_by_key(|(_, w)| w.since).map(|(id, _)| *id);
        if let Some(w) = oldest.and_then(|id| g.waiting.remove(&id)) {
            w.out.notify_one();
        }
    }

    /// The request is complete and being answered.
    pub fn busy(&self) {
        self.all.lock().waiting.remove(&self.id);
    }

    /// Ends when the place was taken away.
    pub async fn taken(&self) {
        self.out.notified().await;
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.busy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[tokio::test]
    async fn whoever_has_the_most_loses_the_oldest() {
        let all = Arc::new(Places::default());
        let gone = |p: &Place| !all.lock().waiting.contains_key(&p.id);
        let other = all.take(Kind::Client, ip("192.0.2.1"));
        let worker = all.take(Kind::Inside, ip("198.51.100.3"));
        let many: Vec<Place> = (0..Kind::Client.room() + 10).map(|_| all.take(Kind::Client, ip("192.0.2.9"))).collect();
        assert!(!gone(&other) && !gone(&worker), "not at the cost of others, though they are older");
        assert_eq!(many.iter().take_while(|p| gone(p)).count(), 11);
        many[0].taken().await;
        // One that is being answered is not in the count and stays.
        many[20].busy();
        let more: Vec<Place> = (0..20).map(|_| all.take(Kind::Client, ip("192.0.2.9"))).collect();
        assert!(tokio::time::timeout(std::time::Duration::from_millis(20), many[20].taken()).await.is_err());
        drop((many, more));
        assert_eq!(all.lock().waiting.len(), 2);
    }
}
