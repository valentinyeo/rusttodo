use crate::core::store::{TaskIndex, TodoStore};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub bg: u32,
    pub surface: u32,
    pub input: u32,
    pub hover: u32,
    pub sel: u32,
    pub border: u32,
    pub accent: u32,
    pub accent_hi: u32,
    pub text: u32,
    pub muted: u32,
    pub faint: u32,
    pub danger: u32,
    pub on_accent: u32,
}

pub const DARK_PALETTE: Palette = Palette {
    bg: 0x001B_1818,
    surface: 0x0027_2323,
    input: 0x002B_2525,
    hover: 0x0031_2C2C,
    sel: 0x0036_2F2F,
    border: 0x003A_3333,
    accent: 0x00F1_6663,
    accent_hi: 0x00F8_8C81,
    text: 0x00E7_E4E4,
    muted: 0x00AA_A1A1,
    faint: 0x007A_7171,
    danger: 0x0044_44EF,
    on_accent: 0x00FA_FAFA,
};

pub const LIGHT_PALETTE: Palette = Palette {
    bg: 0x00F5_F4F4,
    surface: 0x00FF_FFFF,
    input: 0x00FF_FFFF,
    hover: 0x00EC_E9E9,
    sel: 0x00FB_E8E7,
    border: 0x00DB_D6D6,
    accent: 0x00E5_464F,
    accent_hi: 0x00F1_6663,
    text: 0x001B_1818,
    muted: 0x005B_5252,
    faint: 0x00AA_A1A1,
    danger: 0x0026_26DC,
    on_accent: 0x00FF_FFFF,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub pad: i32,
    pub header_y: i32,
    pub header_h: i32,
    pub input_y: i32,
    pub input_h: i32,
    pub add_x: i32,
    pub add_w: i32,
    pub clear_x: i32,
    pub clear_y: i32,
    pub clear_w: i32,
    pub clear_h: i32,
    pub dock_x: i32,
    pub dock_w: i32,
    pub dock_h: i32,
    pub list_y: i32,
    pub list_bottom: i32,
    pub list_right: i32,
    pub row_h: i32,
    pub row_gap: i32,
    pub footer_y: i32,
}

impl Layout {
    pub fn compute(panel_w: i32, panel_h: i32, dpi: i32) -> Self {
        let px = |v: i32| (v * dpi + 48) / 96;
        let pad = px(14);
        let header_h = px(42);
        let input_h = px(38);
        let gap = px(12);
        let row_h = px(36);
        let row_gap = px(6);
        let add_w = px(58);
        let clear_w = px(54);
        let clear_h = px(24);
        let dock_w = px(64);
        let header_y = pad;
        let input_y = header_y + header_h;
        let list_y = input_y + input_h + gap;
        let footer_h = px(26);

        Self {
            pad,
            header_y,
            header_h,
            input_y,
            input_h,
            add_x: panel_w - pad - add_w,
            add_w,
            clear_x: panel_w - pad - clear_w,
            clear_y: header_y + (header_h - clear_h) / 2,
            clear_w,
            clear_h,
            dock_x: panel_w - pad - clear_w - px(8) - dock_w,
            dock_w,
            dock_h: clear_h,
            list_y,
            list_bottom: panel_h - pad - footer_h,
            list_right: panel_w - pad - px(10),
            row_h,
            row_gap,
            footer_y: panel_h - pad - footer_h,
        }
    }

    pub fn visible_rows(self) -> usize {
        let stride = (self.row_h + self.row_gap).max(1);
        let span = (self.list_bottom - self.list_y + self.row_gap).max(0);
        (span / stride).max(1) as usize
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelMode {
    Normal,
    ConfirmPurge,
    Editing(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelModel {
    pub store: TodoStore,
    pub order: Vec<usize>,
    pub selected: Option<usize>,
    pub scroll: usize,
    pub mode: PanelMode,
}

impl Default for PanelModel {
    fn default() -> Self {
        Self::new(TodoStore::new())
    }
}

impl PanelModel {
    pub fn new(store: TodoStore) -> Self {
        let order = store.display_order();
        Self {
            store,
            order,
            selected: None,
            scroll: 0,
            mode: PanelMode::Normal,
        }
    }

    pub fn replace_store(&mut self, store: TodoStore, visible_rows: usize) {
        self.store = store;
        self.mode = PanelMode::Normal;
        self.reconcile(visible_rows);
    }

    pub fn display_pos_of(&self, task_idx: usize) -> Option<usize> {
        self.order.iter().position(|&idx| idx == task_idx)
    }

    pub fn add_task(&mut self, raw: &str, visible_rows: usize) -> bool {
        let Some(idx) = self.store.add(raw) else {
            return false;
        };
        self.selected = Some(idx.zero_based());
        self.reconcile(visible_rows);
        true
    }

    pub fn toggle_selected(&mut self, visible_rows: usize) -> bool {
        let Some(sel) = self.selected else {
            return false;
        };
        self.toggle_task(sel, visible_rows)
    }

    pub fn toggle_task(&mut self, task_idx: usize, visible_rows: usize) -> bool {
        if !self.store.toggle_done(task_idx) {
            return false;
        }
        self.selected = Some(task_idx);
        self.reconcile(visible_rows);
        true
    }

    pub fn delete_selected(&mut self, visible_rows: usize) -> bool {
        let Some(sel) = self.selected else {
            return false;
        };
        self.delete_task(sel, visible_rows)
    }

    pub fn delete_task(&mut self, task_idx: usize, visible_rows: usize) -> bool {
        let Some(one_based) = TaskIndex::from_one_based(task_idx + 1) else {
            return false;
        };
        if !self.store.remove(one_based) {
            return false;
        }
        if self.store.is_empty() {
            self.selected = None;
        } else if let Some(sel) = self.selected {
            if sel >= self.store.len() {
                self.selected = Some(self.store.len() - 1);
            }
        }
        self.mode = PanelMode::Normal;
        self.reconcile(visible_rows);
        true
    }

    pub fn start_edit(&mut self) -> Option<usize> {
        let sel = self.selected?;
        if sel < self.store.len() {
            self.mode = PanelMode::Editing(sel);
            Some(sel)
        } else {
            None
        }
    }

    pub fn commit_edit(&mut self, raw_text: &str, visible_rows: usize) -> bool {
        let PanelMode::Editing(idx) = self.mode else {
            return false;
        };
        self.mode = PanelMode::Normal;
        let Some(one_based) = TaskIndex::from_one_based(idx + 1) else {
            return false;
        };
        let changed = self.store.edit(one_based, raw_text) == Some(true);
        self.reconcile(visible_rows);
        changed
    }

    pub fn cancel_edit(&mut self) {
        if matches!(self.mode, PanelMode::Editing(_)) {
            self.mode = PanelMode::Normal;
        }
    }

    pub fn request_purge(&mut self) {
        if !self.store.is_empty() {
            self.mode = PanelMode::ConfirmPurge;
        }
    }

    pub fn purge_all(&mut self, visible_rows: usize) {
        self.store.clear_all();
        self.selected = None;
        self.scroll = 0;
        self.mode = PanelMode::Normal;
        self.reconcile(visible_rows);
    }

    pub fn purge_done(&mut self, visible_rows: usize) {
        self.store.clear_done();
        if self.store.is_empty() {
            self.selected = None;
        } else if let Some(sel) = self.selected {
            if sel >= self.store.len() {
                self.selected = Some(self.store.len() - 1);
            }
        }
        self.mode = PanelMode::Normal;
        self.reconcile(visible_rows);
    }

    pub fn move_selection(&mut self, delta: isize, visible_rows: usize) {
        if self.order.is_empty() {
            self.selected = None;
            return;
        }
        let next_display = match self.selected.and_then(|s| self.display_pos_of(s)) {
            None => 0,
            Some(pos) => {
                let raw = pos as isize + delta;
                raw.clamp(0, (self.order.len() - 1) as isize) as usize
            }
        };
        self.selected = Some(self.order[next_display]);
        self.ensure_visible(visible_rows);
    }

    pub fn scroll_by(&mut self, delta: isize, visible_rows: usize) {
        let max_scroll = self.store.len().saturating_sub(visible_rows.max(1));
        let raw = self.scroll as isize + delta;
        self.scroll = raw.clamp(0, max_scroll as isize) as usize;
    }

    pub fn reconcile(&mut self, visible_rows: usize) {
        self.order = self.store.display_order();
        if self.store.is_empty() {
            self.selected = None;
            self.scroll = 0;
            if matches!(self.mode, PanelMode::Editing(_) | PanelMode::ConfirmPurge) {
                self.mode = PanelMode::Normal;
            }
            return;
        }
        if let Some(sel) = self.selected {
            if sel >= self.store.len() {
                self.selected = Some(self.store.len() - 1);
            }
        }
        if let PanelMode::Editing(idx) = self.mode {
            if idx >= self.store.len() {
                self.mode = PanelMode::Normal;
            }
        }
        self.ensure_visible(visible_rows);
    }

    fn ensure_visible(&mut self, visible_rows: usize) {
        let vis = visible_rows.max(1);
        if let Some(di) = self.selected.and_then(|s| self.display_pos_of(s)) {
            if di < self.scroll {
                self.scroll = di;
            } else if di >= self.scroll + vis {
                self.scroll = di + 1 - vis;
            }
        }
        let max_scroll = self.store.len().saturating_sub(vis);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_last_item_keeps_selection_in_bounds() {
        let mut model = PanelModel::default();
        model.add_task("a", 5);
        model.add_task("b", 5);
        assert_eq!(model.selected, Some(1));
        model.delete_selected(5);
        assert_eq!(model.selected, Some(0));
        model.delete_selected(5);
        assert_eq!(model.selected, None);
    }

    #[test]
    fn move_selection_follows_display_order() {
        let mut model = PanelModel::default();
        model.add_task("first", 5);
        model.add_task("second", 5);
        model.toggle_task(0, 5);
        assert_eq!(model.order, vec![1, 0]);
        model.selected = None;
        model.move_selection(1, 5);
        assert_eq!(model.selected, Some(1));
        model.move_selection(1, 5);
        assert_eq!(model.selected, Some(0));
    }
}
