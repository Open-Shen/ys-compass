//! Kit's sheet as Collapse's notification drawer: under the top band, flush to the right edge.

use gpui_kit::App;
use gpui_kit::component::sheet::Sheet;
use gpui_kit::prelude::*;

use crate::ui::tokens;

/// Styles a sheet that `window.open_sheet` built.
///
/// The band offset comes from `Theme::sheet.margin_top`.
pub(crate) fn side_sheet(sheet: Sheet, cx: &App) -> Sheet {
    let palette = tokens::palette(cx);

    sheet
        .size(tokens::SHEET_WIDTH)
        .bg(palette.notification_panel)
        .text_color(palette.text)
        .border_color(palette.stroke)
        .rounded_tl(tokens::RADIUS_OVERLAY)
        .rounded_bl(tokens::RADIUS_OVERLAY)
}
