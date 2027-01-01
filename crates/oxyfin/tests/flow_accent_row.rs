//! The swatches of the accent color: their names and states, and the arrow keys.

mod common;

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use page::AccentPage;
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};

#[allow(missing_docs)]
mod page {
    slint::slint! {
        import { AccentRow } from "ui/components/accent_row.slint";

        export component AccentPage inherits Window {
            out property <int> selected;

            width: 800px;
            height: 100px;

            AccentRow {
                selected: root.selected;
                chosen(index) => {
                    root.selected = index;
                }
            }
        }
    }
}

const NAMES: [&str; 6] = ["Cyan", "Blue", "Lavender", "Pink", "Peach", "Turquoise"];

fn page() -> AccentPage {
    i_slint_backend_testing::init_no_event_loop();
    let page = AccentPage::new().unwrap_or_else(|err| panic!("cannot create the page: {err}"));
    page.show()
        .unwrap_or_else(|err| panic!("cannot show the page: {err}"));
    page
}

fn swatch(page: &AccentPage, name: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(page, name)
        .find(|element| element.accessible_role() == Some(AccessibleRole::RadioButton))
        .unwrap_or_else(|| panic!("no swatch {name}"))
}

fn press(page: &AccentPage, key: Key) {
    let text: slint::SharedString = key.into();
    page.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    page.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

#[test]
fn arrows_move_and_stop_at_the_ends() {
    let page = page();
    common::click(&page, &swatch(&page, "Cyan"));
    press(&page, Key::LeftArrow);
    assert_eq!(page.get_selected(), 0, "left on the first");
    for _ in 0..5 {
        press(&page, Key::RightArrow);
    }
    assert_eq!(page.get_selected(), 5);
    press(&page, Key::RightArrow);
    assert_eq!(page.get_selected(), 5, "right on the last");
    press(&page, Key::LeftArrow);
    assert_eq!(page.get_selected(), 4, "the focus was lost");
}

#[test]
fn each_swatch_has_a_name_and_a_state() {
    let page = page();
    for (chosen, name) in (0..).zip(NAMES) {
        common::click(&page, &swatch(&page, name));
        assert_eq!(page.get_selected(), chosen);
        let group = ElementHandle::find_by_accessible_label(&page, "Accent color")
            .find(|element| element.accessible_role() == Some(AccessibleRole::RadioGroup))
            .unwrap_or_else(|| panic!("no group"));
        assert_eq!(group.accessible_description().as_deref(), Some(name));
        for other in NAMES {
            assert_eq!(
                swatch(&page, other).accessible_checked(),
                Some(other == name),
                "{other} with {name} chosen"
            );
        }
    }
}

#[test]
fn the_focus_ring_shows_for_the_keyboard_only() {
    let page = page();
    let ring = || ElementHandle::find_by_element_id(&page, "AccentRow::ring").count();
    assert_eq!(ring(), 0, "before any focus");
    press(&page, Key::Tab);
    assert_eq!(ring(), 1, "reached with Tab");
    common::click(&page, &swatch(&page, "Pink"));
    assert_eq!(ring(), 0, "after a click");
    press(&page, Key::RightArrow);
    assert_eq!(page.get_selected(), 4);
    assert_eq!(ring(), 1, "after an arrow");
}
