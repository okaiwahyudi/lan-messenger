#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bahasa;
mod call_window;
mod changes;
mod files;
mod groups;
mod link;
mod live;
mod media;
mod node;
mod notice;
mod own;
mod phone;
mod preview;
mod rooms;
mod screen;
mod site;
mod startup;
mod store;
mod stun;
mod update;
mod upstream;

use bahasa::t;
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
        if !w.is_visible().unwrap_or(true) {
            let _ = call_window::fit(&w);
        }
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit_to("main", "opened", ());
    }
}

/// Benar jika jendela ini yang sedang dipakai. `is_focused` tidak cukup: Windows juga menandai
/// jendela yang dimunculkan pengingat sebagai aktif, padahal pengguna sedang di program lain.
pub(crate) fn in_use(w: &WebviewWindow) -> bool {
    // Jendela yang mengecil di taskbar kadang masih tercatat aktif.
    if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false) {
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
fn messages(node: App, peer: &str, upto: Option<&str>) -> Result<Vec<Message>, String> {
    node.messages_upto(peer, upto)
}

#[tauri::command]
fn send(app: AppHandle, node: App, peer: &str, text: &str, re: Option<&str>, song: Option<&str>, urgent: Option<bool>, card: Option<bool>) -> Result<(), String> {
    let quote = match song {
        Some(s) => node.song_quote(peer, s),
        None => re.and_then(|uid| node.quote(peer, uid)),
    };
    let uid = node.say(peer, text, quote, urgent.unwrap_or_default())?;
    if card != Some(false) {
        node.add_card(vec![(peer.into(), uid)], text);
    }
    notice::replied(&app, peer);
    Ok(())
}

/// Kartu untuk link yang sedang ditulis, sebelum pesannya dikirim.
#[tauri::command]
async fn link_card(node: App<'_>, text: String) -> Result<Option<site::Card>, String> {
    Ok(node.card_for(&text).await)
}

#[tauri::command]
fn open_link(url: &str) -> Result<(), String> {
    let url = site::full(url).ok_or("Link ini tidak bisa dibuka.")?;
    // Bukan `app.opener()`: tanpa mendaftarkan pluginnya, itu mematikan aplikasi.
    tauri_plugin_opener::open_url(url.as_str(), None::<&str>).map_err(|e| format!("Link tidak bisa dibuka: {e}"))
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
fn edit_message(node: App, chat: &str, uid: &str, text: &str) -> Result<(), String> {
    node.edit_message(chat, uid, text)
}

#[tauri::command]
fn react(node: App, chat: &str, uid: &str, emoji: &str) -> Result<(), String> {
    node.react(chat, uid, emoji)
}

#[tauri::command]
fn delete_message(node: App, chat: &str, uid: &str, all: bool) -> Result<(), String> {
    node.delete_message(chat, uid, all)
}

#[tauri::command]
fn delete_chat(app: AppHandle, node: App, chat: &str) -> Result<(), String> {
    notice::replied(&app, chat);
    node.delete_chat(chat)
}

#[tauri::command]
async fn forward(app: AppHandle, node: App<'_>, chat: String, uid: String, to: Vec<String>) -> Result<(), String> {
    to.iter().for_each(|id| notice::replied(&app, id));
    node.forward(&chat, &uid, &to, None)
}

#[tauri::command]
async fn search_messages(node: App<'_>, q: String) -> Result<Vec<store::Found>, String> {
    node.search_messages(&q)
}

#[tauri::command]
fn announce(node: App, to: Vec<String>, text: &str, urgent: bool) -> Result<(), String> {
    node.broadcast(&to, text, urgent)
}

#[tauri::command]
fn group_readers(node: App, group: &str, uid: &str) -> Result<Vec<(String, String)>, String> {
    node.group_readers(group, uid)
}

#[tauri::command]
fn announces(node: App) -> Result<Vec<store::Announce>, String> {
    node.announces()
}

#[tauri::command]
fn rename_group(node: App, group: &str, name: &str) -> Result<(), String> {
    node.rename_group(group, name)
}

#[tauri::command]
fn mute_group(app: AppHandle, node: App, group: &str, on: bool) -> Result<(), String> {
    if on {
        notice::seen(&app, group);
    }
    node.mute_group(group, on)
}

#[tauri::command]
fn set_group_photo(node: App, group: &str, data: Vec<u8>) -> Result<(), String> {
    node.set_group_photo(group, &data)
}

#[tauri::command]
fn photo_ready(node: App, from: &str, hash: &str, ask: bool) -> bool {
    node.photo_ready(from, hash, ask)
}

#[tauri::command]
async fn save_photo(node: App<'_>, hash: String, name: String) -> Result<(), String> {
    let path = node.save_photo(&hash, &name)?;
    let _ = tauri_plugin_opener::reveal_item_in_dir(path);
    Ok(())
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
fn room_signal(node: App, group: &str, to: Option<&str>, kind: &str, data: &str) -> Result<usize, String> {
    node.room_signal(group, to, kind, data)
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

fn tray_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "open", t("Buka LAN Messenger"), true, None::<&str>)?,
            &MenuItem::with_id(app, "quit", t("Keluar"), true, None::<&str>)?,
        ],
    )
}

#[tauri::command]
fn language(node: App) -> &'static str {
    bahasa::pick(&node.language())
}

#[tauri::command]
fn set_language(app: AppHandle, node: App, to: &str) -> Result<(), String> {
    node.set_language(to)?;
    bahasa::apply(bahasa::pick(to));
    if let Some(tray) = app.tray_by_id("tray") {
        tray.set_menu(Some(tray_menu(&app).map_err(|e| e.to_string())?)).map_err(|e| e.to_string())?;
    }
    // Kotak notifikasi yang sedang tampil ikut berganti.
    let _ = app.emit_to("notice", "notice", false);
    Ok(())
}

#[tauri::command]
fn set_notify(node: App, mode: &str) -> Result<(), String> {
    node.set_notify_mode(mode)
}

#[tauri::command]
fn typing(node: App, chat: &str, on: bool) {
    node.typing(chat, on);
}

#[tauri::command]
fn set_share_song(node: App, mode: &str) -> Result<(), String> {
    node.set_share_song(mode)
}

#[tauri::command]
fn set_auto_media(node: App, on: bool) -> Result<(), String> {
    node.set_auto_media(on)
}

#[tauri::command]
fn set_auto_update(node: App, on: bool) -> Result<(), String> {
    node.set_auto_update(on)
}

#[tauri::command]
fn set_search(node: App, on: bool) -> Result<(), String> {
    node.set_search(on)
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
/// `re` hanya berlaku untuk file pertama di grup.
#[tauri::command]
async fn send_files(app: AppHandle, node: App<'_>, peer: String, paths: Vec<PathBuf>, re: Option<String>) -> Result<(), String> {
    if !paths.is_empty() {
        notice::replied(&app, &peer);
    }
    let send = |(i, p): (usize, &PathBuf)| {
        node.send_path(&peer, p, re.as_deref().filter(|_| i == 0)).err()
    };
    let errors: Vec<String> = paths.iter().enumerate().filter_map(send).collect();
    if errors.is_empty() { Ok(()) } else { Err(errors.join(" ")) }
}

#[tauri::command]
async fn pick_files(window: WebviewWindow) -> Vec<preview::Draft> {
    let picked = window.dialog().file().set_parent(&window).blocking_pick_files().unwrap_or_default();
    preview::drafts(window.app_handle(), picked.into_iter().filter_map(|p| p.into_path().ok()).collect())
}

#[tauri::command]
async fn pick_folder(window: WebviewWindow, node: App<'_>) -> Result<(), String> {
    match window.dialog().file().set_parent(&window).blocking_pick_folder().and_then(|p| p.into_path().ok()) {
        Some(dir) => node.set_folder(&dir),
        None => Ok(()),
    }
}

#[tauri::command]
fn set_photo(node: App, data: Vec<u8>) -> Result<(), String> {
    node.set_photo(&data)
}

#[tauri::command]
async fn media(node: App<'_>, from: String, hash: String) -> Result<tauri::ipc::Response, String> {
    node.media(&from, &hash).map(tauri::ipc::Response::new)
}

#[tauri::command]
fn gifs(node: App) -> Result<Vec<String>, String> {
    node.gifs()
}

#[tauri::command]
fn keep_gif(node: App, hash: &str) -> Result<(), String> {
    node.keep_gif(hash)
}

#[tauri::command]
fn drop_gif(node: App, hash: &str) -> Result<(), String> {
    node.drop_gif(hash)
}

#[tauri::command]
async fn pick_gifs(window: WebviewWindow, node: App<'_>) -> Result<(), String> {
    let picked = window.dialog().file().set_parent(&window).add_filter("GIF", &["gif"]).blocking_pick_files().unwrap_or_default();
    let errors: Vec<String> = picked.into_iter().filter_map(|p| node.add_gif(&p.into_path().ok()?).err()).collect();
    if errors.is_empty() { Ok(()) } else { Err(errors.join(" ")) }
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
async fn open_file(node: App<'_>, peer: String, uid: String, me: bool, folder: bool) -> Result<(), String> {
    let path = node.file_path(&peer, &uid, me)?;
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
    // Di thread sendiri: membaca video tidak boleh menahan jendela.
    app = app.register_asynchronous_uri_scheme_protocol("lihat", |ctx, req, done| {
        let app = ctx.app_handle().clone();
        std::thread::spawn(move || done.respond(preview::serve(&app, &req)));
    });
    app.setup(move |app| {
        let dir = match test_dir {
            Some(d) => d,
            None => app.path().app_data_dir()?,
        };
        let handle = app.handle().clone();
        app.manage(notice::Notices::default());
        app.manage(call_window::CallWindow::default());
        app.manage(screen::Sharing::default());
        app.manage(preview::Drafts::default());
        let phones = phone::for_app(app.handle());
        app.manage(phones.clone());
        let show = move |e: Event| match e {
            Event::Changed => drop(handle.emit("changed", ())),
            Event::Removed { peer } => notice::removed(&handle, &peer),
            Event::Call(c) => drop(handle.emit("call", c)),
            Event::Room(r) => drop(handle.emit("room", r)),
            Event::Progress { peer, uid, me, done } => {
                drop(handle.emit("progress", serde_json::json!({ "peer": peer, "uid": uid, "me": me, "done": done })))
            }
            Event::Typing { from, chat, on } => {
                drop(handle.emit("typing", serde_json::json!({ "from": from, "chat": chat, "on": on })))
            }
            Event::NewMessage { peer, name, text, urgent, remind, ping } => notice::message(&handle, notice::New { peer, name, text, urgent, ping }, remind),
        };
        let notify = move |e: Event| {
            phones.event(&e);
            show(e);
        };
        let downloads = app.path().download_dir().unwrap_or_else(|_| dir.clone()).join("LAN Messenger");
        let node = tauri::async_runtime::block_on(Node::start(&dir, Ipv4Addr::UNSPECIFIED, true, downloads, notify))
            .map_err(|e| e as Box<dyn std::error::Error>)?;
        node.starter_gifs();
        node.clean_pastes();
        node.clean_uploads();
        live::watch_song(node.clone());
        startup::first_run(&node);
        let how = node.take_reopen();
        let quiet = startup::quiet(how);
        let version = app.package_info().version.to_string();
        let updated = how == update::Reopen::Tray && node.just_updated(&version);
        bahasa::apply(bahasa::pick(&node.language()));
        app.manage(node);
        phone::start(app.handle()).map_err(|e| e as Box<dyn std::error::Error>)?;
        notice::start_reminder(app.handle().clone());
        update::start_auto(app.handle().clone());
        if updated {
            notice::updated(app.handle(), &version);
        }

        let menu = tray_menu(app.handle())?;
        TrayIconBuilder::with_id("tray")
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
                    let _ = app.emit_to("main", "hidden", ());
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
    .invoke_handler(tauri::generate_handler![snapshot, messages, send, link_card, open_link, create_group, add_members, remove_member, leave_group, mark_read, set_name, add_ip, set_main_pc, signal, room_signal, calls, log_call, call_window::set_in_call, call_window::set_mini, call_window::set_look, call_window::set_zoom,
        screen::screens, screen::screen_thumb, screen::screen_frame,
        language, set_language, set_notify, set_remind, set_search, notice::notices, notice::notice_open, notice::notice_close, notice::notice_expire, files, send_files,
        preview::draft_files, set_auto_media, typing, set_share_song,
        edit_message, react, delete_message, delete_chat, forward, search_messages, announce, announces, group_readers, screen::screenshot,
        rename_group, mute_group, set_group_photo, photo_ready, save_photo, preview::save_paste,
        set_photo, media, gifs, keep_gif, drop_gif, pick_gifs,
        pick_files, pick_folder, accept_file, cancel_file, open_file, startup::startup, startup::set_startup, phone::phone_status, phone::phone_folder, phone::phone_drop, update::check_update, update::install_update, update::update_ready, set_auto_update])
    .run(tauri::generate_context!())
    .expect("LAN Messenger gagal dijalankan");
}
