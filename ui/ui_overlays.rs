//! Shared transient UI overlay state (Select dropdown, in-app FilePicker, FindBar,
//! prompt history, highlighted setting) kept out of `state.rs` so `state.rs` stays under 700 lines.

use rune::TextEdit;

use crate::models::SettingsSubTab;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
    pub desc: String,
}

impl SelectOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>, desc: impl Into<String>) -> Self {
        Self { value: value.into(), label: label.into(), desc: desc.into() }
    }
}

#[derive(Debug, Clone)]
pub struct SelectRequest {
    pub id: String,
    pub title: String,
    pub selected: String,
    pub options: Vec<SelectOption>,
    pub search: TextEdit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePickerMode {
    File,
    Folder,
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct FilePickerState {
    pub open: bool,
    pub mode: FilePickerMode,
    pub target: String,
    pub cwd: String,
    pub search: TextEdit,
    pub entries: Vec<FileEntry>,
    pub err: String,
    pub show_hidden: bool,
}

impl Default for FilePickerState {
    fn default() -> Self {
        Self {
            open: false,
            mode: FilePickerMode::File,
            target: String::new(),
            cwd: String::new(),
            search: TextEdit::new(""),
            entries: Vec::new(),
            err: String::new(),
            show_hidden: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FindBarState {
    pub open: bool,
    pub query: TextEdit,
    pub active_idx: usize,
}

impl Default for FindBarState {
    fn default() -> Self {
        Self { open: false, query: TextEdit::new(""), active_idx: 0 }
    }
}

#[derive(Debug, Clone)]
pub struct ToastItem {
    pub id: u64,
    pub text: String,
    pub until: f64,
}

#[derive(Debug, Clone)]
pub struct UiOverlays {
    pub select: Option<SelectRequest>,
    pub file_picker: FilePickerState,
    pub find_bar: FindBarState,
    pub session_menu_open: bool,
    pub rename_dialog_open: bool,
    pub rename_input: TextEdit,
    pub delete_confirm_open: bool,
    pub call_mode_open: bool,
    pub live_menu_open: bool,
    pub onboarding_step: u8,
    pub setup_page: u8,       // 0 = Curated Setup home, 1 = Inferences, 2 = Models, 3 = Agents, 4 = Perception
    pub adb_pair_state: u8,   // 0 = idle, 1 = watching, 2 = pin ready, 3 = paired/pinning
    pub adb_pair_detail: String,
    pub pair_mode: u8,        // 0 = CLI, 1 = Desktop
    pub pair_sheet: u8,       // 0 = none, 1 = 6-digit code, 2 = manual server
    pub pair_busy: bool,
    pub pair_error: String,
    pub aura_pulse_at: f64,
    pub pair_code_in: TextEdit,
    pub issued_pair_code: String,
    pub issued_pair_link: String,
    pub prompt_history: Vec<String>,
    pub prompt_hist_idx: Option<usize>,
    pub highlighted_setting: Option<(SettingsSubTab, String, f64)>,
    pub toasts: Vec<ToastItem>,
    pub next_toast_id: u64,
}

impl Default for UiOverlays {
    fn default() -> Self {
        Self {
            select: None,
            file_picker: FilePickerState::default(),
            find_bar: FindBarState::default(),
            session_menu_open: false,
            rename_dialog_open: false,
            rename_input: TextEdit::new(""),
            delete_confirm_open: false,
            call_mode_open: false,
            live_menu_open: false,
            onboarding_step: 0,
            setup_page: 0,
            adb_pair_state: 0,
            adb_pair_detail: String::new(),
            pair_mode: 0,
            pair_sheet: 0,
            pair_busy: false,
            pair_error: String::new(),
            aura_pulse_at: -10.0,
            pair_code_in: TextEdit::new(""),
            issued_pair_code: String::new(),
            issued_pair_link: String::new(),
            prompt_history: Vec::new(),
            prompt_hist_idx: None,
            highlighted_setting: None,
            toasts: Vec::new(),
            next_toast_id: 1,
        }
    }
}

impl UiOverlays {
    pub fn record_prompt(&mut self, text: &str) {
        let t = text.trim();
        if t.is_empty() {
            return;
        }
        if self.prompt_history.last().map(String::as_str) != Some(t) {
            self.prompt_history.push(t.to_string());
            if self.prompt_history.len() > 50 {
                self.prompt_history.remove(0);
            }
        }
        self.prompt_hist_idx = None;
    }

    pub fn push_toast(&mut self, text: impl Into<String>, now: f64) {
        let txt = text.into();
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        self.toasts.push(ToastItem { id, text: txt, until: now + 3.2 });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn prune_toasts(&mut self, now: f64) -> bool {
        let before = self.toasts.len();
        self.toasts.retain(|t| now < t.until);
        self.toasts.len() != before
    }
}
