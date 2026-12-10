#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! dictatingUnicorns' composition root: the one place that knows every crate
//! and picks the concrete adapters. No business logic here.

mod dictation;

use application::dictation_service::{Request, ServiceEvent};
use application::ports::{HotkeyAction, HotkeyBinding, HotkeySource, SettingsRepository};
use domain::session::SessionState;
use domain::settings::{Hotkey, Settings};
use infrastructure::hotkeys::global_hotkeys::GlobalHotkeys;
use infrastructure::settings::toml_settings::TomlSettings;
use presentation::i18n;
use presentation::intent::UiIntent;
use presentation::status::{hotkey_label, ModelStatus, Status};

/// The suite's unicorn, holding a microphone.
const ICON_PNG: &[u8] = include_bytes!("../../../assets/icon.png");

struct DictatingUnicorns {
    /// The icon at the title bar's left; `None` if it could not be decoded.
    icon: Option<egui::TextureHandle>,
    /// Kept alive: dropping it would release the hotkeys.
    _hotkeys: Option<GlobalHotkeys>,
    channels: Option<dictation::Channels>,
    status: Status,
}

impl DictatingUnicorns {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let palettes = unicorns_ui::Palettes::family();
        unicorns_ui::install(&cc.egui_ctx, &palettes, egui::ThemePreference::System);
        let (settings, notice) = load_settings();
        let mut status = Status {
            model: ModelStatus::Loading,
            session: SessionState::Idle,
            hotkey: hotkey_label(&settings.dictation_hotkey, cfg!(target_os = "macos")),
            trigger: settings.trigger,
            mode: settings.default_mode,
            // Shown once registered: another app may hold it.
            switch_hotkey: None,
            notice,
        };
        // On the window's thread: global hotkeys need its event loop.
        let hotkeys = register_hotkeys(&settings)
            .map(|(hotkeys, switch)| {
                match switch {
                    Ok(Some(hotkey)) => {
                        status.switch_hotkey =
                            Some(hotkey_label(&hotkey, cfg!(target_os = "macos")));
                    }
                    Ok(None) => {}
                    Err(e) => status.notice = Some(e),
                }
                hotkeys
            })
            .map_err(|e| status.notice = Some(e))
            .ok();
        let channels = hotkeys.as_ref().and_then(|hotkeys| {
            let ctx = cc.egui_ctx.clone();
            dictation::start(settings, hotkeys.events(), move || ctx.request_repaint())
                .map_err(|e| status.notice = Some(format!("la dictée n'a pas démarré : {e}")))
                .ok()
        });
        Self {
            icon: icon_texture(&cc.egui_ctx),
            _hotkeys: hotkeys,
            channels,
            status,
        }
    }

    /// Takes in what the threads said since the last frame.
    fn listen(&mut self) {
        let Some(channels) = &self.channels else {
            return;
        };
        for model in channels.model.try_iter() {
            self.status.model = model;
        }
        for event in channels.service.try_iter() {
            match event {
                ServiceEvent::State(state) => {
                    if state == SessionState::Listening {
                        self.status.notice = None;
                    }
                    self.status.session = state;
                }
                ServiceEvent::NothingHeard => {
                    self.status.notice = Some("Rien entendu.".into());
                }
                ServiceEvent::Busy => {
                    self.status.notice = Some("Une dictée est déjà en cours.".into());
                }
                ServiceEvent::Failed(error) => {
                    log::warn!("dictée : {error}");
                    self.status.notice = Some(error.to_string());
                }
                // The preview bubble comes with milestone 6.
                ServiceEvent::ModeChanged(mode) => self.status.mode = mode,
                ServiceEvent::Preview { .. } | ServiceEvent::PreviewClosed => {}
            }
        }
    }
}

/// The settings from `settings.toml`, written with the defaults the first
/// time so they can be edited by hand until the settings window comes. On
/// a bad file: the defaults, and why.
fn load_settings() -> (Settings, Option<String>) {
    let Some(store) = TomlSettings::in_config_dir() else {
        return (Settings::default(), None);
    };
    match store.load() {
        Ok(settings) => {
            if !store.exists() {
                if let Err(e) = store.save(&settings) {
                    log::warn!("{e}");
                }
            }
            (settings, None)
        }
        Err(e) => {
            log::warn!("{e}");
            (
                Settings::default(),
                Some(format!("{e} ; réglages par défaut")),
            )
        }
    }
}

/// The dictation hotkey and the mode hotkey, registered system-wide.
/// The hotkeys, and the mode hotkey if it could be registered: dictation
/// still works without it, so its failure is only told.
fn register_hotkeys(
    settings: &Settings,
) -> Result<(GlobalHotkeys, Result<Option<Hotkey>, String>), String> {
    let mut hotkeys = GlobalHotkeys::new().map_err(|e| e.to_string())?;
    hotkeys
        .register(&HotkeyBinding {
            action: HotkeyAction::Dictate,
            hotkey: settings.dictation_hotkey,
        })
        .map_err(|e| e.to_string())?;
    let switch = match settings.switch_mode_hotkey {
        Some(hotkey) => hotkeys
            .register(&HotkeyBinding {
                action: HotkeyAction::SwitchMode,
                hotkey,
            })
            .map(|()| Some(hotkey))
            .map_err(|e| {
                log::warn!("touche de changement de mode : {e}");
                format!("changement de mode au clavier indisponible ({e}) : dites « mode tableur »")
            }),
        None => Ok(None),
    };
    Ok((hotkeys, switch))
}

impl eframe::App for DictatingUnicorns {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.listen();
        let intent = presentation::main_window::show(ctx, self.icon.as_ref(), &self.status);
        let level = self
            .channels
            .as_ref()
            .map_or(0.0, |channels| channels.meter.level());
        presentation::indicator::show(ctx, self.status.session, level);
        if let (Some(intent), Some(channels)) = (intent, &self.channels) {
            let request = match intent {
                UiIntent::SwitchMode(mode) => Request::SwitchMode(mode),
            };
            let _ = channels.requests.send(request);
        }
    }
}

/// The icon's pixels, for the window and the taskbar.
fn icon_data() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(ICON_PNG)
        .map_err(|e| log::warn!("icône illisible : {e}"))
        .ok()
}

/// The icon uploaded once for the title bar.
fn icon_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let data = icon_data()?;
    let size = [data.width as usize, data.height as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &data.rgba);
    Some(ctx.load_texture("app_icon", image, egui::TextureOptions::LINEAR))
}

/// The main window: without the system's frame, the title bar being the
/// app's (unicorns-ui), except on macOS, which keeps its buttons over it.
fn viewport() -> egui::ViewportBuilder {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(i18n::APP_NAME)
        // Wayland app id / X11 WM_CLASS, for the desktop's icon and name.
        .with_app_id("dictating-unicorns")
        .with_inner_size([720.0, 480.0])
        .with_min_inner_size([400.0, 300.0]);
    if let Some(icon) = icon_data() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    if cfg!(target_os = "macos") {
        viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
    } else {
        viewport.with_decorations(false)
    }
}

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    log::info!("{} {}", i18n::APP_NAME, env!("CARGO_PKG_VERSION"));

    let options = eframe::NativeOptions {
        viewport: viewport(),
        ..Default::default()
    };
    eframe::run_native(
        i18n::APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(DictatingUnicorns::new(cc)))),
    )
    .map_err(|e| anyhow::anyhow!("la fenêtre n'a pas pu s'ouvrir : {e}"))
}
