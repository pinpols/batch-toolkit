//! macOS 原生系统顶部菜单栏（仅在 macOS 编译挂载，Windows/Linux 保持无菜单栏极简标题栏）。

#[cfg(target_os = "macos")]
use tauri::menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
#[cfg(target_os = "macos")]
use tauri::Emitter;

#[cfg(target_os = "macos")]
pub fn install_macos_menu(app: &tauri::App) -> tauri::Result<()> {
    let about_item = MenuItemBuilder::with_id("open-tips", "快捷键与常用命令速查").build(app)?;
    let settings_item = MenuItemBuilder::with_id("open-settings", "偏好设置…")
        .accelerator("CmdOrCtrl+,")
        .build(app)?;
    let update_item = MenuItemBuilder::with_id("check-update", "检查更新…").build(app)?;
    let app_submenu = SubmenuBuilder::new(app, "OttoK")
        .item(&about_item)
        .item(&settings_item)
        .item(&update_item)
        .separator()
        .item(&PredefinedMenuItem::hide(app, Some("隐藏 OttoK"))?)
        .item(&PredefinedMenuItem::hide_others(app, Some("隐藏其他"))?)
        .item(&PredefinedMenuItem::show_all(app, Some("全部显示"))?)
        .separator()
        .item(&PredefinedMenuItem::quit(app, Some("退出 OttoK"))?)
        .build()?;

    let open_file_item = MenuItemBuilder::with_id("open-file", "打开文件…")
        .accelerator("CmdOrCtrl+O")
        .build(app)?;
    let open_logs_item = MenuItemBuilder::with_id("open-logs", "打开本地日志目录").build(app)?;
    let file_submenu = SubmenuBuilder::new(app, "文件")
        .item(&open_file_item)
        .item(&open_logs_item)
        .separator()
        .item(&PredefinedMenuItem::close_window(app, Some("关闭窗口"))?)
        .build()?;

    let edit_submenu = SubmenuBuilder::new(app, "编辑")
        .item(&PredefinedMenuItem::undo(app, Some("撤销"))?)
        .item(&PredefinedMenuItem::redo(app, Some("重做"))?)
        .separator()
        .item(&PredefinedMenuItem::cut(app, Some("剪切"))?)
        .item(&PredefinedMenuItem::copy(app, Some("复制"))?)
        .item(&PredefinedMenuItem::paste(app, Some("粘贴"))?)
        .item(&PredefinedMenuItem::select_all(app, Some("全选"))?)
        .build()?;

    let palette_item = MenuItemBuilder::with_id("command-palette", "命令面板…")
        .accelerator("CmdOrCtrl+K")
        .build(app)?;
    let sidebar_item = MenuItemBuilder::with_id("toggle-sidebar", "收起 / 展开侧栏")
        .accelerator("CmdOrCtrl+B")
        .build(app)?;
    let theme_item = MenuItemBuilder::with_id("toggle-theme", "切换明亮 / 暗黑主题")
        .accelerator("CmdOrCtrl+Shift+D")
        .build(app)?;
    let view_submenu = SubmenuBuilder::new(app, "视图")
        .item(&palette_item)
        .item(&sidebar_item)
        .item(&theme_item)
        .separator()
        .item(&PredefinedMenuItem::minimize(app, Some("最小化"))?)
        .item(&PredefinedMenuItem::maximize(app, Some("缩放"))?)
        .build()?;

    let menu = MenuBuilder::new(app)
        .item(&app_submenu)
        .item(&file_submenu)
        .item(&edit_submenu)
        .item(&view_submenu)
        .build()?;

    app.set_menu(menu)?;
    app.on_menu_event(|handle, event| {
        let id = event.id().as_ref();
        if matches!(
            id,
            "open-tips"
                | "open-settings"
                | "check-update"
                | "open-file"
                | "open-logs"
                | "command-palette"
                | "toggle-sidebar"
                | "toggle-theme"
        ) {
            let _ = handle.emit("ottok://menu-action", id);
        }
    });
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn install_macos_menu(_app: &tauri::App) -> tauri::Result<()> {
    Ok(())
}
