//! Who may see and who may manage an account: the one definition, used by the
//! API for every answer and by the notices for every recipient.

use crate::people::{self, Monitor, Person, ACCOUNT};
use crate::registry::{self, Managed};
use crate::share;
use rusqlite::Connection;
use std::collections::HashSet;

#[derive(Debug, Clone, Default)]
pub struct Sight {
    /// An admin sees and manages everything.
    admin: bool,
    /// Sees and manages the accounts this person owns.
    me: Option<String>,
    shared: Shared,
    /// Accounts of others that their owners let this person look at.
    given: HashSet<String>,
    /// Manages the team accounts as well (the common login password).
    keeper: bool,
    /// Groups this person manages: their team accounts, members and notices.
    groups: HashSet<String>,
    /// May look only, whatever else is said here.
    read_only: bool,
}

#[derive(Debug, Clone, Default)]
enum Shared {
    #[default]
    Nothing,
    These(HashSet<String>),
    All,
}

impl Sight {
    pub fn nobody() -> Sight {
        Sight::default()
    }

    pub fn person(conn: &Connection, p: &Person) -> rusqlite::Result<Sight> {
        if !p.active {
            return Ok(Sight::nobody());
        }
        let shared = if p.admin { Shared::All } else { Shared::These(people::items_for(conn, &p.id, ACCOUNT)?) };
        let given = share::given(conn, &p.id)?.into_keys().collect();
        let groups = if p.admin { HashSet::new() } else { people::managed_by(conn, &p.id)?.into_iter().map(|g| g.0).collect() };
        Ok(Sight { admin: p.admin, me: Some(p.id.clone()), shared, given, groups, ..Sight::default() })
    }

    /// What a channel of a group's notices may be told about: that group's own
    /// accounts and nothing else.
    pub fn group(conn: &Connection, group: &str) -> rusqlite::Result<Sight> {
        Ok(Sight { shared: Shared::These(people::owned_by_group(conn, group)?.into_iter().collect()), read_only: true, ..Sight::default() })
    }

    /// Manages this group: its accounts, members, invites and notices.
    pub fn manages_group(&self, group: &str) -> bool {
        !self.read_only && (self.admin || self.groups.contains(group))
    }

    /// Manages at least one group without being an admin.
    pub fn group_manager(&self) -> bool {
        !self.read_only && !self.groups.is_empty()
    }

    /// What `p` sees, shown to an admin: nothing can be changed.
    pub fn preview(conn: &Connection, p: &Person) -> rusqlite::Result<Sight> {
        Ok(Sight { read_only: true, ..Sight::person(conn, p)? })
    }

    pub fn monitor(conn: &Connection, m: &Monitor) -> rusqlite::Result<Sight> {
        let shared = people::monitor_items(conn, m, ACCOUNT)?.map_or(Shared::All, Shared::These);
        Ok(Sight { shared, read_only: true, ..Sight::default() })
    }

    /// The common passwords: all team accounts, never a person's own ones.
    pub fn shared_password(login: bool) -> Sight {
        Sight { shared: Shared::All, keeper: login, read_only: !login, ..Sight::default() }
    }

    pub fn sees(&self, m: &Managed) -> bool {
        match &m.owner {
            Some(o) => self.admin || self.me.as_ref() == Some(o) || self.given.contains(&m.account_id),
            None => match &self.shared {
                Shared::All => true,
                Shared::These(s) => s.contains(&m.account_id),
                Shared::Nothing => false,
            },
        }
    }

    /// Sees it because its owner shares the view: without the email address and
    /// the text of errors.
    pub fn only_looks(&self, m: &Managed) -> bool {
        !self.admin && m.owner.is_some() && m.owner != self.me
    }

    /// Rename, pause, delete.
    pub fn manages(&self, m: &Managed) -> bool {
        !self.read_only
            && match &m.owner {
                Some(o) => self.admin || self.me.as_ref() == Some(o),
                None => self.admin || self.keeper || m.group_id.as_ref().is_some_and(|g| self.groups.contains(g)),
            }
    }

    /// Log in, and follow a login. Whose login an account has is up to the
    /// person it belongs to: not even an admin does that for somebody else.
    pub fn logs_in(&self, m: &Managed) -> bool {
        self.manages(m) && m.owner.as_ref().is_none_or(|o| self.me.as_ref() == Some(o))
    }

    /// A live account that may be seen. For everybody else it does not exist.
    pub fn account(&self, conn: &Connection, id: &str) -> rusqlite::Result<Option<Managed>> {
        Ok(registry::live(conn, id)?.filter(|m| self.sees(m)))
    }
}

/// Replace what looks like an email address (names are free text).
pub fn strip_emails(s: &str) -> String {
    if !s.contains('@') {
        return s.to_string();
    }
    let part = |c: char| c.is_alphanumeric() || "._%+-'".contains(c);
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let mut a = i;
        while a < c.len() && part(c[a]) {
            a += 1;
        }
        if a > i && a + 1 < c.len() && c[a] == '@' && part(c[a + 1]) {
            a += 1;
            while a < c.len() && (part(c[a]) || c[a] == '@') {
                a += 1;
            }
            out.push_str("•••");
            i = a;
        } else {
            let end = a.max(i + 1);
            out.extend(&c[i..end]);
            i = end;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails_are_taken_out_of_free_text() {
        for (a, b) in [("research", "research"), ("kim@x.test", "•••"), ("Team (kim.lee+1@x.test), B", "Team (•••), B"), ("a @ b", "a @ b"), ("@all", "@all"), ("연구 이@예시.테스트 둘", "연구 ••• 둘"), ("", "")] {
            assert_eq!(strip_emails(a), b);
        }
    }
}
