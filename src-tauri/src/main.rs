#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod call_window;
mod files;
mod groups;
mod link;
mod node;
mod notice;
mod screen;
mod startup;
mod store;
mod update;
mod upstream;

use node::{now, Event, Node, Snapshot};
use std::{
    net::Ipv4Addr,
    path::PathBuf,
    sync::Arc,
};
use store::{Call, FileRec, Message};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WebviewWindow, WindowEvent,
};
use tauri_plugin_dialog::DialogExt;

pub(crate) fn open_window(app: &AppHandle) {
    call_window::grow(app);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit_to("main", "opened", ());
    }
}

/// Benar jika jendela ini yang sedang dipakai. `is_focused` tidak cukup: Windows juga menandai
/// jendela yang dimunculkan pengingat sebagai aktif, padahal pengguna sedang di program lain.
pub(crate) fn in_use(w: &WebviewWindow) -> bool {
    if !w.is_visible().unwrap_or(false) {
        return false;
    }
    // Hanya untuk uji coba otomatis dengan beberapa jendela sekaligus.
    if std::env::var_os("LANMSG_DATA_DIR").and(std::env::var_os("LANMSG_UJI_BERSAMA")).is_some() {
        return w.is_focused().unwrap_or(false);
    }
    let front = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    w.hwnd().is_ok_and(|h| h.0 == front)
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
fn send(app: AppHandle, node: App, peer: &str, text: &str) -> Result<(), String> {
    node.send(peer, text)?;
    notice::replied(&app, peer);
    Ok(())
}

#[tauri::command]
fn create_group(node: App, name: &str, members: Vec<String>) -> Result<String, String> {
    node.create_group(name, &members)
}

#[tauri::command]
fn add_members(node: App, group: &str, members: Vec<String>) -> Result<(), String> {
    node.add_members(group, &members)
}

#[tauri::command]
fn remove_member(node: App, group: &str, member: &str) -> Result<(), String> {
    node.remove_member(group, member)
}

#[tauri::command]
fn leave_group(app: AppHandle, node: App, group: &str) -> Result<(), String> {
    notice::seen(&app, group);
    node.leave_group(group)
}

#[tauri::command]
fn mark_read(app: AppHandle, node: App, peer: &str) -> Result<(), String> {
    if !app.get_webview_window("main").is_some_and(|w| in_use(&w)) {
        return Ok(());
    }
    notice::seen(&app, peer);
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
fn log_call(app: AppHandle, node: App, peer: String, out: bool, result: String, secs: i64, video: bool) -> Result<(), String> {
    if result == "done" {
        notice::replied(&app, &peer);
    }
    node.log_call(&Call { peer, out, result, ts: now() - secs * 1000, secs, video })
}

#[tauri::command]
fn set_notify(node: App, mode: &str) -> Result<(), String> {
    node.set_notify_mode(mode)
}

#[tauri::command]
fn set_remind(node: App, minutes: u64) -> Result<(), String> {
    node.set_remind(minutes)
}

#[tauri::command]
fn files(node: App) -> Result<Vec<FileRec>, String> {
    node.files()
}

/// Mengembalikan pesan kesalahan untuk file yang tidak bisa dikirim.
fn send_all(app: &AppHandle, node: &Node, peer: &str, paths: Vec<PathBuf>) -> Result<(), String> {
    if !paths.is_empty() {
        notice::replied(app, peer);
    }
    let errors: Vec<String> = paths.iter().filter_map(|p| node.send_file(peer, p).err()).collect();
    if errors.is_empty() { Ok(()) } else { Err(errors.join(" ")) }
}

#[tauri::command]
fn send_files(app: AppHandle, node: App, peer: &str, paths: Vec<PathBuf>) -> Result<(), String> {
    send_all(&app, &node, peer, paths)
}

#[tauri::command]
async fn pick_files(window: WebviewWindow, node: App<'_>, peer: String) -> Result<(), String> {
    let picked = window.dialog().file().set_parent(&window).blocking_pick_files().unwrap_or_default();
    send_all(window.app_handle(), &node, &peer, picked.into_iter().filter_map(|p| p.into_path().ok()).collect())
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

fn main() {
    // Untuk uji coba: folder data lain = "PC" lain, sehingga dua jendela bisa saling chat.
    let test_dir = std::env::var_os("LANMSG_DATA_DIR").map(PathBuf::from);

    let mut app = tauri::Builder::default().plugin(tauri_plugin_dialog::init()).plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build());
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
        app.manage(notice::Notices::default());
        app.manage(call_window::CallWindow::default());
        app.manage(screen::Sharing::default());
        let notify = move |e: Event| match e {
            Event::Changed => drop(handle.emit("changed", ())),
            Event::Call(c) => drop(handle.emit("call", c)),
            Event::Progress { peer, uid, me, done } => {
                drop(handle.emit("progress", serde_json::json!({ "peer": peer, "uid": uid, "me": me, "done": done })))
            }
            Event::NewMessage { peer, name, text, remind } => notice::message(&handle, peer, name, text, remind),
        };
        let downloads = app.path().download_dir().unwrap_or_else(|_| dir.clone()).join("LAN Messenger");
        let node = tauri::async_runtime::block_on(Node::start(&dir, Ipv4Addr::UNSPECIFIED, true, downloads, notify))
            .map_err(|e| e as Box<dyn std::error::Error>)?;
        startup::first_run(&node);
        let quiet = startup::quiet(&node);
        app.manage(node);
        notice::start_reminder(app.handle().clone());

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
        // Jendelanya dibuat tersembunyi (visible: false), supaya tidak berkedip saat mulai otomatis.
        if !quiet {
            open_window(app.handle());
        }
        Ok(())
    })
    // Tombol X hanya menyembunyikan, supaya chat dan auto answer tetap bekerja.
    .on_window_event(|w, e| {
        if w.label() != "main" {
            return;
        }
        let app = w.app_handle();
        let small = match e {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if !call_window::in_call(app) {
                    let _ = w.hide();
                }
                true
            }
            WindowEvent::Resized(_) => w.is_minimized().unwrap_or(false),
            _ => false,
        };
        // Selama panggilan, menutup atau mengecilkan jendela berarti bar kecil.
        if small && call_window::in_call(app) {
            let app = app.clone();
            std::thread::spawn(move || call_window::shrink(&app));
        }
    })
    .invoke_handler(tauri::generate_handler![snapshot, messages, send, create_group, add_members, remove_member, leave_group, mark_read, set_name, add_ip, set_main_pc, signal, calls, log_call, call_window::set_in_call, call_window::set_mini, call_window::set_bar,
        screen::screens, screen::screen_thumb, screen::screen_frame,
        set_notify, set_remind, notice::notices, notice::notice_open, notice::notice_close, files, send_files,
        pick_files, pick_folder, accept_file, cancel_file, open_file, startup::startup, startup::set_startup, update::check_update, update::install_update])
    .run(tauri::generate_context!())
    .expect("LAN Messenger gagal dijalankan");
}
