//! dictatingUnicorns' composition root: the one place that knows every crate
//! and picks the concrete adapters. No business logic here.

use presentation::i18n;

/// The suite's unicorn, holding a microphone.
const ICON_PNG: &[u8] = include_bytes!("../../../assets/icon.png");

struct DictatingUnicorns {
    /// The icon at the title bar's left; `None` if it could not be decoded.
    icon: Option<egui::TextureHandle>,
}

impl DictatingUnicorns {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let palettes = unicorns_ui::Palettes::family();
        unicorns_ui::install(&cc.egui_ctx, &palettes, egui::ThemePreference::System);
        Self {
            icon: icon_texture(&cc.egui_ctx),
        }
    }
}

impl eframe::App for DictatingUnicorns {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        presentation::main_window::show(ctx, self.icon.as_ref());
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
