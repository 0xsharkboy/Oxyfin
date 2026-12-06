//! Instantiates every base component and drives a button through its accessible action.

use std::cell::Cell;
use std::rc::Rc;

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::{AppWindow, Message, Messages};
use page::ComponentsPage;
use slint::ComponentHandle;

#[allow(missing_docs)]
mod page {
    slint::slint! {
        import { Button, ButtonStyle } from "ui/components/button.slint";
        import { IconButton } from "ui/components/icon_button.slint";
        import { NavItem } from "ui/components/nav_item.slint";
        import { TextField } from "ui/components/text_field.slint";
        import { Chip } from "ui/components/chip.slint";
        import { ProgressBar } from "ui/components/progress_bar.slint";
        import { PosterCard } from "ui/components/poster_card.slint";
        import { LandscapeCard } from "ui/components/landscape_card.slint";
        import { CardStatus } from "ui/components/card.slint";
        import { TopBar } from "ui/components/top_bar.slint";
        import { Banner } from "ui/components/banner.slint";
        import { Icons } from "ui/icons.slint";
        import { PlayerControls } from "ui/components/player_controls.slint";
        import { Theme } from "ui/theme.slint";

        export component ComponentsPage inherits Window {
            callback sign-in-clicked();
            callback other-clicked(string);
            // Space the top bar leaves above its tabs.
            out property <length> top-bar-offset: Theme.space-sm;

            VerticalLayout {
                TopBar { }
                Banner { title: "Title"; meta: "2024"; }
                HorizontalLayout {
                    Button { label: "Sign in"; clicked => { root.sign-in-clicked(); } }
                    Button { label: "Secondary"; style: ButtonStyle.secondary; }
                    Button { label: "Ghost"; style: ButtonStyle.ghost; icon: Icons.play; }
                    IconButton { icon: Icons.search; label: "Find"; clicked => { root.other-clicked("Find"); } }
                    NavItem { label: "Start"; active: true; clicked => { root.other-clicked("Start"); } }
                    Chip { label: "Sci-Fi"; selected: true; clicked => { root.other-clicked("Sci-Fi"); } }
                }
                TextField { label: "Server address"; }
                ProgressBar { value: 0.5; }
                HorizontalLayout {
                    PosterCard { title: "Movie"; subtitle: "2024"; status: CardStatus.watched; }
                    LandscapeCard { title: "Series"; subtitle: "S02E05"; status: CardStatus.in-progress; progress: 0.75; clicked => { root.other-clicked("Series"); } }
                }
                PlayerControls { width: 1280px; volume: 50; duration: 10; }
            }
        }
    }
}

#[test]
fn button_runs_its_accessible_action_and_messages_are_translated() {
    i_slint_backend_testing::init_no_event_loop();

    let page = ComponentsPage::new().unwrap();
    let clicks = Rc::new(Cell::new(0));
    let counter = Rc::clone(&clicks);
    page.on_sign_in_clicked(move || counter.set(counter.get() + 1));

    let buttons: Vec<_> = ElementHandle::find_by_accessible_label(&page, "Sign in")
        .filter(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .collect();
    assert_eq!(buttons.len(), 1);
    buttons[0].invoke_accessible_default_action();
    assert_eq!(clicks.get(), 1);

    page.window()
        .set_size(slint::LogicalSize::new(1280., 1400.));
    page.show().unwrap();
    let clicked = Rc::new(std::cell::RefCell::new(Vec::new()));
    let recorder = Rc::clone(&clicked);
    page.on_other_clicked(move |label| recorder.borrow_mut().push(label.to_string()));
    for (label, role) in [
        ("Find", AccessibleRole::Button),
        ("Start", AccessibleRole::Tab),
        ("Sci-Fi", AccessibleRole::Button),
        ("Series", AccessibleRole::Button),
    ] {
        let element = ElementHandle::find_by_accessible_label(&page, label)
            .find(|element| element.accessible_role() == Some(role))
            .unwrap_or_else(|| panic!("no {label} element"));
        let position = element.absolute_position();
        let size = element.size();
        let position = slint::LogicalPosition::new(
            position.x + size.width / 2.0,
            position.y + size.height / 2.0,
        );
        let window = page.window();
        window.dispatch_event(slint::platform::WindowEvent::PointerMoved { position });
        window.dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position,
            button: slint::platform::PointerEventButton::Left,
        });
        window.dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position,
            button: slint::platform::PointerEventButton::Left,
        });
    }
    assert_eq!(*clicked.borrow(), ["Find", "Start", "Sci-Fi", "Series"]);

    let inputs: Vec<_> = ElementHandle::find_by_accessible_label(&page, "Server address")
        .filter(|element| element.accessible_role() == Some(AccessibleRole::TextInput))
        .collect();
    assert_eq!(inputs.len(), 1);
    assert!(
        inputs[0].size().height >= 22.0,
        "an empty text field must keep a clickable line height, got {}",
        inputs[0].size().height
    );

    let center = |label: &str, role: AccessibleRole| {
        let element = ElementHandle::find_by_accessible_label(&page, label)
            .find(|element| element.accessible_role() == Some(role))
            .unwrap();
        element.absolute_position().y + element.size().height / 2.0
    };
    let slider = center("Volume", AccessibleRole::Slider);
    let mute = center("Mute", AccessibleRole::Button);
    assert!(
        (slider - mute).abs() < 1.0,
        "the volume slider must be centered on the mute button: {slider} vs {mute}"
    );

    let window = AppWindow::new().unwrap();
    let text = window
        .global::<Messages>()
        .invoke_message_text(Message::SessionExpired, "".into());
    assert!(!text.is_empty());
}

#[test]
fn top_bar_leaves_room_under_the_window_edge() {
    i_slint_backend_testing::init_no_event_loop();

    let page = ComponentsPage::new().unwrap();
    page.window()
        .set_size(slint::LogicalSize::new(1280., 1400.));
    page.show().unwrap();
    let bar = ElementHandle::find_by_accessible_label(&page, "Navigation")
        .find(|element| element.accessible_role() == Some(AccessibleRole::TabList))
        .unwrap();
    let home = ElementHandle::find_by_accessible_label(&page, "Home")
        .find(|element| element.accessible_role() == Some(AccessibleRole::Tab))
        .unwrap();
    assert_eq!(bar.absolute_position().y, 0.0);
    assert_eq!(
        home.absolute_position().y,
        page.get_top_bar_offset(),
        "the tabs must start one small space under the top of the bar"
    );
}

#[test]
fn top_bar_centres_its_content_with_equal_space_above_and_below() {
    i_slint_backend_testing::init_no_event_loop();

    let page = ComponentsPage::new().unwrap();
    page.window()
        .set_size(slint::LogicalSize::new(1280., 1400.));
    page.show().unwrap();
    let find = |label: &str, role: AccessibleRole| {
        ElementHandle::find_by_accessible_label(&page, label)
            .find(|element| element.accessible_role() == Some(role))
            .unwrap_or_else(|| panic!("no {label}"))
    };
    let bar = find("Navigation", AccessibleRole::TabList);
    let bar_top = bar.absolute_position().y;
    let bar_bottom = bar_top + bar.size().height;
    let centre = (bar_top + bar_bottom) / 2.;
    let margin = page.get_top_bar_offset();
    for (label, role) in [
        ("Home", AccessibleRole::Tab),
        ("Favorites", AccessibleRole::Tab),
        ("Search", AccessibleRole::Button),
        ("Settings", AccessibleRole::Button),
    ] {
        let element = find(label, role);
        let top = element.absolute_position().y;
        let bottom = top + element.size().height;
        assert!(
            top - bar_top >= margin && bar_bottom - bottom >= margin,
            "{label} spans {top}..{bottom}, too close to the edges of the bar {bar_top}..{bar_bottom}"
        );
        assert!(
            ((top + bottom) / 2. - centre).abs() <= 0.5,
            "{label} is centred at {}, the bar at {centre}",
            (top + bottom) / 2.
        );
    }
}
