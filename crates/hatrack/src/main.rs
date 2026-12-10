//! Hatrack, the desktop app for `hat`.
//!
//! The app shows what the context files on this machine say. It reads them through the `hat`
//! library, the same code the CLI runs.

use gpui::{
    App, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds, WindowOptions, actions,
    point, prelude::*, px, size,
};
use gpui_platform::application;

use crate::view::RackView;

mod model;
mod new_context;
mod text_input;
mod theme;
mod view;

// An action is a named command. Menus and key bindings send it; a handler receives it.
actions!(hatrack, [Quit, Reload, CloseWindow, NewContext]);

fn main() {
    // `gpui` is the framework; `gpui_platform` picks the backend for the operating system.
    application().run(|cx: &mut App| {
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-r", Reload, None),
            KeyBinding::new("cmd-w", CloseWindow, None),
            KeyBinding::new("cmd-n", NewContext, None),
        ]);
        // The form and its text fields bring their own keys, which apply only inside them.
        text_input::bind_keys(cx);
        new_context::bind_keys(cx);
        cx.set_menus([Menu::new("Hatrack").items([
            MenuItem::action("New Context", NewContext),
            MenuItem::separator(),
            MenuItem::action("Reload", Reload),
            MenuItem::action("Close Window", CloseWindow),
            MenuItem::separator(),
            MenuItem::action("Quit Hatrack", Quit),
        ])]);

        // The app has one window, so closing it quits.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // The app draws its own title bar. macOS keeps the three window buttons and puts
            // them where the bar leaves room for them.
            titlebar: Some(TitlebarOptions {
                title: Some("Hatrack".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.), px(14.))),
            }),
            window_min_size: Some(size(px(720.), px(480.))),
            ..WindowOptions::default()
        };
        // Opening a window is asynchronous: `open_window` returns a task. `detach` lets it run
        // to the end without this code waiting for it, and logs the error if it fails.
        cx.open_window(options, |window, cx| cx.new(|cx| RackView::new(window, cx)))
            .detach_and_log_err(cx);
        cx.activate(true);
    });
}
