//! Bounded undo/redo. The live stack keeps at most [`UNDO_CAP`] commands.
//! A new edit drops the oldest command and clears the redo branch.

use crate::api::TransformDto;
use serde::{Deserialize, Serialize};

pub const UNDO_CAP: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StudioEdit {
    Transform {
        node: String,
        before: TransformDto,
        after: TransformDto,
    },
    Metadata {
        key: String,
        before: String,
        after: String,
    },
    TimeCycle {
        id: String,
        before: String,
        after: String,
    },
    Weapon {
        id: String,
        before: String,
        after: String,
    },
    FileWrite {
        path: String,
        before: Option<Vec<u8>>,
        after: Vec<u8>,
    },
}

#[derive(Debug, Clone)]
pub struct UndoStack<T> {
    undo: Vec<T>,
    redo: Vec<T>,
    cap: usize,
}

impl<T> Default for UndoStack<T> {
    fn default() -> Self {
        Self::new(UNDO_CAP)
    }
}

impl<T> UndoStack<T> {
    pub fn new(cap: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            cap: cap.max(1),
        }
    }

    pub fn len(&self) -> usize {
        self.undo.len()
    }

    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn push(&mut self, command: T) {
        if self.undo.len() == self.cap {
            self.undo.remove(0);
        }
        self.undo.push(command);
        self.redo.clear();
    }

    pub fn undo(&mut self) -> Option<&T> {
        let command = self.undo.pop()?;
        self.redo.push(command);
        self.redo.last()
    }

    pub fn redo(&mut self) -> Option<&T> {
        let command = self.redo.pop()?;
        if self.undo.len() == self.cap {
            self.undo.remove(0);
        }
        self.undo.push(command);
        self.undo.last()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_hundred_step_cap_roundtrip() {
        let mut stack = UndoStack::new(UNDO_CAP);
        for i in 0..250 {
            stack.push(StudioEdit::Metadata {
                key: "n".into(),
                before: i.to_string(),
                after: (i + 1).to_string(),
            });
        }
        assert_eq!(stack.len(), 200);
        assert_eq!(stack.redo_len(), 0);
        // Oldest kept command is edit 50 (0..50 dropped).
        let first = stack.undo().cloned().unwrap();
        match first {
            StudioEdit::Metadata { before, .. } => assert_eq!(before, "249"),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(stack.redo_len(), 1);
        let again = stack.redo().cloned().unwrap();
        match again {
            StudioEdit::Metadata { before, .. } => assert_eq!(before, "249"),
            other => panic!("unexpected {other:?}"),
        }
        for _ in 0..200 {
            assert!(stack.undo().is_some());
        }
        assert!(stack.undo().is_none());
        assert_eq!(stack.redo_len(), 200);
        // The oldest surviving edit is index 50.
        let oldest = stack.redo().cloned().unwrap();
        match oldest {
            StudioEdit::Metadata { before, .. } => assert_eq!(before, "50"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn push_clears_redo() {
        let mut stack = UndoStack::new(UNDO_CAP);
        stack.push(1u32);
        stack.push(2);
        stack.undo();
        assert!(stack.can_redo());
        stack.push(3);
        assert!(!stack.can_redo());
        assert_eq!(stack.undo().copied(), Some(3));
    }

    #[test]
    fn covers_edit_kinds() {
        let xf = TransformDto {
            translation: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        };
        let mut after = xf.clone();
        after.translation[0] = 2.0;
        let edits = [
            StudioEdit::Transform {
                node: "door".into(),
                before: xf.clone(),
                after,
            },
            StudioEdit::TimeCycle {
                id: "noon".into(),
                before: "{}".into(),
                after: "{\"schema\":\"vise.timecycle.v1\"}".into(),
            },
            StudioEdit::Weapon {
                id: "pistol".into(),
                before: "1".into(),
                after: "2".into(),
            },
            StudioEdit::FileWrite {
                path: "scripts/main.luau".into(),
                before: None,
                after: b"-- hi".to_vec(),
            },
        ];
        let mut stack = UndoStack::default();
        for edit in edits {
            stack.push(edit);
        }
        assert_eq!(stack.len(), 4);
        let json = serde_json::to_string(stack.undo().unwrap()).unwrap();
        assert!(json.contains("fileWrite") || json.contains("FileWrite") || json.contains("path"));
    }
}
