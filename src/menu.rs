//! Native macOS menu bar: the actions it offers, the menu itself, and the bridge to the event loop.
use std::sync::Arc;

use muda::accelerator::{Accelerator, Code, Modifiers};
use muda::{AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use winit::event_loop::EventLoopProxy;

use crate::session::UserEvent;

/// One menu item that does something in the app (standard AppKit items such as Hide are not here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NewTab,
    ClosePane,
    SplitRight,
    SplitDown,
    Rename,
    Copy,
    Paste,
    Find,
    Sidebar,
    Panel,
    Diff,
    Prs,
    Usage,
    JumpWaiting,
    Switcher,
    FontBigger,
    FontSmaller,
    FontReset,
    Settings,
    Quit,
    HelpShortcuts,
    HelpRepo,
    HelpIssue,
}

impl Action {
    pub const ALL: [Action; 23] = [
        Action::NewTab,
        Action::ClosePane,
        Action::SplitRight,
        Action::SplitDown,
        Action::Rename,
        Action::Copy,
        Action::Paste,
        Action::Find,
        Action::Sidebar,
        Action::Panel,
        Action::Diff,
        Action::Prs,
        Action::Usage,
        Action::JumpWaiting,
        Action::Switcher,
        Action::FontBigger,
        Action::FontSmaller,
        Action::FontReset,
        Action::Settings,
        Action::Quit,
        Action::HelpShortcuts,
        Action::HelpRepo,
        Action::HelpIssue,
    ];

    /// Menu item id: snake_case of the variant.
    pub fn id(self) -> &'static str {
        match self {
            Action::NewTab => "new_tab",
            Action::ClosePane => "close_pane",
            Action::SplitRight => "split_right",
            Action::SplitDown => "split_down",
            Action::Rename => "rename",
            Action::Copy => "copy",
            Action::Paste => "paste",
            Action::Find => "find",
            Action::Sidebar => "sidebar",
            Action::Panel => "panel",
            Action::Diff => "diff",
            Action::Prs => "prs",
            Action::Usage => "usage",
            Action::JumpWaiting => "jump_waiting",
            Action::Switcher => "switcher",
            Action::FontBigger => "font_bigger",
            Action::FontSmaller => "font_smaller",
            Action::FontReset => "font_reset",
            Action::Settings => "settings",
            Action::Quit => "quit",
            Action::HelpShortcuts => "help_shortcuts",
            Action::HelpRepo => "help_repo",
            Action::HelpIssue => "help_issue",
        }
    }

    pub fn from_id(id: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.id() == id)
    }
}

fn item(a: Action, text: &str, key: Option<Code>, shift: bool) -> MenuItem {
    let mods = if shift { Modifiers::META | Modifiers::SHIFT } else { Modifiers::META };
    MenuItem::with_id(a.id(), text, true, key.map(|k| Accelerator::new(mods, k)))
}

/// Build the menu bar and make it NSApp's main menu. Call once NSApp exists (from `resumed`).
pub fn install() -> Menu {
    use Action::*;
    let sep = PredefinedMenuItem::separator;
    let about = AboutMetadata {
        name: Some("Cardumen".into()),
        version: Some(env!("CARGO_PKG_VERSION").into()),
        website: Some(env!("CARGO_PKG_REPOSITORY").into()),
        ..Default::default()
    };
    // The first submenu is the app menu; macOS shows the bundle name, not this title.
    let app = Submenu::with_items("Cardumen", true, &[
        &PredefinedMenuItem::about(Some("Acerca de Cardumen"), Some(about)),
        &sep(),
        &item(Settings, "Ajustes…", Some(Code::Comma), false),
        &sep(),
        &PredefinedMenuItem::services(Some("Servicios")),
        &sep(),
        &PredefinedMenuItem::hide(Some("Ocultar Cardumen")),
        &PredefinedMenuItem::hide_others(Some("Ocultar otros")),
        &PredefinedMenuItem::show_all(Some("Mostrar todo")),
        &sep(),
        &item(Quit, "Salir de Cardumen", Some(Code::KeyQ), false),
    ]);
    let file = Submenu::with_items("Archivo", true, &[
        &item(NewTab, "Nueva pestaña", Some(Code::KeyT), false),
        &item(ClosePane, "Cerrar panel", Some(Code::KeyW), false),
        &sep(),
        &item(SplitRight, "Dividir a la derecha", Some(Code::KeyD), false),
        &item(SplitDown, "Dividir hacia abajo", Some(Code::KeyD), true),
        &sep(),
        &item(Rename, "Renombrar pestaña…", Some(Code::KeyR), true),
    ]);
    let edit = Submenu::with_items("Edición", true, &[
        &item(Copy, "Copiar", Some(Code::KeyC), false),
        &item(Paste, "Pegar", Some(Code::KeyV), false),
        &sep(),
        &item(Find, "Buscar en el panel", Some(Code::KeyF), false),
    ]);
    let view = Submenu::with_items("Ver", true, &[
        &item(Sidebar, "Sidebar de sesiones", Some(Code::KeyB), false),
        &item(Panel, "Panel Resumen", Some(Code::KeyI), false),
        &sep(),
        &item(Diff, "Diff", Some(Code::KeyG), false),
        &item(Prs, "PRs y MRs", Some(Code::KeyE), false),
        &item(Usage, "Uso", Some(Code::KeyU), false),
        &sep(),
        &item(JumpWaiting, "Ir a la sesión que espera", Some(Code::KeyJ), false),
        &item(Switcher, "Ir a una pestaña…", Some(Code::KeyP), false),
        &sep(),
        &item(FontBigger, "Aumentar fuente", Some(Code::Equal), false),
        &item(FontSmaller, "Reducir fuente", Some(Code::Minus), false),
        &item(FontReset, "Tamaño original", Some(Code::Digit0), false),
    ]);
    let window = Submenu::with_items("Ventana", true, &[
        &PredefinedMenuItem::minimize(Some("Minimizar")),
        &PredefinedMenuItem::maximize(Some("Zoom")),
    ]);
    let help = Submenu::with_items("Ayuda", true, &[
        &item(HelpShortcuts, "Atajos de teclado", None, false),
        &item(HelpRepo, "Cardumen en GitHub", None, false),
        &sep(),
        &item(HelpIssue, "Reportar un problema", None, false),
    ]);
    let menu = Menu::new();
    // Building fails only on a bad mnemonic or an item already in another menu: neither happens here.
    for sub in [&app, &file, &edit, &view, &window, &help].into_iter().flatten() {
        let _ = menu.append(sub);
    }
    menu.init_for_nsapp();
    // Registered menus get macOS's extras: the window list, and the Help search field.
    if let Ok(w) = &window {
        w.set_as_windows_menu_for_nsapp();
    }
    if let Ok(h) = &help {
        h.set_as_help_menu_for_nsapp();
    }
    menu
}

/// Forward every menu click to the event loop as `UserEvent::Menu(id)`.
pub fn forward(proxy: EventLoopProxy<UserEvent>) {
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let _ = proxy.send_event(UserEvent::Menu(e.id.0));
    })));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        for a in Action::ALL {
            assert_eq!(Action::from_id(a.id()), Some(a), "{a:?}");
        }
        assert_eq!(Action::from_id("nope"), None);
    }
}
