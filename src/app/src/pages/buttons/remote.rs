use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::app::DeckApp;

use super::card::render_mapping_card;
use super::highlight_blue;
use super::layout::{
    BOARD_H, BoardGeometry, CARD_H, LEFT_BUTTONS, PHOTO_COL_W, RIGHT_BUTTONS, Side, card_top,
    connector_route, hotspot_for, side_and_index, to_gpui,
};

pub(crate) fn render_board(app: &DeckApp, cx: &mut Context<DeckApp>) -> Stateful<Div> {
    let wire_color = cx.theme().muted_foreground.opacity(0.45);
    let image = crate::load_remote_image();
    let img_size = image.size(0);
    let img_w = u32::from(img_size.width) as f32;
    let img_h = u32::from(img_size.height) as f32;
    let local = BoardGeometry::compute(PHOTO_COL_W, img_w, img_h);
    let selected = app.selected_button;
    let accent = highlight_blue(cx);

    let mut photo_hotspots = div().absolute().left_0().top_0().size_full();
    for button in LEFT_BUTTONS.iter().chain(RIGHT_BUTTONS.iter()).copied() {
        let hs = hotspot_for(button);
        let is_selected = button == selected;
        photo_hotspots = photo_hotspots.child(
            div()
                .id(("remote-key", button as u8 as u64))
                .debug_selector(move || format!("remote-key-{button:?}"))
                .absolute()
                .left(px(local.photo_x + (hs.cx - hs.w / 2.0) * local.photo_w))
                .top(px(local.photo_y + (hs.cy - hs.h / 2.0) * local.photo_h))
                .w(px(hs.w * local.photo_w))
                .h(px(hs.h * local.photo_h))
                .rounded_full()
                .border_1()
                .border_color(if is_selected {
                    accent.opacity(0.45)
                } else {
                    gpui_kit::transparent_black()
                })
                .cursor_pointer()
                .when(is_selected, |el| el.bg(accent.opacity(0.16)))
                .hover(|s| s.bg(accent.opacity(0.10)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected_button = button;
                    cx.notify();
                })),
        );
    }

    let center_col = div()
        .debug_selector(|| "remote-photo-col".into())
        .w(px(PHOTO_COL_W))
        .h_full()
        .flex_shrink_0()
        .relative()
        .child(
            img(ImageSource::Render(image))
                .absolute()
                .left(px(local.photo_x))
                .top(px(local.photo_y))
                .w(px(local.photo_w))
                .h(px(local.photo_h))
                .object_fit(ObjectFit::Contain),
        )
        .child(photo_hotspots);

    let mut left_col = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .relative()
        .debug_selector(|| "remote-cards-left".into());
    for (ix, button) in LEFT_BUTTONS.iter().enumerate() {
        left_col = left_col.child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(card_top(Side::Left, ix)))
                .h(px(CARD_H))
                .child(render_mapping_card(app, *button, cx)),
        );
    }

    let mut right_col = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .relative()
        .debug_selector(|| "remote-cards-right".into());
    for (ix, button) in RIGHT_BUTTONS.iter().enumerate() {
        right_col = right_col.child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(card_top(Side::Right, ix)))
                .h(px(CARD_H))
                .child(render_mapping_card(app, *button, cx)),
        );
    }

    let wires = canvas(
        move |bounds, _, _| bounds.size.width,
        move |bounds, board_w_px, window, _| {
            let geom = BoardGeometry::compute(f32::from(board_w_px), img_w, img_h);
            for button in LEFT_BUTTONS.iter().chain(RIGHT_BUTTONS.iter()).copied() {
                let is_active = button == selected;
                let side = side_and_index(button).map(|(s, _)| s).unwrap_or(Side::Left);
                let route = connector_route(
                    geom.card_inner_midpoint(button),
                    geom.hotspot_center(button),
                    side,
                );
                let mut pb = PathBuilder::stroke(if is_active { px(1.5) } else { px(1.0) });
                pb.move_to(to_gpui(route.start, bounds.origin));
                pb.cubic_bezier_to(
                    to_gpui(route.end, bounds.origin),
                    to_gpui(route.ctrl1, bounds.origin),
                    to_gpui(route.ctrl2, bounds.origin),
                );
                let color = if is_active {
                    accent.opacity(0.9)
                } else {
                    wire_color
                };
                if let Ok(path) = pb.build() {
                    window.paint_path(path, color);
                }
                let d = if is_active { 6.5 } else { 4.5 };
                let mut dot = fill(
                    Bounds::centered_at(to_gpui(route.end, bounds.origin), size(px(d), px(d))),
                    if is_active { accent } else { wire_color },
                );
                dot.corner_radii = px(d / 2.0).into();
                window.paint_quad(dot);
            }
        },
    )
    .absolute()
    .inset_0();

    div()
        .id("remote-board")
        .debug_selector(|| "remote-board".into())
        .relative()
        .flex()
        .w_full()
        .h(px(BOARD_H))
        .child(left_col)
        .child(center_col)
        .child(right_col)
        .child(wires)
}
