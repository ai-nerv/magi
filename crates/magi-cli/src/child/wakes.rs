//! Coalesced barrier wakeups for coordinating subagents and watched peers.

use std::collections::BTreeMap;
use std::time::Duration;

/// The least time between wakes: a burst of finishes coalesces into one turn, and two agents that
/// watch each other cannot spin faster than this.
pub(crate) const WAKE_COOLDOWN: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
struct WakeEvent {
    kin: String,
    kind: String,
    cause: Option<String>,
}

/// Pending wake occasions by agent; a newer non-terminal phase removes that agent's occasion.
#[derive(Default)]
pub(crate) struct PendingWakes(BTreeMap<String, WakeEvent>);

impl PendingWakes {
    pub(crate) fn observe(&mut self, kin: &str, kind: &str, from: &str, cause: Option<&str>) {
        if wake_prompt(kin, kind, from, cause).is_some() {
            self.0.insert(
                from.to_owned(),
                WakeEvent {
                    kin: kin.to_owned(),
                    kind: kind.to_owned(),
                    cause: cause.map(ToOwned::to_owned),
                },
            );
        } else if matches!(kin, "child" | "watched")
            && matches!(kind, "starting" | "working" | "waiting" | "idle")
        {
            self.0.remove(from);
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// True if any queued wake is urgent (`blocked` or `lost`), bypassing normal finish barriers.
    pub(crate) fn has_urgent(&self) -> bool {
        self.0
            .values()
            .any(|ev| matches!(ev.kind.as_str(), "blocked" | "lost"))
    }

    /// True when the parent should wake now: urgent signals wake immediately; normal `finished`
    /// signals wait until all active children reach a terminal state.
    pub(crate) fn ready(&self, children: &BTreeMap<String, String>) -> bool {
        !self.0.is_empty() && (self.has_urgent() || active_count(children) == 0)
    }

    /// Test helper: drain queued wakes with no active siblings.
    #[cfg(test)]
    pub(crate) fn take(&mut self) -> Option<String> {
        self.take_combined(&BTreeMap::new())
    }

    /// Drain all queued wake signals into one combined prompt without dropping any sibling event.
    pub(crate) fn take_combined(&mut self, children: &BTreeMap<String, String>) -> Option<String> {
        if self.0.is_empty() {
            return None;
        }
        let events: Vec<(String, WakeEvent)> = std::mem::take(&mut self.0).into_iter().collect();
        let active: Vec<String> = active_children(children);
        if events.len() == 1 && active.is_empty() {
            let (from, ev) = events.into_iter().next()?;
            return wake_prompt(&ev.kin, &ev.kind, &from, ev.cause.as_deref());
        }

        let mut lines = vec![format!(
            "{} agent update{} arrived:",
            events.len(),
            if events.len() == 1 { "" } else { "s" }
        )];
        for (from, ev) in &events {
            let whose = if ev.kin == "child" {
                "subagent"
            } else {
                "watched agent"
            };
            let detail = match ev.cause.as_deref().filter(|s| !s.trim().is_empty()) {
                Some(why) => format!(" ({why})"),
                None => String::new(),
            };
            lines.push(format!("- {whose} `{from}`: {}{detail}", ev.kind));
        }
        if !active.is_empty() {
            lines.push(format!("Still active: {}.", active.join(", ")));
        }
        lines.push(
            "Read the report bodies delivered into this conversation (or `agent` verb `report` if \
             missing). Address any blocked or lost agents right away. Once everyone you were \
             waiting on is done, verify the combined result yourself (build/tests), write a short \
             summary, and stop. Report only verified findings; do not invent results."
                .to_owned(),
        );
        Some(lines.join("\n"))
    }
}

/// Number of children that have not reached a terminal phase (`finished`, `gone`, `blocked`, `lost`).
pub(crate) fn active_count(children: &BTreeMap<String, String>) -> usize {
    children
        .values()
        .filter(|phase| !is_terminal(phase.as_str()))
        .count()
}

fn active_children(children: &BTreeMap<String, String>) -> Vec<String> {
    children
        .iter()
        .filter(|(_, phase)| !is_terminal(phase.as_str()))
        .map(|(id, phase)| format!("`{id}` ({phase})"))
        .collect()
}

fn is_terminal(phase: &str) -> bool {
    matches!(phase, "finished" | "gone" | "blocked" | "lost")
}

/// How many watched children have not reached an end, as a cause line, or `None` when all are done.
pub(crate) fn waiting_on(children: &BTreeMap<String, String>) -> Option<String> {
    let live = active_count(children);
    (live > 0).then(|| format!("{live} subagent{}", if live == 1 { "" } else { "s" }))
}

/// The occasion to wake this session on, or `None` for a signal it should only observe.
pub(crate) fn wake_prompt(
    kin: &str,
    kind: &str,
    from: &str,
    cause: Option<&str>,
) -> Option<String> {
    if kin != "child" && kin != "watched" {
        return None;
    }
    let whose = if kin == "child" {
        "A subagent you started"
    } else {
        "An agent you are watching"
    };
    match kind {
        "finished" => Some(format!(
            "{whose}, `{from}`, reported a finished turn. Check its CURRENT phase with `agent` \
             verb `status`, `who: \"{from}\"`, or `crew`: it may have resumed since this signal. \
             If it is working or waiting, keep waiting; a report alone is not completion. Read \
             the report bodies delivered into this conversation; if one is missing, use `agent` \
             verb `report`, who that child. Use `inbox` for other notes. If the task you were \
             given has a next step that was waiting on this, take it now. Otherwise, if everyone you \
             were waiting on is done, check the combined result yourself (build it, run its tests), \
             then write a short summary and stop; if not, keep waiting. Report \
             only what your subagents actually sent — in your inbox now, or read earlier in this \
             conversation — and if one sent nothing, say so rather than inventing, recalling, or \
             guessing its findings. Do nothing your task did not ask for, and change no roles."
        )),
        "lost" => Some(format!(
            "{whose}, `{from}`, is gone: it ended without finishing, and will send nothing more. \
             Do not wait on it. Read its report if it handed one in (`agent`, verb `report`), then \
             either do its part yourself, start another, or say plainly that the part is missing. \
             Do not invent what it would have found."
        )),
        "blocked" => Some(format!(
            "{whose}, `{from}`, is blocked{}. Say in one line what should happen next. Do not spawn \
             new agents or change roles.",
            cause.map(|why| format!(": {why}")).unwrap_or_default()
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesced_wake_keeps_every_queued_child_signal() {
        let mut wakes = PendingWakes::default();
        let mut kids = BTreeMap::new();
        kids.insert("alpha".into(), "finished".into());
        kids.insert("beta".into(), "blocked".into());
        kids.insert("gamma".into(), "lost".into());

        wakes.observe("child", "finished", "alpha", None);
        wakes.observe("child", "blocked", "beta", Some("permission denied"));
        wakes.observe("child", "lost", "gamma", None);

        assert!(wakes.ready(&kids));
        let prompt = wakes.take_combined(&kids).expect("combined prompt");
        assert!(prompt.contains("`alpha`: finished"), "{prompt}");
        assert!(
            prompt.contains("`beta`: blocked (permission denied)"),
            "{prompt}"
        );
        assert!(prompt.contains("`gamma`: lost"), "{prompt}");
        assert!(wakes.is_empty());
    }

    #[test]
    fn barrier_waits_for_all_children_on_finish_but_wakes_immediately_on_blocked_or_lost() {
        let mut wakes = PendingWakes::default();
        let mut kids = BTreeMap::new();
        kids.insert("alpha".into(), "finished".into());
        kids.insert("beta".into(), "working".into());

        wakes.observe("child", "finished", "alpha", None);
        assert!(
            !wakes.ready(&kids),
            "normal finish waits while beta is still working"
        );

        kids.insert("gamma".into(), "blocked".into());
        wakes.observe("child", "blocked", "gamma", Some("needs input"));
        assert!(
            wakes.ready(&kids),
            "blocked wakes immediately even while beta is working"
        );
        let prompt = wakes.take_combined(&kids).expect("prompt");
        assert!(prompt.contains("`alpha`: finished"), "{prompt}");
        assert!(
            prompt.contains("`gamma`: blocked (needs input)"),
            "{prompt}"
        );
        assert!(
            prompt.contains("Still active: `beta` (working)"),
            "{prompt}"
        );
    }
}
