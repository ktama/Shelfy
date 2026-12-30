//! 設定の保存と、その場での反映（doc/SPECIFICATION.md 第 8 節）。

use std::str::FromStr;

use serde::Deserialize;
use tauri::{LogicalSize, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

use shelfy::adapters::windows::FileExistenceChecker;
use shelfy::hotkey::{self, HotkeySpec};
use shelfy::ports::{settings_keys, AppLogger, HotkeyRegistrar, SettingsRepository};
use shelfy::usecases::settings::change_hotkey;
use shelfy::usecases::startup::set_launch_at_sign_in;

use crate::mutations::{read_only_message, SimpleResult};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsInput {
    pub global_hotkey: String,
    pub window_width: f64,
    pub window_height: f64,
    pub start_minimized: bool,
    pub launch_at_sign_in: bool,
    pub recent_items_count: usize,
}

/// Tauri のグローバルショートカット機構への登録
pub struct AppHotkeys<'a>(pub &'a tauri::AppHandle);

fn to_shortcut(spec: &HotkeySpec) -> Result<Shortcut, String> {
    Shortcut::from_str(&spec.to_string_normalized()).map_err(|e| e.to_string())
}

impl HotkeyRegistrar for AppHotkeys<'_> {
    fn is_registered(&self, spec: &HotkeySpec) -> bool {
        to_shortcut(spec).is_ok_and(|s| self.0.global_shortcut().is_registered(s))
    }

    fn register(&self, spec: &HotkeySpec) -> Result<(), String> {
        let shortcut = to_shortcut(spec)?;
        self.0
            .global_shortcut()
            .register(shortcut)
            .map_err(|e| e.to_string())
    }

    fn unregister(&self, spec: &HotkeySpec) {
        if let Ok(shortcut) = to_shortcut(spec) {
            let _ = self.0.global_shortcut().unregister(shortcut);
        }
    }
}

#[tauri::command]
pub fn save_settings(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    settings: SettingsInput,
) -> SimpleResult {
    if let Some(message) = read_only_message(&state) {
        return SimpleResult::failed(message);
    }

    // ホットキーは、解析できたときだけ差し替える
    let Some(spec) = hotkey::parse(&settings.global_hotkey) else {
        return SimpleResult {
            ok: false,
            message: Some("ホットキーの形が読めません。例: Ctrl+Shift+Space".into()),
        };
    };
    if !spec.has_modifier() {
        return SimpleResult {
            ok: false,
            message: Some("Ctrl、Shift、Alt、Win のいずれかを含めてください。".into()),
        };
    }

    let normalized = spec.to_string_normalized();
    if Shortcut::from_str(&normalized).is_err() {
        return SimpleResult::failed("このキーの組み合わせは登録できません。");
    }

    let current = state.hotkey_spec();
    let mut note: Option<String> = None;
    match change_hotkey(&AppHotkeys(&app), &current, &spec) {
        Ok(()) => {
            state.hotkey_hold.set(spec.clone());
            state.set_hotkey_warning(None);
        }
        Err(e) => {
            state
                .logger
                .warn(&format!("ホットキーを登録できませんでした: {e}"));
            // 登録できない組み合わせを保存すると、次の起動から呼び出せなくなる
            if spec != current {
                return SimpleResult::failed(
                    "ホットキーを登録できませんでした。他のアプリが使っている可能性があります。設定は変えていません。",
                );
            }
            // ホットキーを変えていないなら、ほかの設定の保存までは止めない
            note = Some("設定を保存しました。ホットキーは、いまも登録できていません。".into());
        }
    }

    let store = state.store.as_ref();
    store.set(settings_keys::GLOBAL_HOTKEY, &normalized);
    store.set(
        settings_keys::WINDOW_WIDTH,
        &format!("{:.0}", settings.window_width),
    );
    store.set(
        settings_keys::WINDOW_HEIGHT,
        &format!("{:.0}", settings.window_height),
    );
    store.set(
        settings_keys::START_MINIMIZED,
        if settings.start_minimized {
            "true"
        } else {
            "false"
        },
    );
    store.set(
        settings_keys::RECENT_ITEMS_COUNT,
        &settings.recent_items_count.to_string(),
    );

    // ウィンドウの大きさは、その場で反映する
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_size(LogicalSize::new(
            settings.window_width,
            settings.window_height,
        ));
    }

    state.flush();

    let mut message = note.unwrap_or_else(|| "設定を保存しました。".into());
    if let Err(e) = apply_launch_at_sign_in(&state, settings.launch_at_sign_in) {
        state
            .logger
            .warn(&format!("サインイン時の起動を変更できませんでした: {e}"));
        message.push_str("サインイン時の起動は変更できませんでした。");
    }

    SimpleResult {
        ok: true,
        message: Some(message),
    }
}

fn apply_launch_at_sign_in(state: &AppState, wanted: bool) -> Result<(), String> {
    set_launch_at_sign_in(
        &state.startup,
        &FileExistenceChecker,
        &current_exe()?,
        wanted,
    )
}

/// いま動いている実行ファイルのパス
pub fn current_exe() -> Result<String, String> {
    std::env::current_exe()
        .map(|path| path.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

/// ウィンドウを隠す前に、そのときの大きさを覚えておく。
/// 最大化中と最小化中は、戻したときの大きさが分からないので保存しない。
pub fn remember_window_size(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if window.is_maximized().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
        return;
    }
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Ok(size) = window.inner_size() else {
        return;
    };
    let scale = window.scale_factor().unwrap_or(1.0);
    let logical = size.to_logical::<f64>(scale);
    if logical.width < 1.0 || logical.height < 1.0 {
        return;
    }

    let store = state.store.as_ref();
    store.set(
        settings_keys::WINDOW_WIDTH,
        &format!("{:.0}", logical.width),
    );
    store.set(
        settings_keys::WINDOW_HEIGHT,
        &format!("{:.0}", logical.height),
    );
}
