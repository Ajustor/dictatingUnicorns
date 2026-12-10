//! The icon in the system tray: the app lives there once its window is
//! closed. Menu: open, text or spreadsheet mode, settings, quit.

use crossbeam_channel::{Receiver, Sender};
use domain::mode::DictationMode;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// What the tray asked the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Open,
    Mode(DictationMode),
    Settings,
    Quit,
}

pub struct Tray {
    /// Kept alive: dropping it removes the icon.
    _icon: TrayIcon,
    text: CheckMenuItem,
    spreadsheet: CheckMenuItem,
    actions: Receiver<TrayAction>,
}

/// Hands `action` to the window and wakes it.
fn send(tx: &Sender<TrayAction>, action: TrayAction, wake: &dyn Fn()) {
    let _ = tx.send(action);
    wake();
}

struct Ids {
    open: MenuId,
    text: MenuId,
    spreadsheet: MenuId,
    settings: MenuId,
    quit: MenuId,
}

impl Ids {
    fn action(&self, id: &MenuId) -> Option<TrayAction> {
        if *id == self.open {
            Some(TrayAction::Open)
        } else if *id == self.text {
            Some(TrayAction::Mode(DictationMode::Text))
        } else if *id == self.spreadsheet {
            Some(TrayAction::Mode(DictationMode::Spreadsheet))
        } else if *id == self.settings {
            Some(TrayAction::Settings)
        } else if *id == self.quit {
            Some(TrayAction::Quit)
        } else {
            None
        }
    }
}

impl Tray {
    /// On the window's thread, once its event loop runs. `wake` repaints
    /// the window so it reads the action.
    pub fn new(
        icon: Option<egui::IconData>,
        mode: DictationMode,
        wake: impl Fn() + Send + Sync + Clone + 'static,
    ) -> Result<Self, String> {
        let open = MenuItem::new("Ouvrir dictatingUnicorns", true, None);
        let text = CheckMenuItem::new("Mode texte", true, mode == DictationMode::Text, None);
        let spreadsheet = CheckMenuItem::new(
            "Mode tableur",
            true,
            mode == DictationMode::Spreadsheet,
            None,
        );
        let settings = MenuItem::new("Réglages…", true, None);
        let quit = MenuItem::new("Quitter", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &open,
            &PredefinedMenuItem::separator(),
            &text,
            &spreadsheet,
            &PredefinedMenuItem::separator(),
            &settings,
            &quit,
        ])
        .map_err(|e| e.to_string())?;

        let ids = Ids {
            open: open.id().clone(),
            text: text.id().clone(),
            spreadsheet: spreadsheet.id().clone(),
            settings: settings.id().clone(),
            quit: quit.id().clone(),
        };
        let (tx, actions) = crossbeam_channel::unbounded();
        let (menu_tx, menu_wake) = (tx.clone(), wake.clone());
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            if let Some(action) = ids.action(&event.id) {
                send(&menu_tx, action, &menu_wake);
            }
        })));
        // A left click on the icon opens the window; the right one, the menu.
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                send(&tx, TrayAction::Open, &wake);
            }
        }));

        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("dictatingUnicorns");
        if let Some(icon) = icon.and_then(|i| Icon::from_rgba(i.rgba, i.width, i.height).ok()) {
            builder = builder.with_icon(icon);
        }
        let icon = builder.build().map_err(|e| e.to_string())?;
        Ok(Self {
            _icon: icon,
            text,
            spreadsheet,
            actions,
        })
    }

    /// What was asked since the last frame.
    pub fn actions(&self) -> Vec<TrayAction> {
        self.actions.try_iter().collect()
    }

    /// Ticks the mode in use.
    pub fn show_mode(&self, mode: DictationMode) {
        self.text.set_checked(mode == DictationMode::Text);
        self.spreadsheet
            .set_checked(mode == DictationMode::Spreadsheet);
    }
}
