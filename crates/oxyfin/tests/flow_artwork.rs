//! What is drawn over artwork stays dark in the light theme, and the top bar of Home follows
//! what is under it.

use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use page::{Appearance, ArtworkPage, PageCard};
use slint::platform::WindowEvent;
use slint::{Color, ComponentHandle, LogicalPosition, ModelRc, VecModel};

#[allow(missing_docs)]
mod page {
    slint::slint! {
        import { HomeScreen, HomeRowKind } from "ui/screens/home.slint";
        import { Appearance, CardData, Theme } from "ui/theme.slint";

        export { Appearance, CardData as PageCard }

        export component ArtworkPage inherits Window {
            in property <bool> with-banner: true;
            in property <[CardData]> cards;
            out property <bool> over-banner: home.over-banner;
            out property <color> artwork-accent: Theme.artwork.accent;
            out property <color> artwork-text: Theme.artwork.text-primary;

            width: 1000px;
            height: 600px;

            home := HomeScreen {
                settled: true;
                banner: { has: root.with-banner, title: "Featured" };
                rows: [
                    { title: "First", kind: HomeRowKind.poster, items: root.cards },
                    { title: "Second", kind: HomeRowKind.poster, items: root.cards },
                    { title: "Third", kind: HomeRowKind.poster, items: root.cards },
                ];
            }
        }
    }
}

fn page(theme: i32) -> ArtworkPage {
    i_slint_backend_testing::init_no_event_loop();
    let page = ArtworkPage::new().unwrap_or_else(|err| panic!("cannot create the page: {err}"));
    page.global::<Appearance>().set_theme(theme);
    let card = PageCard {
        title: "Poster".into(),
        ..Default::default()
    };
    page.set_cards(ModelRc::new(VecModel::from(vec![card])));
    page.show()
        .unwrap_or_else(|err| panic!("cannot show the page: {err}"));
    page
}

fn scroll(page: &ArtworkPage, delta_y: f32) {
    page.window().dispatch_event(WindowEvent::PointerScrolled {
        position: LogicalPosition::new(500., 400.),
        delta_x: 0.,
        delta_y,
    });
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(500));
}

#[test]
fn artwork_colors_ignore_the_theme() {
    let page = page(0);
    for theme in [0, 1] {
        page.global::<Appearance>().set_theme(theme);
        assert_eq!(
            page.get_artwork_accent(),
            Color::from_rgb_u8(0x4c, 0xc9, 0xf0)
        );
        assert_eq!(
            page.get_artwork_text(),
            Color::from_rgb_u8(0xe8, 0xeb, 0xf1)
        );
    }
}

#[test]
fn the_top_bar_matches_what_is_under_it() {
    let page = page(1);
    let bar = ElementHandle::find_by_accessible_label(&page, "Navigation")
        .find(|element| element.accessible_role() == Some(AccessibleRole::TabList))
        .unwrap_or_else(|| panic!("no top bar"))
        .size()
        .height;
    assert!(page.get_over_banner());
    scroll(&page, -bar / 4.);
    assert!(page.get_over_banner(), "barely scrolled");
    scroll(&page, -bar);
    assert!(!page.get_over_banner(), "scrolled past the bar");
    scroll(&page, 2. * bar);
    assert!(page.get_over_banner(), "scrolled back");
    page.set_with_banner(false);
    assert!(!page.get_over_banner(), "without a banner");
}

#[test]
fn the_banner_fades_into_a_light_page_below_its_buttons() {
    let page = page(1);
    let fade = || ElementHandle::find_by_element_id(&page, "Banner::page-fade").next();
    let element = fade().unwrap_or_else(|| panic!("no fade in the light theme"));
    let button = ElementHandle::find_by_accessible_label(&page, "Play")
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap_or_else(|| panic!("no play button"));
    assert!(element.size().height > 0.);
    assert!(
        element.absolute_position().y >= button.absolute_position().y + button.size().height,
        "the fade reaches the buttons"
    );
    page.global::<Appearance>().set_theme(0);
    assert!(fade().is_none(), "the dark theme has its own");
}
