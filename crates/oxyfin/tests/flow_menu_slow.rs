//! A context menu whose rows wait for the server shows bones for them at once, and says so
//! when the server takes too long; its other rows stay usable.

use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use page::{ContextMenu, MenuAction, MenuEntry, MenuPage};
use slint::{ComponentHandle, ModelRc, VecModel};

#[allow(missing_docs)]
mod page {
    slint::slint! {
        import { ContextMenu, ContextMenuOverlay, MenuAction, MenuEntry } from "ui/components/context_menu.slint";
        import { Theme } from "ui/theme.slint";

        export { ContextMenu, MenuAction, MenuEntry }

        export component MenuPage inherits Window {
            out property <duration> slow-delay: Theme.menu-slow-delay;

            width: 800px;
            height: 600px;

            ContextMenuOverlay {
                width: parent.width;
                height: parent.height;
            }
        }
    }
}

const TITLE: &str = "Test Show";

fn entry(action: MenuAction, pending: bool, divider_before: bool) -> MenuEntry {
    MenuEntry {
        action,
        detail: Default::default(),
        divider_before,
        pending,
    }
}

/// A menu opened on a series whose next episode is still asked for.
fn waiting_menu() -> MenuPage {
    i_slint_backend_testing::init_no_event_loop();
    let page = MenuPage::new().unwrap_or_else(|err| panic!("cannot create the page: {err}"));
    page.show()
        .unwrap_or_else(|err| panic!("cannot show the page: {err}"));
    let menu = page.global::<ContextMenu>();
    let serial = menu.invoke_show(
        "series".into(),
        false,
        100.,
        100.,
        false,
        TITLE.into(),
        "".into(),
    );
    menu.set_entries(ModelRc::new(VecModel::from(vec![
        entry(MenuAction::PlayNext, true, true),
        entry(MenuAction::MarkWatched, false, true),
        entry(MenuAction::AddFavorite, false, false),
        entry(MenuAction::Details, false, true),
    ])));
    menu.set_ready_serial(serial);
    // Lets the window start the timers the opening armed.
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    page
}

fn rows(page: &MenuPage) -> Vec<String> {
    ElementHandle::find_by_accessible_label(page, TITLE)
        .find(|element| element.accessible_role() == Some(AccessibleRole::List))
        .map(|panel| {
            panel
                .query_descendants()
                .match_accessible_role(AccessibleRole::Button)
                .find_all()
                .into_iter()
                .filter(|row| row.size().height > 0.)
                .filter_map(|row| row.accessible_label().map(|label| label.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn visible_bones(page: &MenuPage) -> usize {
    ElementHandle::find_by_element_type_name(page, "Bone")
        .filter(|bone| bone.computed_opacity() > 0. && bone.size().width > 0.)
        .count()
}

fn notice(page: &MenuPage) -> bool {
    ElementHandle::find_by_accessible_label(page, "The server is slow to answer")
        .any(|element| element.size().height > 0.)
}

#[test]
fn rows_waiting_for_the_server_show_bones_at_once() {
    let page = waiting_menu();
    assert_eq!(
        rows(&page),
        ["Mark as watched", "Add to favorites", "Details"],
        "the rows known without the server can be chosen"
    );
    assert!(visible_bones(&page) > 0, "the waiting row shows its bones");
    assert!(!notice(&page), "no notice before the delay");
}

#[test]
fn a_slow_answer_is_told_in_the_menu() {
    let page = waiting_menu();
    let delay = u64::try_from(page.get_slow_delay()).unwrap_or(u64::MAX);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(delay + 50));
    assert!(notice(&page), "the menu tells the server is slow");
    assert_eq!(
        rows(&page),
        ["Mark as watched", "Add to favorites", "Details"]
    );

    let menu = page.global::<ContextMenu>();
    menu.set_entries(ModelRc::new(VecModel::from(vec![
        entry(MenuAction::PlayNext, false, true),
        entry(MenuAction::MarkWatched, false, true),
    ])));
    menu.set_pending(false);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(10));
    assert!(!notice(&page), "the notice goes once the rows came");
}
