#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod drop_target;
use linkidrive_core::Drive;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    DragDropEvent, Emitter, Manager, WindowEvent,
};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
fn smoke() -> bool {
    std::env::args().any(|a| a == "--check-startup" || a == "--check-drive")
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
                if std::env::var_os("CI").is_some()
                    && args["stage"] == "phone"
                    && state.run("proxy", Value::Null).await.ok() != Some(json!(true))
                {
                    app.exit(14);
                    return Ok(Value::Null);
                }
                let _ = tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    state.run("close", Value::Null),
                )
                .await;
                app.exit(match args["stage"].as_str() {
                    Some("ready") => 0,
                    Some("phone" | "create" | "restore")
                        if !std::env::args().any(|a| a == "--check-drive") =>
                    {
                        0
                    }
                    Some("phone") => 11,
                    Some("create") => 12,
                    Some("restore") => 13,
                    Some("unconfigured") => 10,
                    _ => 4,
                })
            }
            return Ok(Value::Null);
        }
        "quit" => {
            quit(&app);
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
        "export_drop" => {
            let target = tokio::task::spawn_blocking(drop_target::under_pointer)
                .await
                .map_err(|_| "DIALOG")?;
            let dir = match target {
                drop_target::Target::Desktop => app.path().desktop_dir().map_err(|_| "PATH")?,
                #[cfg(windows)]
                drop_target::Target::Folder(path) => path,
                #[cfg(windows)]
                drop_target::Target::Choose => {
                    let dialog = app.dialog().file();
                    let Some(path) =
                        tokio::task::spawn_blocking(move || dialog.blocking_pick_folder())
                            .await
                            .map_err(|_| "DIALOG")?
                    else {
                        return Ok(Value::Null);
                    };
                    path.into_path().map_err(|_| "PATH")?
                }
            };
            args["dir"] = json!(dir);
            return state.run("download", args).await.map_err(|e| e.to_string());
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
fn quit(app: &tauri::AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            app.state::<Drive>().run("close", Value::Null),
        )
        .await;
        app.exit(0);
    });
}
fn should_show(button: MouseButton, state: MouseButtonState) -> bool {
    matches!((button, state), (MouseButton::Left, MouseButtonState::Up))
}
#[test]
fn right_click_is_reserved_for_the_menu() {
    assert!(!should_show(MouseButton::Right, MouseButtonState::Down));
    assert!(!should_show(MouseButton::Right, MouseButtonState::Up));
    assert!(!should_show(MouseButton::Left, MouseButtonState::Down));
    assert!(should_show(MouseButton::Left, MouseButtonState::Up));
}
fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app,_,_|show(app)))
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
            let quit_item = MenuItem::with_id(app, "quit", "Выход / Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quit_item])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| {
                    if event.id.as_ref() == "quit" {
                        quit(app);
                    } else {
                        show(app)
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(event, TrayIconEvent::Click { button,button_state,.. } if should_show(button,button_state)) {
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
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, position }) => {
                *w.state::<Dropped>().0.lock().unwrap() = paths.clone();
                let _ = w.emit("dropped", (position.x,position.y));
            }
            WindowEvent::DragDrop(DragDropEvent::Enter { position,.. } | DragDropEvent::Over { position }) => {
                let _ = w.emit("dragging", Some((position.x,position.y)));
            }
            WindowEvent::DragDrop(DragDropEvent::Leave) => {
                let _ = w.emit("dragging", Option::<(f64,f64)>::None);
            }
            _ => (),
        })
        .invoke_handler(tauri::generate_handler![request])
        .run(tauri::generate_context!())
        .expect("LinkiDrive startup failed");
}
