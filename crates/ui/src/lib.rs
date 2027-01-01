pub mod agent_app;
pub mod app;
pub mod capture;
pub mod editor;
pub mod os;
pub mod palette;
pub mod preview;
pub mod tabs;
pub mod theme;
pub mod toast;

pub use agent_app::VideoAgentApp;
pub use app::VideoToolKitApp;

const TOOLKIT_ICON: &[u8] = include_bytes!("../../../assets/icon/video-toolkit-256.png");
const AGENT_ICON: &[u8] = include_bytes!("../../../assets/icon/video-agent-256.png");

/// Decode an embedded PNG into window/Dock icon data.
fn icon(png: &[u8]) -> Option<egui::IconData> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let (width, height) = image.dimensions();
    Some(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

/// Window options shared by both desktop windows.
fn native_options(size: [f32; 2], min_size: [f32; 2], icon_png: &[u8]) -> eframe::NativeOptions {
    let size = capture::Capture::window_size(size);
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(size)
        .with_min_inner_size([min_size[0].min(size[0]), min_size[1].min(size[1])]);
    if let Some(icon) = icon(icon_png) {
        viewport = viewport.with_icon(icon);
    }
    eframe::NativeOptions {
        viewport,
        ..Default::default()
    }
}

/// The Toolkit desktop window, optionally opened with files to convert.
pub fn run_toolkit(
    profiles_dir: Option<&std::path::Path>,
    files: Vec<std::path::PathBuf>,
) -> eframe::Result<()> {
    let profiles_dir = profiles_dir.map(std::path::Path::to_path_buf);
    eframe::run_native(
        "Video Toolkit",
        native_options([1280.0, 860.0], [1100.0, 740.0], TOOLKIT_ICON),
        Box::new(move |cc| {
            theme::configure(&cc.egui_ctx, cc.integration_info.system_theme);
            Box::new(
                VideoToolKitApp::with_profiles_directory(profiles_dir.as_deref()).with_files(files),
            )
        }),
    )
}

/// Shared native host for the CLI subcommand and the double-clickable Agent app.
pub fn run_video_agent(workspace: Option<std::path::PathBuf>) -> eframe::Result<()> {
    eframe::run_native(
        "Video Agent",
        native_options([1240.0, 840.0], [980.0, 700.0], AGENT_ICON),
        Box::new(move |cc| {
            theme::configure(&cc.egui_ctx, cc.integration_info.system_theme);
            Box::new(VideoAgentApp::new(workspace))
        }),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn browser_link_handler_rejects_non_http_schemes() {
        let options = webbrowser::BrowserOptions::new().with_dry_run(true).clone();
        for url in ["about:blank --example-option", "file:///tmp/example"] {
            let error =
                webbrowser::open_browser_with_options(webbrowser::Browser::Default, url, &options)
                    .expect_err("non-HTTP links must be rejected before launching a browser");
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn embedded_app_icons_decode_to_square_rgba() {
        for png in [super::TOOLKIT_ICON, super::AGENT_ICON] {
            let icon = super::icon(png).expect("embedded icon decodes");
            assert_eq!((icon.width, icon.height), (256, 256));
            assert_eq!(icon.rgba.len(), 256 * 256 * 4);
        }
    }
}
