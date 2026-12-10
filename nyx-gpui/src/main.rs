#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../src-tauri/src/bplist.rs"]
mod bplist;
#[path = "../../src-tauri/src/amp_compat.rs"]
mod amp_compat;
#[path = "../../src-tauri/src/am_agent.rs"]
mod am_agent;
#[path = "../../src-tauri/src/am_api.rs"]
mod am_api;
#[path = "../../src-tauri/src/discord_rpc.rs"]
mod discord_rpc;

mod app_view;
mod art_cache;
mod icons;
mod motion;
mod settings;
mod win_audio;

#[cfg(target_os = "windows")]
#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(u_period: u32) -> u32;
    fn timeEndPeriod(u_period: u32) -> u32;
}

use app_view::NyxAppView;
use discord_rpc::DiscordRpcState;
use gpui::*;
use std::path::PathBuf;
use std::sync::Arc;

fn app_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|p| PathBuf::from(p).join("com.bocchi.applemusic.custom"))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn main() {
    // Set Windows multimedia timer granularity to 1ms so high-refresh displays (120/144/240Hz)
    // never snap back to Windows's default 15.6ms (60Hz) sleep quantum inside VSyncProvider.
    #[cfg(target_os = "windows")]
    unsafe {
        timeBeginPeriod(1);
    }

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

    let rpc = Arc::new(DiscordRpcState::spawn());
    let rpc_for_app = rpc.clone();

    Application::new()
        .with_assets(icons::NyxAssets)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1280.0), px(840.0)), cx);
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
            let rpc_for_view = rpc_for_app.clone();
            let _ = cx.open_window(options, move |window, cx| {
                cx.new(|cx| NyxAppView::new(handle_for_view, rpc_for_view, window, cx))
            });
            cx.activate(true);
        });

    rpc.shutdown();
    am_agent::disconnect();
    drop(tokio_rt);

    #[cfg(target_os = "windows")]
    unsafe {
        timeEndPeriod(1);
    }
}
