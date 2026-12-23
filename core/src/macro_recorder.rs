/// Maximum ops stored in a single recorded macro to avoid unbounded growth.
pub const MAX_MACRO_OPS: usize = 10_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MacroOp {
    Insert(String),
    Newline,
    Backspace { word: bool },
    Delete { word: bool },
    MoveLeft { word: bool, shift: bool },
    MoveRight { word: bool, shift: bool },
    MoveUp { shift: bool },
    MoveDown { shift: bool },
    Home { ctrl: bool, shift: bool },
    End { ctrl: bool, shift: bool },
    Tab { shift: bool },
    DuplicateLine,
    DeleteLine,
}

/// Lightweight Notepad++-style macro recorder with text-coalescing so typed
/// phrases store cleanly and replay atomically.
#[derive(Clone, Debug, Default)]
pub struct MacroRecorder {
    recording: bool,
    current: Vec<MacroOp>,
    saved: Vec<MacroOp>,
}

impl MacroRecorder {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn is_recording(&self) -> bool {
        self.recording
    }

    #[inline]
    pub fn has_saved(&self) -> bool {
        !self.saved.is_empty()
    }

    pub fn saved_ops(&self) -> &[MacroOp] {
        &self.saved
    }

    /// Toggles macro recording on/off. Returns `true` if now recording.
    pub fn toggle(&mut self) -> bool {
        if self.recording {
            self.recording = false;
            if !self.current.is_empty() {
                self.saved = std::mem::take(&mut self.current);
            }
            false
        } else {
            self.current.clear();
            self.recording = true;
            true
        }
    }

    pub fn push(&mut self, op: MacroOp) {
        if !self.recording || self.current.len() >= MAX_MACRO_OPS {
            return;
        }
        if let (Some(MacroOp::Insert(prev)), MacroOp::Insert(s)) =
            (self.current.last_mut(), &op)
        {
            if prev.len() + s.len() <= 256 {
                prev.push_str(s);
                return;
            }
        }
        self.current.push(op);
    }
}
