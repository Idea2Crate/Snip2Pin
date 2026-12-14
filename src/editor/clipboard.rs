//! Editable data for the current clipboard image, never serialized or persisted.
use super::*;
pub(crate) struct ClipboardDocument {
    original: Arc<ColorImage>,
    revision: Arc<Revision>,
}

impl ClipboardDocument {
    pub(crate) fn source(&self) -> (&Arc<ColorImage>, Rect) {
        (&self.original, self.revision.crop)
    }

    pub(crate) fn from_session(session: &Session) -> Self {
        Self {
            original: session.document.original.clone(),
            revision: session.document.history.current.clone(),
        }
    }
    pub(crate) fn session(&self) -> Session {
        Session::from_document(Document {
            original: self.original.clone(),
            history: History {
                current: self.revision.clone(),
                undo: vec![],
                redo: vec![],
            },
        })
    }
}
