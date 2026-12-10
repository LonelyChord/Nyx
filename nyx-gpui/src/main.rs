#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../src-tauri/src/bplist.rs"]
mod bplist;
#[path = "../../src-tauri/src/amp_compat.rs"]
mod amp_compat;
#[path = "../../src-tauri/src/am_agent.rs"]
mod am_agent;
#[path = "../../src-tauri/src/am_api.rs"]
mod am_api;

mod app_view;
mod art_cache;

use app_view::NyxAppView;
use gpui::*;
use std::path::PathBuf;

fn app_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|p| PathBuf::from(p).join("com.bocchi.applemusic.custom"))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn main() {
    // Initialize DCOM security BEFORE GPUI/DirectX/COM initializes so MSIX AppContainer
    // `AMPLibraryAgent.exe` can deliver reverse `IPlaybackEventDelegate` callbacks.
    let _ = am_agent::init_process_com_security();
    am_api::init_storage_dir(app_data_dir());

    let tokio_rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(4)
        .thread_name("nyx-gpui-tokio")
        .build()
        .expect("tokio runtime");
    let rt_handle = tokio_rt.handle().clone();

    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1260.0), px(820.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(940.0), px(620.0))),
            titlebar: Some(TitlebarOptions {
                title: Some("Nyx".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_decorations: Some(WindowDecorations::Client),
            ..Default::default()
        };

        let handle_for_view = rt_handle.clone();
        let _ = cx.open_window(options, move |window, cx| {
            let view = cx.new(|cx| NyxAppView::new(handle_for_view, window, cx));
            view
        });
        cx.activate(true);
    });

    am_agent::disconnect();
    drop(tokio_rt);
}
