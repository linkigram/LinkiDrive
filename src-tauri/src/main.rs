#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use linkidrive_core::Drive;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{TrayIconBuilder, TrayIconEvent},
    DragDropEvent, Emitter, Manager, WindowEvent,
};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
fn smoke() -> bool {
    std::env::args().any(|a| a == "--check-startup")
}
#[derive(Default)]
struct Dropped(Mutex<Vec<std::path::PathBuf>>);
#[tauri::command]
async fn request(
    app: tauri::AppHandle,
    state: tauri::State<'_, Drive>,
    op: String,
    mut args: Value,
) -> Result<Value, String> {
    match op.as_str() {
        "mounted" => {
            if smoke() {
                eprintln!("LinkiDrive: mounted");
            }
            if !smoke() {
                show(&app)
            }
            return Ok(Value::Null);
        }
        "failed" => {
            if smoke() {
                app.exit(3)
            } else {
                show(&app)
            }
            return Ok(Value::Null);
        }
        "rendered" => {
            if smoke() {
                eprintln!("LinkiDrive: rendered");
                let _ = tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    state.run("close", Value::Null),
                )
                .await;
                app.exit(match args["stage"].as_str() {
                    Some("phone" | "ready" | "create" | "restore") => 0,
                    Some("unconfigured") => 10,
                    _ => 4,
                })
            }
            return Ok(Value::Null);
        }
        "restart" => app.restart(),
        "upload" => {
            if args["drop"] == true {
                args["paths"] = json!(std::mem::take(
                    &mut *app.state::<Dropped>().0.lock().unwrap()
                ));
            } else {
                let dialog = app.dialog().file();
                let paths = tokio::task::spawn_blocking(move || dialog.blocking_pick_files())
                    .await
                    .map_err(|_| "DIALOG")?;
                let Some(paths) = paths else {
                    return Ok(Value::Null);
                };
                args["paths"] = json!(paths
                    .into_iter()
                    .filter_map(|p| p.into_path().ok())
                    .collect::<Vec<_>>())
            }
        }
        "download" => {
            let dialog = app.dialog().file();
            let dir = tokio::task::spawn_blocking(move || dialog.blocking_pick_folder())
                .await
                .map_err(|_| "DIALOG")?;
            let Some(dir) = dir else {
                return Ok(Value::Null);
            };
            args["dir"] = json!(dir.into_path().map_err(|_| "PATH")?)
        }
        "close" => return Err("INPUT".into()),
        _ => (),
    }
    state.run(&op, args).await.map_err(|e| e.to_string())
}
fn show(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .manage(Dropped::default())
        .setup(|app| {
            let lib = app
                .path()
                .resource_dir()?
                .join("native")
                .join(if cfg!(windows) {
                    "tdjson.dll"
                } else {
                    "libtdjson.so"
                });
            let dir = app.path().app_local_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let handle = app.handle().clone();
            let drive = tauri::async_runtime::block_on(async {
                Drive::new(
                    lib,
                    dir,
                    Arc::new(move |name, data| {
                        if name == "completed"
                            && handle
                                .get_webview_window("main")
                                .is_some_and(|w| !w.is_focused().unwrap_or(false))
                        {
                            let _ = handle
                                .notification()
                                .builder()
                                .title("LinkiDrive")
                                .body("Передача завершена / Transfer complete")
                                .show();
                        }
                        let _ = handle.emit(name, data);
                    }),
                )
            })?;
            app.manage(drive);
            if smoke() {
                let app = app.handle().clone();
                #[cfg(target_os = "linux")]
                show(&app);
                eprintln!("LinkiDrive: native ready");
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                    app.exit(2);
                });
                return Ok(());
            }
            let open = MenuItem::with_id(app, "open", "LinkiDrive", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Выход / Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quit])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| {
                    if event.id.as_ref() == "quit" {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = tokio::time::timeout(
                                std::time::Duration::from_secs(5),
                                app.state::<Drive>().run("close", Value::Null),
                            )
                            .await;
                            app.exit(0);
                        });
                    } else {
                        show(app)
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(event, TrayIconEvent::Click { .. }) {
                        show(tray.app_handle())
                    }
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|w, e| match e {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = w.hide();
            }
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                *w.state::<Dropped>().0.lock().unwrap() = paths.clone();
                let _ = w.emit("dropped", ());
            }
            WindowEvent::DragDrop(DragDropEvent::Enter { .. }) => {
                let _ = w.emit("dragging", true);
            }
            WindowEvent::DragDrop(DragDropEvent::Leave) => {
                let _ = w.emit("dragging", false);
            }
            _ => (),
        })
        .invoke_handler(tauri::generate_handler![request])
        .run(tauri::generate_context!())
        .expect("LinkiDrive startup failed");
}
