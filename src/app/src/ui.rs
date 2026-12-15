use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Selectable, Theme};
use gpui_kit::*;

/// Shared section panel matching the profiles empty-state card: transparent
/// over the window background with a dashed hairline border, never a gray fill.
pub(crate) fn section_card(theme: &Theme) -> Div {
    div()
        .p_5()
        .rounded_lg()
        .border_1()
        .border_dashed()
        .border_color(theme.border)
}

/// Segmented option button whose selected state uses the same solid green as
/// `Switch`, without hover reverting to the near-black `primary` color.
pub(crate) fn option_toggle_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    theme: &Theme,
) -> Button {
    let btn = Button::new(id).compact().label(label);
    if selected {
        btn.primary()
            .selected(true)
            .toggled(true)
            .bg(theme.success)
            .border_color(theme.success)
            .text_color(theme.success_foreground)
    } else {
        btn.ghost().toggled(false)
    }
}
