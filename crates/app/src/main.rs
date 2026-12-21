#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! dictatingUnicorns' composition root: the one place that knows every crate
//! and picks the concrete adapters. No business logic here.

mod dictation;
mod tray;
mod updates;

use application::dictation_service::{Request, ServiceEvent};
use application::ports::{
    HotkeyAction, HotkeyBinding, HotkeySource, MicrophoneList, SettingsRepository,
};
use application::use_cases::update_settings::UpdateSettings;
use domain::session::SessionState;
use domain::settings::{Hotkey, Settings};
use infrastructure::audio::cpal_recorder::CpalMicrophones;
use infrastructure::hotkeys::global_hotkeys::GlobalHotkeys;
use infrastructure::settings::toml_settings::TomlSettings;
use presentation::i18n;
use presentation::intent::UiIntent;
use presentation::settings_form::SettingsForm;
use presentation::status::{hotkey_label, ModelStatus, Status};

/// The suite's unicorn, holding a microphone.
const ICON_PNG: &[u8] = include_bytes!("../../../assets/icon.png");

struct DictatingUnicorns {
    /// The icon at the title bar's left; `None` if it could not be decoded.
    icon: Option<egui::TextureHandle>,
    /// Kept alive: dropping it would release the hotkeys.
    hotkeys: Option<GlobalHotkeys>,
    channels: Option<dictation::Channels>,
    status: Status,
    /// The settings in use, as saved.
    settings: Settings,
    /// The settings window, while open.
    settings_form: Option<SettingsForm>,
    updates: updates::UpdateControl,
    /// `None` if the system has no tray: closing the window then quits.
    tray: Option<tray::Tray>,
    /// The mode ticked in the tray.
    tray_mode: domain::mode::DictationMode,
    /// « Quitter » was chosen: the app really closes.
    quitting: bool,
    /// Whether the dashboard window is open.
    main_open: bool,
    /// Another launch asked to show the dashboard.
    surface: crossbeam_channel::Receiver<()>,
    update_news: crossbeam_channel::Receiver<presentation::update_news::UpdateNews>,
    /// What the current dictation typed, for the floating bubble.
    bubble: presentation::bubble::Bubble,
    /// The last dictations, for the main window.
    recent: presentation::recent::Recent,
}

impl DictatingUnicorns {
    fn new(
        cc: &eframe::CreationContext<'_>,
        listener: Option<infrastructure::single_instance::Listener>,
    ) -> Self {
        let palettes = unicorns_ui::Palettes::family();
        unicorns_ui::install(&cc.egui_ctx, &palettes, egui::ThemePreference::System);
        let (settings, notice) = load_settings();
        cc.egui_ctx.set_zoom_factor(zoom(&settings));
        let mut status = Status {
            model: ModelStatus::Loading,
            session: SessionState::Idle,
            hotkey: hotkey_label(&settings.dictation_hotkey, cfg!(target_os = "macos")),
            trigger: settings.trigger,
            mode: settings.default_mode,
            // Shown once registered: another app may hold it.
            switch_hotkey: None,
            notice,
            update: None,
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
            dictation::start(settings.clone(), hotkeys.events(), move || {
                ctx.request_repaint();
            })
            .map_err(|e| status.notice = Some(format!("la dictée n'a pas démarré : {e}")))
            .ok()
        });
        let repaint = cc.egui_ctx.clone();
        let (updates, update_news) =
            updates::start(settings.update_policy, move || repaint.request_repaint());
        let wake = cc.egui_ctx.clone();
        let tray = tray::Tray::new(icon_data(), settings.default_mode, move || {
            wake.request_repaint();
        })
        .map_err(|e| log::warn!("icône de la barre système : {e}"))
        .ok();
        let tray_mode = settings.default_mode;
        let (surface_tx, surface) = crossbeam_channel::unbounded();
        if let Some(listener) = listener {
            let wake = cc.egui_ctx.clone();
            let served = listener.serve(move || {
                let _ = surface_tx.send(());
                wake.request_repaint();
            });
            if let Err(e) = served {
                log::warn!("instance unique : {e}");
            }
        }
        Self {
            icon: icon_texture(&cc.egui_ctx),
            tray,
            tray_mode,
            quitting: false,
            main_open: true,
            surface,
            hotkeys,
            channels,
            status,
            settings,
            settings_form: None,
            updates,
            update_news,
            bubble: presentation::bubble::Bubble::new(),
            recent: presentation::recent::Recent::new(),
        }
    }

    /// What the tray asked, and another launch.
    fn tray(&mut self, ctx: &egui::Context) {
        if self.surface.try_iter().count() > 0 {
            self.open_main(ctx);
        }
        let actions = self
            .tray
            .as_ref()
            .map(tray::Tray::actions)
            .unwrap_or_default();
        for action in actions {
            match action {
                tray::TrayAction::Open => self.open_main(ctx),
                tray::TrayAction::Mode(mode) => self.ask(Request::SwitchMode(mode)),
                tray::TrayAction::Settings => self.handle(ctx, UiIntent::OpenSettings),
                tray::TrayAction::Quit => self.quit(ctx),
            }
        }
        if let Some(tray) = &self.tray {
            if self.status.mode != self.tray_mode {
                self.tray_mode = self.status.mode;
                tray.show_mode(self.tray_mode);
            }
        }
    }

    /// Opens the dashboard, or brings it forward.
    fn open_main(&mut self, ctx: &egui::Context) {
        self.main_open = true;
        ctx.send_viewport_cmd_to(main_id(), egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd_to(main_id(), egui::ViewportCommand::Focus);
    }

    /// Closes the host window, which ends the app.
    fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
    }

    /// The dashboard, in a window of its own; also whether its close
    /// button was pressed.
    fn show_main(
        &self,
        ctx: &egui::Context,
        dashboard: &presentation::main_window::Dashboard<'_>,
    ) -> (Option<UiIntent>, bool) {
        if !self.main_open {
            return (None, false);
        }
        let mut intent = None;
        let mut closed = false;
        ctx.show_viewport_immediate(main_id(), main_viewport(), |ctx, _| {
            intent = presentation::main_window::show(ctx, self.icon.as_ref(), dashboard);
            closed = ctx.input(|i| i.viewport().close_requested());
        });
        (intent, closed)
    }

    /// The dashboard's close button: the app stays in the tray, the
    /// hotkeys still on; without a tray, or with an update waiting for
    /// the app to quit, it quits.
    fn close_main(&mut self, ctx: &egui::Context) {
        if self.tray.is_some() && !self.updates.pending.is_waiting() {
            self.main_open = false;
        } else {
            self.quit(ctx);
        }
    }

    /// Carries out what a window asked.
    fn handle(&mut self, ctx: &egui::Context, intent: UiIntent) {
        match intent {
            UiIntent::SwitchMode(mode) => self.ask(Request::SwitchMode(mode)),
            UiIntent::OpenSettings => {
                let plugged = CpalMicrophones.names().unwrap_or_else(|e| {
                    log::warn!("micros : {e}");
                    Vec::new()
                });
                self.settings_form = Some(SettingsForm::new(self.settings.clone(), &plugged));
            }
            UiIntent::CloseSettings => self.settings_form = None,
            UiIntent::SaveSettings(settings) => self.save(ctx, settings),
            UiIntent::ReadAloud(text) => self.ask(Request::ReadAloud(text)),
        }
    }

    fn ask(&self, request: Request) {
        if let Some(channels) = &self.channels {
            let _ = channels.requests.send(request);
        }
    }

    /// Saves `settings` (hotkeys first), then applies them everywhere.
    fn save(&mut self, ctx: &egui::Context, settings: Settings) {
        let outcome = match (TomlSettings::in_config_dir(), self.hotkeys.as_mut()) {
            (Some(store), Some(hotkeys)) => UpdateSettings {
                repository: &store,
                hotkeys,
            }
            .execute(&settings)
            .map_err(|e| e.to_string()),
            _ => Err("réglages indisponibles : dossier de configuration introuvable".into()),
        };
        let message = match outcome {
            Ok(saved) => {
                let macos = cfg!(target_os = "macos");
                self.status.hotkey = hotkey_label(&settings.dictation_hotkey, macos);
                self.status.trigger = settings.trigger;
                self.status.switch_hotkey = match saved.mode_key {
                    Ok(()) => settings.switch_mode_hotkey.map(|k| hotkey_label(&k, macos)),
                    Err(_) => None,
                };
                // Saved anyway: these two keys are not needed to dictate.
                let refused: Vec<String> = [
                    ("changer de mode", &saved.mode_key),
                    ("lire la sélection", &saved.read_key),
                ]
                .into_iter()
                .filter_map(|(what, result)| {
                    result.as_ref().err().map(|e| format!("pour {what}, {e}"))
                })
                .collect();
                ctx.set_zoom_factor(zoom(&settings));
                self.updates.set_policy(settings.update_policy);
                self.ask(Request::ApplySettings(settings.clone()));
                self.settings = settings.clone();
                if let Some(form) = &mut self.settings_form {
                    form.saved_as(settings);
                }
                if refused.is_empty() {
                    "Enregistré.".to_string()
                } else {
                    format!("Enregistré, mais {}.", refused.join(" ; "))
                }
            }
            Err(e) => format!("Pas enregistré : {e}"),
        };
        if let Some(form) = &mut self.settings_form {
            form.message = Some(message);
        }
    }

    /// The floating bubble, while dictating and a moment after.
    fn show_bubble(&self, ctx: &egui::Context, level: f32) {
        let now = std::time::Instant::now();
        let Some(view) = self.bubble.view(self.status.session, now) else {
            return;
        };
        let mode = presentation::status::mode_label(self.status.mode);
        let chip = match &self.status.switch_hotkey {
            Some(key) => format!("{mode} · {key}"),
            None => mode.to_string(),
        };
        presentation::bubble::show(ctx, &view, &chip, level);
        // Wake up when its moment is over, to hide it.
        if let Some(until) = self.bubble.linger_until() {
            ctx.request_repaint_after(until.saturating_duration_since(now));
        }
    }

    /// Takes in what the threads said since the last frame.
    fn listen(&mut self) {
        for news in self.update_news.try_iter() {
            self.status.update = Some(news);
        }
        self.updates.idle.store(
            domain::update::may_install(self.status.session),
            std::sync::atomic::Ordering::Relaxed,
        );
        let Some(channels) = &self.channels else {
            return;
        };
        for model in channels.model.try_iter() {
            self.status.model = model;
        }
        let now = std::time::Instant::now();
        for event in channels.service.try_iter() {
            match event {
                ServiceEvent::State(state) => {
                    if state == SessionState::Listening {
                        self.status.notice = None;
                        self.recent.started(self.status.mode, now);
                    }
                    log::debug!("session : {state:?}");
                    self.status.session = state;
                    self.bubble.state_changed(state, now);
                }
                ServiceEvent::Typed(actions) => {
                    self.bubble.typed(&actions, now);
                    self.recent.typed(&actions);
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
    // Reading aloud is optional too: taken elsewhere, it is only logged.
    if let Some(hotkey) = settings.read_selection_hotkey {
        if let Err(e) = hotkeys.register(&HotkeyBinding {
            action: HotkeyAction::ReadSelection,
            hotkey,
        }) {
            log::warn!("touche de lecture : {e}");
        }
    }
    Ok((hotkeys, switch))
}

impl eframe::App for DictatingUnicorns {
    /// A staged .msi installs once the app is gone.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.updates.pending.run_on_quit();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.listen();
        self.tray(ctx);
        let level = self
            .channels
            .as_ref()
            .map_or(0.0, |channels| channels.meter.level());
        let read_key = self
            .settings
            .read_selection_hotkey
            .map(|key| hotkey_label(&key, cfg!(target_os = "macos")));
        let dashboard = presentation::main_window::Dashboard {
            status: &self.status,
            recent: &self.recent,
            now: std::time::Instant::now(),
            level,
            microphone: self
                .settings
                .microphone
                .as_deref()
                .unwrap_or("Micro par défaut du système"),
            read_key: read_key.as_deref(),
            tray: self.tray.is_some(),
        };
        let (intent, closed) = self.show_main(ctx, &dashboard);
        if closed {
            self.close_main(ctx);
        }
        self.show_bubble(ctx, level);
        let from_settings = self
            .settings_form
            .as_mut()
            .and_then(|form| presentation::settings_window::show(ctx, form));
        for intent in [intent, from_settings].into_iter().flatten() {
            self.handle(ctx, intent);
        }
    }
}

/// The windows' zoom for the text size setting.
fn zoom(settings: &Settings) -> f32 {
    f32::from(settings.text_scale) / 100.0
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

/// The dashboard's window.
fn main_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("dashboard")
}

/// The host window: eframe's root, which the app needs alive to get its
/// frames (a hidden one gets none on Windows, so the bubble and the tray
/// would stop). One pixel, transparent, click-through, out of the taskbar:
/// nobody sees it, and the dashboard can really close.
fn host_viewport() -> egui::ViewportBuilder {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(i18n::APP_NAME)
        .with_app_id("dictating-unicorns")
        .with_inner_size([1.0, 1.0])
        .with_position([0.0, 0.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_mouse_passthrough(true)
        .with_taskbar(false)
        .with_resizable(false)
        .with_active(false);
    if let Some(icon) = icon_data() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    viewport
}

/// The dashboard: without the system's frame, the title bar being the
/// app's (unicorns-ui), except on macOS, which keeps its buttons over it.
fn main_viewport() -> egui::ViewportBuilder {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(i18n::APP_NAME)
        // Wayland app id / X11 WM_CLASS, for the desktop's icon and name.
        .with_app_id("dictating-unicorns")
        .with_inner_size([900.0, 600.0])
        .with_min_inner_size([640.0, 460.0]);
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

/// The log goes to a file (the published app has no console; in debug, to
/// the terminal), with what helps understand a crash: version, system,
/// processor, and any panic with its place.
fn start_logging() {
    let mut builder =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"));
    let file = if cfg!(debug_assertions) {
        None
    } else {
        infrastructure::logging::log_path().and_then(|path| {
            infrastructure::logging::open_log(&path)
                .map(|file| (file, path))
                .ok()
        })
    };
    let path = file.as_ref().map(|(_, path)| path.clone());
    if let Some((file, _)) = file {
        builder.target(env_logger::Target::Pipe(Box::new(file)));
    }
    builder.init();
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        log::error!(
            "panic dans le thread {} : {info}",
            thread.name().unwrap_or("sans nom")
        );
        default_hook(info);
    }));
    log::info!(
        "{} {} ({} {}), {} cœurs, processeur : {}",
        i18n::APP_NAME,
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::thread::available_parallelism().map_or(0, |n| n.get()),
        infrastructure::stt::cpu::summary()
    );
    if let Some(path) = path {
        log::info!("journal : {}", path.display());
    }
}

fn main() -> anyhow::Result<()> {
    start_logging();
    use infrastructure::single_instance::{claim, current_user, port_for, Instance};
    let user = current_user();
    let listener = match claim(port_for(&user), &user) {
        Instance::Running => {
            log::info!("déjà lancé : le tableau de bord de l'autre s'affiche");
            return Ok(());
        }
        Instance::First(listener) => listener,
    };

    let options = eframe::NativeOptions {
        viewport: host_viewport(),
        ..Default::default()
    };
    eframe::run_native(
        i18n::APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(DictatingUnicorns::new(cc, listener)))),
    )
    .map_err(|e| anyhow::anyhow!("la fenêtre n'a pas pu s'ouvrir : {e}"))
}
