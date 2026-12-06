//! The element a context menu belongs to keeps its hover outline while the menu is open, and
//! follows the pointer again once it closes.

mod common;

use std::cell::Cell;
use std::rc::Rc;

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use page::OutlinePage;
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition};

#[allow(missing_docs)]
mod page {
    slint::slint! {
        import { PosterCard } from "ui/components/poster_card.slint";
        import { LandscapeCard } from "ui/components/landscape_card.slint";
        import { EpisodeRow } from "ui/components/episode_row.slint";
        import { Chip } from "ui/components/chip.slint";
        import { ContextMenu, ContextMenuOverlay } from "ui/components/context_menu.slint";
        export { ContextMenu } from "ui/components/context_menu.slint";

        export component OutlinePage inherits Window {
            width: 1200px;
            height: 900px;

            out property <bool> poster: poster.highlighted;
            out property <bool> landscape: landscape.highlighted;
            out property <bool> episode: episode.highlighted;
            out property <bool> season: season.highlighted;

            keys := FocusScope {
                capture-key-pressed(event) => {
                    if ContextMenu.open {
                        ContextMenu.key(event);
                        return accept;
                    }
                    reject
                }

                VerticalLayout {
                    alignment: start;
                    spacing: 40px;
                    padding: 20px;

                    HorizontalLayout {
                        alignment: start;
                        spacing: 40px;

                        poster := PosterCard { title: "Poster"; subtitle: "2024"; hover-id: "poster"; }
                        landscape := LandscapeCard { title: "Landscape"; subtitle: "S01E01"; hover-id: "landscape"; }
                    }
                    episode := EpisodeRow { number: "1"; title: "Episode"; menu-id: "episode"; }
                    HorizontalLayout {
                        alignment: start;

                        season := Chip { label: "Season 1"; menu-id: "season"; }
                    }
                }
            }

            ContextMenuOverlay { }

            init => {
                keys.focus();
            }
        }
    }
}

/// Where nothing lies: a press there only closes the menu.
const OUTSIDE: LogicalPosition = LogicalPosition::new(1150., 880.);

fn element(page: &OutlinePage, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(page, label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap_or_else(|| panic!("no element {label}"))
}

fn move_to(page: &OutlinePage, position: LogicalPosition) {
    page.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
}

fn inside(element: &ElementHandle) -> LogicalPosition {
    let at = element.absolute_position();
    LogicalPosition::new(at.x + 20., at.y + 20.)
}

fn escape(page: &OutlinePage) {
    let text: slint::SharedString = Key::Escape.into();
    page.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    page.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

fn right_click(page: &OutlinePage, element: &ElementHandle) {
    let position = inside(element);
    move_to(page, position);
    for event in [
        WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Right,
        },
        WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Right,
        },
    ] {
        page.window().dispatch_event(event);
    }
}

fn press_outside(page: &OutlinePage) {
    common::click_at(page, OUTSIDE);
}

/// Moves the pointer where the menu closed, as the app does once the overlay is gone.
fn settle(page: &OutlinePage, closed_under: &Cell<Option<LogicalPosition>>) {
    if let Some(position) = closed_under.take() {
        move_to(page, position);
    }
}

fn check(
    page: &OutlinePage,
    closed_under: &Cell<Option<LogicalPosition>>,
    label: &str,
    outlined: impl Fn(&OutlinePage) -> bool,
) {
    let target = element(page, label);
    let menu = page.global::<page::ContextMenu>();

    move_to(page, inside(&target));
    assert!(
        outlined(page),
        "{label}: the hovered element has no outline"
    );
    right_click(page, &target);
    assert!(menu.get_open(), "{label}: the right click opened no menu");
    move_to(page, inside(&target));
    assert!(
        outlined(page),
        "{label}: the outline left with the menu open"
    );

    escape(page);
    settle(page, closed_under);
    assert!(!menu.get_open(), "{label}: Escape left the menu open");
    assert!(
        outlined(page),
        "{label}: the outline left the element still pointed at"
    );
    move_to(page, OUTSIDE);
    assert!(
        !outlined(page),
        "{label}: the outline stayed after the pointer left"
    );
    move_to(page, inside(&target));
    assert!(
        outlined(page),
        "{label}: the outline does not follow the pointer"
    );

    right_click(page, &target);
    assert!(
        menu.get_open(),
        "{label}: the second right click opened no menu"
    );
    assert!(
        outlined(page),
        "{label}: the outline left with the menu reopened"
    );
    press_outside(page);
    settle(page, closed_under);
    assert!(
        !menu.get_open(),
        "{label}: the press outside left the menu open"
    );
    assert!(
        !outlined(page),
        "{label}: the outline stayed after the menu closed"
    );
    move_to(page, inside(&target));
    assert!(
        outlined(page),
        "{label}: the outline does not come back with the pointer"
    );
    move_to(page, OUTSIDE);
    assert!(
        !outlined(page),
        "{label}: the outline stayed after the pointer left"
    );

    right_click(page, &target);
    let away = beside(page, label, &target);
    move_to(page, away);
    assert!(
        outlined(page),
        "{label}: the outline left with the pointer on the menu"
    );
    escape(page);
    settle(page, closed_under);
    assert!(
        !outlined(page),
        "{label}: the outline stayed under a pointer resting beside it"
    );
    move_to(page, OUTSIDE);
}

/// A point of the open menu panel, titled `label`, that lies outside `target`.
fn beside(page: &OutlinePage, label: &str, target: &ElementHandle) -> LogicalPosition {
    let panel = ElementHandle::find_by_accessible_label(page, label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::List))
        .unwrap_or_else(|| panic!("{label}: no menu panel"));
    let (at, size) = (panel.absolute_position(), panel.size());
    let (start, end) = (target.absolute_position(), target.size());
    let within = |point: LogicalPosition| {
        point.x >= start.x
            && point.x <= start.x + end.width
            && point.y >= start.y
            && point.y <= start.y + end.height
    };
    [
        LogicalPosition::new(at.x + size.width - 8., at.y + size.height - 8.),
        LogicalPosition::new(at.x + size.width - 8., at.y + 8.),
        LogicalPosition::new(at.x + 8., at.y + size.height - 8.),
    ]
    .into_iter()
    .find(|point| !within(*point))
    .unwrap_or_else(|| panic!("{label}: the menu lies within the element"))
}

#[test]
fn the_element_of_an_open_menu_keeps_its_outline() {
    i_slint_backend_testing::init_no_event_loop();
    let page = OutlinePage::new().unwrap_or_else(|err| panic!("cannot create the page: {err}"));
    page.show()
        .unwrap_or_else(|err| panic!("cannot show the page: {err}"));
    let closed_under = Rc::new(Cell::new(None));
    let recorder = Rc::clone(&closed_under);
    page.global::<page::ContextMenu>()
        .on_closed_under(move |x, y| recorder.set(Some(LogicalPosition::new(x, y))));

    check(&page, &closed_under, "Poster", OutlinePage::get_poster);
    check(
        &page,
        &closed_under,
        "Landscape",
        OutlinePage::get_landscape,
    );
    check(&page, &closed_under, "Episode", OutlinePage::get_episode);
    check(&page, &closed_under, "Season 1", OutlinePage::get_season);
}
