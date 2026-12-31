//! Annulation sans limite : on garde les projets précédents. Ils partagent tout ce qui n'a pas changé.

use std::sync::Arc;

use serde::Serialize;
use ts_rs::TS;

use crate::edit::{self, Done, EditError, Op};
use crate::model::Project;

#[derive(Debug, Clone)]
struct Step {
    label: &'static str,
    project: Arc<Project>,
}

#[derive(Debug, Clone)]
pub struct History {
    steps: Vec<Step>,
    at: usize,
    current: Arc<Project>,
    /// Change à chaque modification : l'affichage et les caches s'y fient.
    revision: u64,
    saved: Option<Arc<Project>>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HistoryView {
    pub labels: Vec<&'static str>,
    pub at: u32,
}

impl History {
    pub fn new(project: Project, saved: bool) -> History {
        let current = Arc::new(project);
        let steps = vec![Step { label: "Ouverture", project: current.clone() }];
        History { steps, at: 0, saved: saved.then(|| current.clone()), current, revision: 1 }
    }

    pub fn project(&self) -> &Arc<Project> {
        &self.current
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Reste-t-il quelque chose à enregistrer ?
    pub fn dirty(&self) -> bool {
        self.saved.as_ref().is_none_or(|s| !Arc::ptr_eq(s, &self.current) && **s != *self.current)
    }

    pub fn mark_saved(&mut self) {
        self.saved = Some(self.current.clone());
    }

    pub fn apply(&mut self, op: Op) -> Result<Done, EditError> {
        let silent = op.is_silent();
        let label = op.label();
        let mut p = Project::clone(&self.current);
        let done = edit::apply(&mut p, op)?;
        if silent {
            self.replace(p);
        } else {
            self.commit(p, label);
        }
        Ok(done)
    }

    /// Change le projet sans étape à annuler.
    pub fn replace(&mut self, p: Project) {
        self.current = Arc::new(p);
        self.revision += 1;
        let current = self.current.clone();
        if let Some(s) = self.steps.get_mut(self.at) {
            s.project = current;
        }
    }

    pub fn commit(&mut self, p: Project, label: &'static str) {
        if p == *self.current {
            return;
        }
        self.steps.truncate(self.at + 1);
        self.current = Arc::new(p);
        self.steps.push(Step { label, project: self.current.clone() });
        self.at = self.steps.len() - 1;
        self.revision += 1;
    }

    pub fn go(&mut self, at: usize) -> Option<&'static str> {
        let from = self.at;
        let step = self.steps.get(at)?.clone();
        if at == from {
            return None;
        }
        // On annule une action : le nom à montrer est celui de l'étape quittée.
        let label = if at < from { self.steps.get(at + 1).map(|s| s.label) } else { Some(step.label) };
        self.at = at;
        self.current = step.project;
        self.revision += 1;
        label
    }

    pub fn undo(&mut self) -> Option<&'static str> {
        self.go(self.at.checked_sub(1)?)
    }

    pub fn redo(&mut self) -> Option<&'static str> {
        self.go(self.at + 1)
    }

    pub fn can_undo(&self) -> bool {
        self.at > 0
    }

    pub fn can_redo(&self) -> bool {
        self.at + 1 < self.steps.len()
    }

    pub fn view(&self) -> HistoryView {
        HistoryView { labels: self.steps.iter().map(|s| s.label).collect(), at: self.at as u32 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::Time;

    #[test]
    fn undo_goes_all_the_way_back_and_forth() {
        let mut h = History::new(Project::default(), true);
        assert!(!h.dirty());
        let start = h.project().clone();
        for i in 0..500 {
            h.apply(Op::AddMarker { t: Time::secs(i), name: String::new(), color: String::new() }).unwrap();
        }
        assert!(h.dirty());
        let end = h.project().clone();
        while h.can_undo() {
            h.undo();
        }
        assert_eq!(*h.project(), start);
        assert!(!h.dirty());
        while h.can_redo() {
            h.redo();
        }
        assert_eq!(*h.project(), end);
        h.go(10);
        h.apply(Op::Marks { mark_in: Some(Time::ZERO), mark_out: None }).unwrap();
        assert_eq!(h.view().labels.len(), 12);
        assert!(!h.can_redo());
    }

    #[test]
    fn a_failed_edit_leaves_no_trace() {
        let mut h = History::new(Project::default(), true);
        assert!(h.apply(Op::Delete { ids: vec![99], ripple: false }).is_err());
        assert!(!h.can_undo() && !h.dirty());
    }
}
