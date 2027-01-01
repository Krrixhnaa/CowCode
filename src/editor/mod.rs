pub mod buffer;
pub mod widget;

pub use buffer::{LineEnding, Position, Selection, TextBuffer, is_word_char};
pub use widget::{
    DiagnosticItem, DiagnosticSeverity, EditorAction, EditorState, EditorWidget,
    read_clipboard_text,
};
