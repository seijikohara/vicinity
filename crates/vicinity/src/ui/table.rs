//! The table that the lists with many rows use.

use std::iter;

use gpui_kit::{
    App, Div, Edges, Entity, ParentElement as _, Pixels, SharedString, Styled as _,
    component::{
        Sizable as _, Size, h_flex,
        menu::{PopupMenu, PopupMenuItem},
        table::{DataTable, TableDelegate, TableState},
    },
    div, px,
};

use super::elements::copy;

pub use gpui_kit::component::table::Column;

pub const HEADER_HEIGHT: Pixels = px(28.);
const PADDING: Pixels = px(8.);

/// A table whose columns depend on the width of the page.
pub trait Columns: TableDelegate {
    /// What identifies a column while other columns appear and disappear.
    type Key: Copy + PartialEq;

    fn keys(&self) -> &[Self::Key];

    /// Returns the widths that the table must use again.
    fn widths(&mut self) -> &mut Widths<Self::Key>;
}

/// The widths of the columns. They stay the same when the rows or the visible
/// columns change.
pub struct Widths<K>(Vec<(K, Pixels)>);

impl<K> Default for Widths<K> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<K: PartialEq> Widths<K> {
    /// Returns the width that the user selected, or the default.
    pub fn get(&self, key: &K, default: f32) -> Pixels {
        let width = self.0.iter().find(|(other, _)| other == key);
        width.map_or(px(default), |(_, width)| *width)
    }

    fn set(&mut self, key: K, width: Pixels) {
        self.0.retain(|(other, _)| *other != key);
        self.0.push((key, width));
    }
}

/// Changes the rows or the columns. The table keeps the selected row, the row with
/// an open menu, and the widths of the columns.
pub fn update<D: Columns>(
    state: &Entity<TableState<D>>,
    cx: &mut App,
    change: impl FnOnce(&mut D),
) {
    state.update(cx, |state, cx| {
        let keys = state.delegate().keys().to_vec();
        for (index, key) in keys.into_iter().enumerate() {
            if let Some(width) = state.col_width(index) {
                state.delegate_mut().widths().set(key, width);
            }
        }
        // GPUI Kit follows only the selected row.
        let marked = state.right_clicked_row();
        let marked = marked.and_then(|row| Some((row, state.delegate().row_key(row, cx)?)));
        change(state.delegate_mut());
        state.refresh(cx);
        if let Some((row, key)) = marked {
            let table = state.delegate();
            let is_marked = |row: &usize| table.row_key(*row, cx).as_ref() == Some(&key);
            // Two rows can have the same key, so the current row comes first.
            let mut rows = iter::once(row).chain(0..table.rows_count(cx));
            let row = rows.find(is_marked);
            state.set_right_clicked_row(row, cx);
        }
    });
}

/// Creates a column. The cells use the entire height of a row, and center their
/// content.
pub fn column(name: &'static str, width: Pixels, min_width: f32) -> Column {
    Column::new(name, name)
        .paddings(Edges {
            left: PADDING,
            right: PADDING,
            ..Default::default()
        })
        .width(width)
        .min_width(px(min_width))
}

/// Returns the state of a table whose rows the user can select.
pub fn state<D: TableDelegate>(state: TableState<D>) -> TableState<D> {
    state
        .col_movable(false)
        .col_selectable(false)
        .loop_selection(false)
}

/// Shows a table with rows of a height.
pub fn table<D: TableDelegate>(
    state: &Entity<TableState<D>>,
    label: &'static str,
    row_height: Pixels,
) -> DataTable<D> {
    DataTable::new(state)
        .accessibility_label(label)
        .with_size(Size::Size(row_height))
        .header_row_height(HEADER_HEIGHT)
}

/// Shows text that ends with an ellipsis if the column is narrow. VoiceOver reads
/// the `cell_label` of the table instead.
pub fn text(text: impl Into<SharedString>) -> Div {
    h_flex()
        .size_full()
        .child(div().min_w_0().flex_1().truncate().child(text.into()))
}

/// Adds a command that copies a value of the row.
pub fn copy_item(
    menu: PopupMenu,
    label: &'static str,
    done: &'static str,
    value: Option<String>,
) -> PopupMenu {
    menu.item(
        PopupMenuItem::new(label)
            .disabled(value.is_none())
            .on_click(move |_, window, cx| {
                if let Some(value) = value.clone() {
                    copy(value, done, "", window, cx);
                }
            }),
    )
}
