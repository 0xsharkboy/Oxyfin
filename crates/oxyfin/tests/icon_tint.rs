//! Icons come from their files in the dark theme, and are asked in the theme's colors otherwise.

use std::cell::RefCell;
use std::rc::Rc;

use page::{Appearance, IconsPage, PageIcons};
use slint::{Color, ComponentHandle, Image};

#[allow(missing_docs)]
mod page {
    slint::slint! {
        import { Appearance } from "ui/theme.slint";
        import { Icons } from "ui/icons.slint";

        export { Appearance, Icons as PageIcons }

        export component IconsPage inherits Window {
            out property <image> check: Icons.check;
            out property <image> check-accent: Icons.check-accent;
            out property <image> check-on-accent: Icons.check-on-accent;
            out property <image> search-secondary: Icons.search-secondary;
        }
    }
}

const DARK: i32 = 0;
const LIGHT: i32 = 1;

type Calls = Rc<RefCell<Vec<(String, u32)>>>;

fn page() -> (IconsPage, Calls) {
    i_slint_backend_testing::init_no_event_loop();
    let page = IconsPage::new().unwrap_or_else(|err| panic!("cannot create the page: {err}"));
    let calls = Calls::default();
    let record = Rc::clone(&calls);
    page.global::<PageIcons>().on_tinted(move |name, color| {
        record.borrow_mut().push((name.to_string(), rgb(color)));
        oxyfin::icons::tinted(&name, color)
    });
    (page, calls)
}

fn rgb(color: Color) -> u32 {
    u32::from_be_bytes([0, color.red(), color.green(), color.blue()])
}

fn images(page: &IconsPage) -> [Image; 4] {
    [
        page.get_check(),
        page.get_check_accent(),
        page.get_check_on_accent(),
        page.get_search_secondary(),
    ]
}

#[test]
fn the_dark_theme_uses_the_files() {
    let (page, calls) = page();
    page.global::<Appearance>().set_theme(DARK);
    for image in images(&page) {
        assert_eq!(image.size().width, 24);
    }
    assert!(calls.borrow().is_empty());
}

#[test]
fn the_light_theme_asks_for_each_color() {
    let (page, calls) = page();
    page.global::<Appearance>().set_theme(LIGHT);
    images(&page);
    let expected = [
        ("check", 0x12151c),
        ("check", 0x0574ad),
        ("check", 0xffffff),
        ("search", 0x434c5e),
    ]
    .map(|(name, color)| (name.to_owned(), color));
    assert_eq!(*calls.borrow(), expected);
}

#[test]
fn icons_follow_a_change() {
    let (page, calls) = page();
    page.global::<Appearance>().set_theme(DARK);
    let files = images(&page);
    page.global::<Appearance>().set_theme(LIGHT);
    let light = images(&page);
    assert_eq!(calls.borrow().len(), 4);
    for (file, light) in files.iter().zip(&light) {
        assert!(file != light);
        assert_eq!(light.size().width, 24);
    }
    page.global::<Appearance>().set_theme(DARK);
    assert!(images(&page) == files);
    assert_eq!(calls.borrow().len(), 4);
}

#[test]
fn another_accent_tints_the_accent_icons_only() {
    let (page, calls) = page();
    page.global::<Appearance>().set_theme(DARK);
    page.global::<Appearance>().set_accent(3);
    images(&page);
    assert_eq!(*calls.borrow(), [("check".to_owned(), 0xff9ecb)]);
}
