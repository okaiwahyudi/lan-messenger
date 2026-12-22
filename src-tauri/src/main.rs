#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod files;
mod link;
mod node;
mod store;
mod toast;
mod update;

use node::{now, Event, Node, Snapshot};
use std::{
    net::Ipv4Addr,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use store::{Call, FileRec, Message};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, UserAttentionType, WebviewWindow, WindowEvent,
};
use tauri_plugin_dialog::DialogExt;

/// Benar selama ada panggilan, supaya jendelanya tidak bisa tersembunyi.
pub(crate) struct InCall(AtomicBool);

pub(crate) fn open_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

type App<'a> = State<'a, Arc<Node>>;

#[tauri::command]
fn snapshot(node: App) -> Result<Snapshot, String> {
    node.snapshot()
}

#[tauri::command]
fn messages(node: App, peer: &str) -> Result<Vec<Message>, String> {
    node.messages(peer)
}

#[tauri::command]
fn send(node: App, peer: &str, text: &str) -> Result<(), String> {
    node.send(peer, text)
}

#[tauri::command]
fn mark_read(node: App, peer: &str) -> Result<(), String> {
    node.mark_read(peer)
}

#[tauri::command]
fn set_name(node: App, name: &str) -> Result<(), String> {
    node.set_name(name)
}

#[tauri::command]
async fn add_ip(node: App<'_>, ip: String) -> Result<(), String> {
    node.add_ip(&ip).await
}

#[tauri::command]
fn set_main_pc(node: App, id: &str) -> Result<(), String> {
    node.set_main_pc(id)
}

#[tauri::command]
fn signal(node: App, peer: &str, call: String, kind: String, data: String) -> Result<(), String> {
    node.signal(peer, call, kind, data)
}

#[tauri::command]
fn calls(node: App) -> Result<Vec<Call>, String> {
    node.calls()
}

#[tauri::command]
fn log_call(node: App, peer: String, out: bool, result: String, secs: i64, video: bool) -> Result<(), String> {
    node.log_call(&Call { peer, out, result, ts: now() - secs * 1000, secs, video })
}

#[tauri::command]
fn set_notify(node: App, mode: &str) -> Result<(), String> {
    node.set_notify_mode(mode)
}

#[tauri::command]
fn files(node: App) -> Result<Vec<FileRec>, String> {
    node.files()
}

/// Mengembalikan pesan kesalahan untuk file yang tidak bisa dikirim.
fn send_all(node: &Node, peer: &str, paths: Vec<PathBuf>) -> Result<(), String> {
    let errors: Vec<String> = paths.iter().filter_map(|p| node.send_file(peer, p).err()).collect();
    if errors.is_empty() { Ok(()) } else { Err(errors.join(" ")) }
}

#[tauri::command]
fn send_files(node: App, peer: &str, paths: Vec<PathBuf>) -> Result<(), String> {
    send_all(&node, peer, paths)
}

#[tauri::command]
async fn pick_files(window: WebviewWindow, node: App<'_>, peer: String) -> Result<(), String> {
    let picked = window.dialog().file().set_parent(&window).blocking_pick_files().unwrap_or_default();
    send_all(&node, &peer, picked.into_iter().filter_map(|p| p.into_path().ok()).collect())
}

#[tauri::command]
async fn pick_folder(window: WebviewWindow, node: App<'_>) -> Result<(), String> {
    match window.dialog().file().set_parent(&window).blocking_pick_folder().and_then(|p| p.into_path().ok()) {
        Some(dir) => node.set_folder(&dir),
        None => Ok(()),
    }
}

#[tauri::command]
fn accept_file(node: App, peer: &str, uid: &str) -> Result<(), String> {
    node.accept_file(peer, uid)
}

#[tauri::command]
fn cancel_file(node: App, peer: &str, uid: &str, me: bool) -> Result<(), String> {
    node.cancel_file(peer, uid, me)
}

#[tauri::command]
async fn open_file(node: App<'_>, peer: String, uid: String, folder: bool) -> Result<(), String> {
    let path = node.received_path(&peer, &uid)?;
    let done = if folder {
        tauri_plugin_opener::reveal_item_in_dir(path)
    } else {
        tauri_plugin_opener::open_path(path, None::<&str>)
    };
    done.map_err(|_| "File tidak bisa dibuka.".into())
}

/// Jendela tetap di depan selama panggilan masuk atau berlangsung.
#[tauri::command]
fn in_call(app: AppHandle, state: State<InCall>, on: bool) {
    state.0.store(on, Ordering::Relaxed);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_always_on_top(on);
        if on {
            let _ = w.unminimize();
            let _ = w.show();
        }
    }
}

fn main() {
    // Untuk uji coba: folder data lain = "PC" lain, sehingga dua jendela bisa saling chat.
    let test_dir = std::env::var_os("LANMSG_DATA_DIR").map(PathBuf::from);

    let mut app = tauri::Builder::default().plugin(tauri_plugin_dialog::init()).plugin(tauri_plugin_updater::Builder::new().build());
    if test_dir.is_none() {
        app = app.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            open_window(app);
        }));
    }
    app.setup(move |app| {
        let dir = match test_dir {
            Some(d) => d,
            None => app.path().app_data_dir()?,
        };
        let handle = app.handle().clone();
        let _ = std::fs::create_dir_all(&dir).and_then(|_| toast::register(&dir));
        let pending: &'static toast::Pending = Box::leak(Box::default());
        let notify = move |e: Event| match e {
            Event::Changed => drop(handle.emit("changed", ())),
            Event::Call(c) => drop(handle.emit("call", c)),
            Event::Progress { peer, uid, me, done } => {
                drop(handle.emit("progress", serde_json::json!({ "peer": peer, "uid": uid, "me": me, "done": done })))
            }
            Event::NewMessage { peer, name, text } => {
                let Some(w) = handle.get_webview_window("main") else { return };
                if w.is_focused().unwrap_or(false) {
                    return;
                }
                let _ = w.request_user_attention(Some(UserAttentionType::Informational));
                let mode = handle.try_state::<Arc<Node>>().map_or("full".into(), |n| n.notify_mode());
                if mode != "off" {
                    pending.add(handle.clone(), peer, name, text, mode == "full");
                }
            }
        };
        let downloads = app.path().download_dir().unwrap_or_else(|_| dir.clone()).join("LAN Messenger");
        let node = tauri::async_runtime::block_on(Node::start(&dir, Ipv4Addr::UNSPECIFIED, true, downloads, notify))
            .map_err(|e| e as Box<dyn std::error::Error>)?;
        app.manage(node);
        app.manage(InCall(AtomicBool::new(false)));

        let menu = Menu::with_items(
            app,
            &[
                &MenuItem::with_id(app, "open", "Buka LAN Messenger", true, None::<&str>)?,
                &MenuItem::with_id(app, "quit", "Keluar", true, None::<&str>)?,
            ],
        )?;
        TrayIconBuilder::new()
            .icon(app.default_window_icon().ok_or("ikon tidak ada")?.clone())
            .tooltip("LAN Messenger")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, e| match e.id.as_ref() {
                "quit" => app.exit(0),
                _ => open_window(app),
            })
            .on_tray_icon_event(|tray, e| {
                if let TrayIconEvent::Click { button: MouseButton::Left, .. } = e {
                    open_window(tray.app_handle());
                }
            })
            .build(app)?;
        Ok(())
    })
    // Tombol X hanya menyembunyikan, supaya chat dan auto answer tetap bekerja.
    .on_window_event(|w, e| {
        if let WindowEvent::CloseRequested { api, .. } = e {
            api.prevent_close();
            let _ = if w.state::<InCall>().0.load(Ordering::Relaxed) { w.minimize() } else { w.hide() };
        }
    })
    .invoke_handler(tauri::generate_handler![snapshot, messages, send, mark_read, set_name, add_ip, set_main_pc, signal, calls, log_call, in_call, set_notify, files, send_files,
        pick_files, pick_folder, accept_file, cancel_file, open_file, update::check_update, update::install_update])
    .run(tauri::generate_context!())
    .expect("LAN Messenger gagal dijalankan");
}
