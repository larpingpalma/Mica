use crate::app::state::TabState;
use crate::ui::Cx;
use crate::ui::home_view::{
    Tile, clear_on_background_click, group_header, handle_keys, hint, show_tiles,
};
use crate::windows::format::byte_size;
use egui::{ScrollArea, Ui};

const DRIVE_WIDTH: f32 = 254.0;

pub fn show(ui: &mut Ui, cx: &mut Cx, tab: &mut TabState) {
    let places = cx.places;
    if cx.keys {
        let order: Vec<_> = places.drives.iter().map(|d| d.path.clone()).collect();
        handle_keys(ui, cx, tab, &order, &[], DRIVE_WIDTH);
    }
    let area = ui.max_rect();
    ScrollArea::vertical()
        .id_salt(("this-pc", tab.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            clear_on_background_click(ui, area, tab);
            ui.add_space(8.0);
            let collapsed = cx.state.drives_collapsed;
            if group_header(ui, cx, "Devices and drives", collapsed) {
                cx.state.drives_collapsed = !collapsed;
            }
            if collapsed {
                return;
            }
            let tiles: Vec<Tile> = places
                .drives
                .iter()
                .map(|drive| Tile {
                    path: &drive.path,
                    name: &drive.name,
                    // Empty card readers and disc drives have no size.
                    detail: if drive.total_bytes > 0 {
                        format!(
                            "{} free of {}",
                            byte_size(drive.free_bytes),
                            byte_size(drive.total_bytes)
                        )
                    } else {
                        String::new()
                    },
                    pinned: false,
                    drive: Some(drive),
                })
                .collect();
            if tiles.is_empty() {
                hint(ui, cx, "No drives were found.");
            }
            show_tiles(ui, cx, tab, &tiles, DRIVE_WIDTH);
        });
}
