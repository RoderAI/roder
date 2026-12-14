use super::{Block, Renderer, Table};
use gpui::{FontFeatures, FontWeight, Role, div, prelude::*, px};
use pulldown_cmark::Alignment;

const CELL_PADDING_X: f32 = 11.;
const CELL_PADDING_Y: f32 = 8.;
const LINE_HEIGHT: f32 = 18.;

struct Column {
    alignment: Alignment,
    minimum: f32,
    grow: f32,
}

// Each row uses the same flex bases, including rows with empty cells. Bound
// the width contribution of a long URL so it wraps inside its column.
fn columns(table: &Table) -> Vec<Column> {
    let count = table.column_count();
    let mut lengths = vec![6; count];
    for row in &table.rows {
        for (length, cell) in lengths.iter_mut().zip(row) {
            *length = (*length).max(cell.text.chars().take(32).count());
        }
    }
    lengths
        .into_iter()
        .enumerate()
        .map(|(index, length)| Column {
            alignment: table
                .alignments
                .get(index)
                .copied()
                .unwrap_or(Alignment::None),
            minimum: CELL_PADDING_X * 2. + 7. * length.min(14) as f32,
            grow: length as f32,
        })
        .collect()
}

impl Renderer<'_> {
    pub(super) fn table(&mut self, table: Table, index: usize) -> impl IntoElement + use<> {
        let columns = columns(&table);
        let colors = self.colors;
        let mut grid = div()
            .w_full()
            .min_w(px(columns.iter().map(|column| column.minimum).sum::<f32>()))
            .flex_none()
            .flex()
            .flex_col()
            .text_size(px(12.5))
            .line_height(px(LINE_HEIGHT))
            .font_features(FontFeatures(vec![("tnum".into(), 1)].into()));
        for (r, mut cells) in table.rows.into_iter().enumerate() {
            let header = r == 0;
            let mut row = div()
                .id(("table-row", r))
                .role(Role::Row)
                .w_full()
                .flex()
                .flex_none()
                .min_h(px(LINE_HEIGHT + 2. * CELL_PADDING_Y))
                .when(header, |d| {
                    d.bg(colors.panel.blend(colors.ink.opacity(0.035)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.ink)
                })
                .when(!header, |d| {
                    d.border_t_1().border_color(colors.border.opacity(0.75))
                });
            cells.resize_with(columns.len(), Block::default);
            for (i, (cell, column)) in cells.into_iter().zip(&columns).enumerate() {
                // Move the whole text layout so selection and link hitboxes
                // follow the glyphs even in a right-aligned numeric column.
                let content = div().min_w_0().max_w_full().whitespace_normal();
                row = row.child(
                    div()
                        .id(("table-cell", i))
                        .role(if header {
                            Role::ColumnHeader
                        } else {
                            Role::Cell
                        })
                        .aria_label(cell.text.clone())
                        .min_w_0()
                        .flex_basis(px(column.minimum))
                        .flex_grow(column.grow)
                        .flex_shrink_0()
                        .flex()
                        .items_start()
                        .when(column.alignment == Alignment::Center, |d| {
                            d.justify_center()
                        })
                        .when(column.alignment == Alignment::Right, |d| d.justify_end())
                        .px(px(CELL_PADDING_X))
                        .py(px(CELL_PADDING_Y))
                        .child(self.text(cell, content)),
                );
            }
            grid = grid.child(row);
        }
        div()
            .id(("table", index))
            .role(Role::Table)
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .border_1()
            .border_color(colors.border)
            .overflow_hidden()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .child(grid)
    }
}

#[cfg(test)]
mod tests {
    use super::{Alignment, Block, Table, columns};

    fn cell(text: &str) -> Block {
        Block {
            text: text.to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn measurement_rows_share_column_widths_and_alignment() {
        let mut table = Table {
            alignments: vec![Alignment::Left, Alignment::Right],
            rows: vec![
                vec![cell("Metric"), cell("Result")],
                vec![cell("Elapsed time"), cell("222.15 ms")],
                vec![cell("Simulated inference waits"), cell("200 ms")],
            ],
        };
        let widths = columns(&table);
        assert!(widths[0].grow > widths[1].grow);
        assert_eq!(widths[1].alignment, Alignment::Right);
        assert!(widths.iter().map(|c| c.minimum).sum::<f32>() < 300.);
        table.rows.swap(1, 2);
        assert_eq!(columns(&table)[0].minimum, widths[0].minimum);
    }

    #[test]
    fn a_partial_row_or_long_link_cannot_collapse_another_column() {
        let table = Table {
            alignments: vec![Alignment::None, Alignment::Center, Alignment::Right],
            rows: vec![
                vec![cell("Endpoint"), cell("State"), cell("")],
                vec![cell(&format!("https://example.com/{}", "x".repeat(5000)))],
            ],
        };
        let widths = columns(&table);
        assert_eq!(widths.len(), 3);
        assert!(widths[0].minimum < 130.);
        assert!(widths[0].grow < widths[1].grow * 6.);
        assert_eq!(widths[1].alignment, Alignment::Center);
        assert!(widths[2].minimum >= 60.);
    }
}
