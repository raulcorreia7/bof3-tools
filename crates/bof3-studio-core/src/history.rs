// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Transactional Undo/Redo command history over `Stack`.

use crate::layers::{Asset, Op, Stack};

/// Default maximum undo entries kept in memory.
pub const DEFAULT_MAX_HISTORY_DEPTH: usize = 256;

/// Reversible domain command targeting a `Stack`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StudioCommand {
    UpsertAsset { layer_id: String, path: String, new_asset: Asset },
    DeleteAsset { layer_id: String, path: String },
    SetLayerEnabled { layer_id: String, enabled: bool },
    ReorderLayer { from_index: usize, to_index: usize },
    SetStructuredDoc { layer_id: String, path: String, content: Option<String> },
    Batch { label: String, commands: Vec<StudioCommand> },
}

#[derive(Clone, Debug)]
enum InverseOp {
    RestoreOp { layer_id: String, path: String, previous: Option<Op> },
    SetLayerEnabled { layer_id: String, enabled: bool },
    ReorderLayer { from_index: usize, to_index: usize },
    RestoreDoc { layer_id: String, path: String, previous: Option<String> },
    Batch(Vec<InverseOp>),
}

#[derive(Clone, Debug)]
struct HistoryEntry {
    label: String,
    redo: StudioCommand,
    undo: InverseOp,
    prev_epoch: u64,
    next_epoch: u64,
}

/// Transactional undo/redo stack with dirty-epoch tracking and grouped rollback support.
#[derive(Clone, Debug)]
pub struct History {
    max_depth: usize,
    undo_stack: Vec<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    active_tx: Option<(String, Vec<(StudioCommand, InverseOp)>)>,
    saved_epoch: u64,
    current_epoch: u64,
    next_epoch_id: u64,
}

impl Default for History {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_HISTORY_DEPTH)
    }
}

impl History {
    pub fn new(max_depth: usize) -> Self {
        Self { max_depth: max_depth.max(1), undo_stack: Vec::new(), redo_stack: Vec::new(), active_tx: None, saved_epoch: 0, current_epoch: 0, next_epoch_id: 1 }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn is_dirty(&self) -> bool {
        self.current_epoch != self.saved_epoch
    }

    pub fn in_transaction(&self) -> bool {
        self.active_tx.is_some()
    }

    pub fn mark_saved(&mut self) {
        self.saved_epoch = self.current_epoch;
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    /// Returns undo entry labels from newest to oldest.
    pub fn undo_labels(&self) -> Vec<String> {
        self.undo_stack.iter().rev().map(|e| e.label.clone()).collect()
    }

    /// Returns redo entry labels from next-to-redo to oldest.
    pub fn redo_labels(&self) -> Vec<String> {
        self.redo_stack.iter().rev().map(|e| e.label.clone()).collect()
    }

    /// Executes `cmd` immediately and records its inverse (inside the active transaction if open).
    pub fn execute(&mut self, stack: &mut Stack, cmd: StudioCommand) -> crate::Result<()> {
        let inverse = apply_command(stack, &cmd)?;
        if let Some((_, steps)) = &mut self.active_tx {
            steps.push((cmd, inverse));
            return Ok(());
        }
        let label = command_label(&cmd);
        self.push_entry(label, cmd, inverse);
        Ok(())
    }

    pub fn begin_transaction(&mut self, label: impl Into<String>) -> crate::Result<()> {
        if self.active_tx.is_some() {
            return Err(crate::Error::Invalid("a transaction is already active".to_string()));
        }
        self.active_tx = Some((label.into(), Vec::new()));
        Ok(())
    }

    pub fn commit_transaction(&mut self) -> crate::Result<bool> {
        let (label, steps) = self.active_tx.take().ok_or_else(|| crate::Error::Invalid("no active transaction".to_string()))?;
        if steps.is_empty() {
            return Ok(false);
        }
        let (commands, inverses): (Vec<_>, Vec<_>) = steps.into_iter().unzip();
        self.push_entry(label.clone(), StudioCommand::Batch { label, commands }, InverseOp::Batch(inverses));
        Ok(true)
    }

    /// Reverts every command applied during the active transaction in reverse order.
    pub fn rollback_transaction(&mut self, stack: &mut Stack) -> crate::Result<()> {
        let (_, steps) = self.active_tx.take().ok_or_else(|| crate::Error::Invalid("no active transaction".to_string()))?;
        for (_, inverse) in steps.into_iter().rev() {
            apply_inverse(stack, &inverse)?;
        }
        Ok(())
    }

    pub fn undo(&mut self, stack: &mut Stack) -> crate::Result<Option<String>> {
        if self.active_tx.is_some() {
            return Err(crate::Error::Invalid("cannot undo while a transaction is active".to_string()));
        }
        let Some(entry) = self.undo_stack.pop() else {
            return Ok(None);
        };
        apply_inverse(stack, &entry.undo)?;
        self.current_epoch = entry.prev_epoch;
        let label = entry.label.clone();
        self.redo_stack.push(entry);
        Ok(Some(label))
    }

    pub fn redo(&mut self, stack: &mut Stack) -> crate::Result<Option<String>> {
        if self.active_tx.is_some() {
            return Err(crate::Error::Invalid("cannot redo while a transaction is active".to_string()));
        }
        let Some(entry) = self.redo_stack.pop() else {
            return Ok(None);
        };
        let _ = apply_command(stack, &entry.redo)?;
        self.current_epoch = entry.next_epoch;
        let label = entry.label.clone();
        self.undo_stack.push(entry);
        Ok(Some(label))
    }

    fn push_entry(&mut self, label: String, redo: StudioCommand, undo: InverseOp) {
        let prev_epoch = self.current_epoch;
        let next_epoch = self.next_epoch_id;
        self.next_epoch_id = self.next_epoch_id.saturating_add(1);
        self.current_epoch = next_epoch;
        self.redo_stack.clear();
        self.undo_stack.push(HistoryEntry { label, redo, undo, prev_epoch, next_epoch });
        if self.undo_stack.len() > self.max_depth {
            self.undo_stack.remove(0);
        }
    }
}

fn command_label(cmd: &StudioCommand) -> String {
    match cmd {
        StudioCommand::UpsertAsset { path, .. } => format!("Edit {path}"),
        StudioCommand::DeleteAsset { path, .. } => format!("Delete {path}"),
        StudioCommand::SetLayerEnabled { layer_id, enabled } => {
            if *enabled {
                format!("Enable layer {layer_id}")
            } else {
                format!("Disable layer {layer_id}")
            }
        }
        StudioCommand::ReorderLayer { from_index, to_index } => {
            format!("Reorder layer {from_index} -> {to_index}")
        }
        StudioCommand::SetStructuredDoc { path, .. } => format!("Update {path}"),
        StudioCommand::Batch { label, .. } => label.clone(),
    }
}

fn apply_command(stack: &mut Stack, cmd: &StudioCommand) -> crate::Result<InverseOp> {
    match cmd {
        StudioCommand::UpsertAsset { layer_id, path, new_asset } => {
            let layer = stack.layer_mut(layer_id).ok_or_else(|| crate::Error::NotFound(format!("layer: {layer_id}")))?;
            let previous = layer.ops.insert(path.clone(), Op::Upsert(new_asset.clone()));
            Ok(InverseOp::RestoreOp { layer_id: layer_id.clone(), path: path.clone(), previous })
        }
        StudioCommand::DeleteAsset { layer_id, path } => {
            let layer = stack.layer_mut(layer_id).ok_or_else(|| crate::Error::NotFound(format!("layer: {layer_id}")))?;
            let previous = layer.ops.insert(path.clone(), Op::Delete);
            Ok(InverseOp::RestoreOp { layer_id: layer_id.clone(), path: path.clone(), previous })
        }
        StudioCommand::SetLayerEnabled { layer_id, enabled } => {
            let previous = stack.set_layer_enabled(layer_id, *enabled)?;
            Ok(InverseOp::SetLayerEnabled { layer_id: layer_id.clone(), enabled: previous })
        }
        StudioCommand::ReorderLayer { from_index, to_index } => {
            stack.move_layer(*from_index, *to_index)?;
            Ok(InverseOp::ReorderLayer { from_index: *to_index, to_index: *from_index })
        }
        StudioCommand::SetStructuredDoc { layer_id, path, content } => {
            let layer = stack.layer_mut(layer_id).ok_or_else(|| crate::Error::NotFound(format!("layer: {layer_id}")))?;
            let previous = match content {
                Some(text) => layer.structured_docs.insert(path.clone(), text.clone()),
                None => layer.structured_docs.remove(path),
            };
            Ok(InverseOp::RestoreDoc { layer_id: layer_id.clone(), path: path.clone(), previous })
        }
        StudioCommand::Batch { commands, .. } => {
            let mut inverses = Vec::with_capacity(commands.len());
            for sub in commands {
                match apply_command(stack, sub) {
                    Ok(inv) => inverses.push(inv),
                    Err(err) => {
                        for done in inverses.iter().rev() {
                            let _ = apply_inverse(stack, done);
                        }
                        return Err(err);
                    }
                }
            }
            Ok(InverseOp::Batch(inverses))
        }
    }
}

fn apply_inverse(stack: &mut Stack, inv: &InverseOp) -> crate::Result<()> {
    match inv {
        InverseOp::RestoreOp { layer_id, path, previous } => {
            let layer = stack.layer_mut(layer_id).ok_or_else(|| crate::Error::NotFound(format!("layer: {layer_id}")))?;
            match previous {
                Some(op) => {
                    layer.ops.insert(path.clone(), op.clone());
                }
                None => {
                    layer.ops.remove(path);
                }
            }
            Ok(())
        }
        InverseOp::SetLayerEnabled { layer_id, enabled } => {
            let _ = stack.set_layer_enabled(layer_id, *enabled)?;
            Ok(())
        }
        InverseOp::ReorderLayer { from_index, to_index } => stack.move_layer(*from_index, *to_index),
        InverseOp::RestoreDoc { layer_id, path, previous } => {
            let layer = stack.layer_mut(layer_id).ok_or_else(|| crate::Error::NotFound(format!("layer: {layer_id}")))?;
            match previous {
                Some(text) => {
                    layer.structured_docs.insert(path.clone(), text.clone());
                }
                None => {
                    layer.structured_docs.remove(path);
                }
            }
            Ok(())
        }
        InverseOp::Batch(ops) => {
            for op in ops.iter().rev() {
                apply_inverse(stack, op)?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn sample_asset(path: &str, sha: &str) -> Asset {
        Asset { path: path.to_string(), kind: "texture".to_string(), sha256: sha.to_string(), bytes: 16, meta: BTreeMap::new() }
    }

    #[test]
    fn undo_redo_transactions_and_dirty_epoch_work() {
        let mut stack = Stack::default();
        let mut history = History::new(8);
        assert!(!history.is_dirty());

        history.execute(&mut stack, StudioCommand::UpsertAsset { layer_id: "user".into(), path: "a.png".into(), new_asset: sample_asset("a.png", "111") }).expect("exec");
        assert!(history.is_dirty());
        assert_eq!(history.undo_len(), 1);

        history.mark_saved();
        assert!(!history.is_dirty());

        // Grouped transaction commits as a single undo step.
        history.begin_transaction("batch").expect("begin");
        history.execute(&mut stack, StudioCommand::UpsertAsset { layer_id: "user".into(), path: "b.png".into(), new_asset: sample_asset("b.png", "222") }).expect("b");
        history.execute(&mut stack, StudioCommand::SetStructuredDoc { layer_id: "user".into(), path: "media/materials/render.toml".into(), content: Some("schema = 1\n".into()) }).expect("doc");
        assert!(history.commit_transaction().expect("commit"));
        assert_eq!(history.undo_len(), 2);
        assert!(history.is_dirty());

        assert_eq!(history.undo(&mut stack).expect("undo").as_deref(), Some("batch"));
        assert!(!history.is_dirty());
        assert!(!stack.layer("user").expect("user").ops.contains_key("b.png"));
        assert!(stack.layer("user").expect("user").structured_docs.is_empty());

        // Redo brings batch back; new edit clears redo.
        assert_eq!(history.redo(&mut stack).expect("redo").as_deref(), Some("batch"));
        assert!(stack.layer("user").expect("user").ops.contains_key("b.png"));
        assert_eq!(history.undo(&mut stack).expect("undo").as_deref(), Some("batch"));
        assert!(history.can_redo());

        // Rollback reverts partial transaction without polluting history.
        history.begin_transaction("abort").expect("begin abort");
        history.execute(&mut stack, StudioCommand::DeleteAsset { layer_id: "user".into(), path: "a.png".into() }).expect("del");
        history.rollback_transaction(&mut stack).expect("rollback");
        assert!(matches!(stack.layer("user").expect("user").ops.get("a.png"), Some(Op::Upsert(_))));
        assert!(history.can_redo());
    }
}
