#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod builtin;
mod config;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use opendm_core::{vcp, Capabilities, Display};
use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_positioner::{Position, WindowExt};

use config::{Action, Binding, Config};

const PANEL: &str = "panel";
const PANEL_WIDTH: f64 = 320.0;
const SLIDERS: [u8; 3] = [vcp::BRIGHTNESS, vcp::CONTRAST, vcp::VOLUME];
const SELECTORS: [u8; 4] = [
    vcp::INPUT_SOURCE,
    vcp::COLOR_PRESET,
    vcp::DELL_PXP_MODE,
    vcp::DELL_PXP_SUB_INPUT,
];
/// How far one press of a brightness/volume shortcut moves the setting.
const STEP: i32 = 10;
/// Largest brightness-sync offset, in percentage points either way.
const MAX_BRIGHTNESS_OFFSET: i32 = 50;
const CORNERS: u8 = vcp::DELL_PIP_CORNERS.len() as u8;

#[derive(Default)]
struct Monitors {
    displays: Vec<Display>,
    /// Reading capabilities takes seconds, and they never change for a
    /// given display, so keep them across re-enumeration.
    caps: HashMap<String, Capabilities>,
}

struct AppState {
    monitors: Mutex<Monitors>,
    config: Mutex<Config>,
    config_path: PathBuf,
    /// Set while the settings screen is capturing a key combination, so
    /// pressing an existing shortcut there doesn't also carry it out.
    recording: AtomicBool,
    /// Clicking the tray icon while the panel is open first blurs (and so
    /// hides) the panel, then delivers the click. Remembering when it hid
    /// lets that click close the panel instead of reopening it.
    hidden_at: Mutex<Option<Instant>>,
    /// Set when the brightness-sync settings change, so the next pass
    /// writes to the displays even if the built-in brightness hasn't moved.
    resync: AtomicBool,
}

#[derive(Serialize)]
struct MonitorView {
    id: String,
    name: String,
    sliders: Vec<SliderView>,
    selectors: Vec<SelectorView>,
    commands: Vec<CommandView>,
    /// Everything on this display a keyboard shortcut can be bound to.
    bindable: Vec<BindableView>,
    /// For displays whose PiP window can be moved: the corner it is
    /// believed to be in (index into `vcp::DELL_PIP_CORNERS`).
    pip_corner: Option<u8>,
    error: Option<String>,
}

#[derive(Serialize)]
struct SliderView {
    code: u8,
    label: &'static str,
    current: u16,
    max: u16,
}

#[derive(Serialize)]
struct SelectorView {
    code: u8,
    label: &'static str,
    current: u8,
    options: Vec<OptionView>,
}

#[derive(Serialize)]
struct OptionView {
    value: u8,
    label: String,
}

#[derive(Serialize)]
struct CommandView {
    code: u8,
    value: u16,
    label: &'static str,
}

#[derive(Serialize)]
struct BindableView {
    /// Heading the settings screen groups this under.
    category: &'static str,
    label: String,
    action: Action,
}

#[derive(Serialize)]
struct SettingsView {
    config: Config,
    launch_at_login: bool,
    /// Whether this computer has a screen of its own to sync brightness to.
    has_builtin_display: bool,
}

fn label(code: u8) -> &'static str {
    match code {
        vcp::BRIGHTNESS => "Brightness",
        vcp::CONTRAST => "Contrast",
        vcp::VOLUME => "Volume",
        vcp::INPUT_SOURCE => "Input",
        vcp::COLOR_PRESET => "Color",
        vcp::DELL_PXP_MODE => "PiP / PbP",
        vcp::DELL_PXP_SUB_INPUT => "PiP input",
        _ => "",
    }
}

fn category(code: u8) -> &'static str {
    match code {
        vcp::INPUT_SOURCE | vcp::DELL_USB_SWITCH => "Inputs & KVM",
        vcp::BRIGHTNESS | vcp::CONTRAST | vcp::VOLUME => "Brightness & sound",
        vcp::COLOR_PRESET => "Color",
        vcp::DELL_PXP_MODE | vcp::DELL_PXP_SUB_INPUT | vcp::DELL_PXP_SWAP => "PiP / PbP",
        _ => "Other",
    }
}

fn applies(code: u8, display: &Display) -> bool {
    vcp::feature_by_code(code).is_none_or(|f| f.applies_to(display.info.manufacturer.as_deref()))
}

fn view(display: &mut Display, cache: &mut HashMap<String, Capabilities>) -> MonitorView {
    let id = display.info.id.clone();
    let mut out = MonitorView {
        id: id.clone(),
        name: display.info.name.clone(),
        sliders: Vec::new(),
        selectors: Vec::new(),
        commands: Vec::new(),
        bindable: Vec::new(),
        pip_corner: None,
        error: None,
    };
    if !cache.contains_key(&id) {
        match display.capabilities() {
            Ok(caps) => {
                cache.insert(id.clone(), caps);
            }
            Err(e) => {
                out.error = Some(format!("Not responding to DDC/CI ({e})"));
                return out;
            }
        }
    }
    let caps = &cache[&id];

    for code in SLIDERS {
        if !caps.supports(code) {
            continue;
        }
        if let Ok(v) = display.get_vcp(code) {
            if v.max > 0 {
                out.sliders.push(SliderView {
                    code,
                    label: label(code),
                    current: v.current,
                    max: v.max,
                });
                for (direction, delta) in [("up", STEP), ("down", -STEP)] {
                    out.bindable.push(BindableView {
                        category: category(code),
                        label: format!("{} {direction}", label(code)),
                        action: Action::Step {
                            display: id.clone(),
                            code,
                            delta,
                        },
                    });
                }
            }
        }
    }
    for code in SELECTORS {
        if !applies(code, display) {
            continue;
        }
        // Vendor codes list values nobody has identified; a button that
        // just says "0x01" helps no one, so only offer the named ones.
        // Displays don't list values for the PiP input; it takes the same
        // ones as the main input.
        let listed = match caps.values(code) {
            [] if code == vcp::DELL_PXP_SUB_INPUT => caps.values(vcp::INPUT_SOURCE),
            values => values,
        };
        let options: Vec<OptionView> = listed
            .iter()
            .filter(|&&value| code < 0xE0 || vcp::value_name(code, value).is_some())
            .map(|&value| OptionView {
                value,
                label: vcp::value_label(code, value),
            })
            .collect();
        if options.len() < 2 {
            continue;
        }
        if let Ok(v) = display.get_vcp(code) {
            if code == vcp::INPUT_SOURCE {
                // One shortcut that flips between two inputs, for each pair.
                for (i, first) in options.iter().enumerate() {
                    for second in &options[i + 1..] {
                        out.bindable.push(BindableView {
                            category: category(code),
                            label: format!("Switch between {} and {}", first.label, second.label),
                            action: Action::Toggle {
                                display: id.clone(),
                                code,
                                a: first.value as u16,
                                b: second.value as u16,
                            },
                        });
                    }
                }
            }
            for option in &options {
                let text = match code {
                    vcp::INPUT_SOURCE => format!("Switch to {}", option.label),
                    _ => format!("{}: {}", label(code), option.label),
                };
                out.bindable.push(BindableView {
                    category: category(code),
                    label: text,
                    action: Action::Set {
                        display: id.clone(),
                        code,
                        value: option.value as u16,
                    },
                });
            }
            out.selectors.push(SelectorView {
                code,
                label: label(code),
                current: v.low(),
                options,
            });
        }
    }
    for command in vcp::COMMANDS {
        let known =
            command.vendor.is_none() || command.vendor == display.info.manufacturer.as_deref();
        if known && command.supported_by(caps) {
            if is_next_corner(command.code, command.value) {
                out.pip_corner = Some(0);
            }
            out.commands.push(CommandView {
                code: command.code,
                value: command.value,
                label: command.title,
            });
            out.bindable.push(BindableView {
                category: category(command.code),
                label: command.title.to_string(),
                action: Action::Set {
                    display: id.clone(),
                    code: command.code,
                    value: command.value,
                },
            });
        }
    }
    if out.sliders.is_empty() && out.selectors.is_empty() {
        out.error = Some("Not responding to DDC/CI".into());
    }
    out
}

fn is_next_corner(code: u8, value: u16) -> bool {
    code == vcp::DELL_PXP_MODE && value == vcp::DELL_PXP_NEXT_CORNER
}

/// Where a toggle between `a` and `b` should go from `current`.
fn toggle_target(current: u8, a: u16, b: u16) -> u16 {
    if u16::from(current) == a {
        b
    } else {
        a
    }
}

fn write(
    display: &mut Display,
    code: u8,
    value: u16,
    usb_follows_input: bool,
) -> Result<(), String> {
    let is_dell = display.info.manufacturer.as_deref() == Some(vcp::DELL);
    if code == vcp::INPUT_SOURCE && usb_follows_input && is_dell {
        // USB first: once the picture has moved to the other computer
        // this one may no longer be able to reach the display.
        display
            .set_vcp(vcp::DELL_USB_SWITCH, vcp::DELL_USB_SWITCH_NEXT)
            .map_err(|e| e.to_string())?;
    }
    display.set_vcp(code, value).map_err(|e| e.to_string())
}

fn apply_once(
    monitors: &mut Monitors,
    action: &Action,
    usb_follows_input: bool,
) -> Result<(), String> {
    let display = monitors
        .displays
        .iter_mut()
        .find(|d| d.info.id == action.display())
        .ok_or("That display isn't connected")?;
    match *action {
        Action::Set { code, value, .. } => write(display, code, value, usb_follows_input),
        Action::Step { code, delta, .. } => {
            let now = display.get_vcp(code).map_err(|e| e.to_string())?;
            let target = (now.current as i32 + delta).clamp(0, now.max as i32) as u16;
            display.set_vcp(code, target).map_err(|e| e.to_string())
        }
        Action::Toggle { code, a, b, .. } => {
            let now = display.get_vcp(code).map_err(|e| e.to_string())?;
            write(
                display,
                code,
                toggle_target(now.low(), a, b),
                usb_follows_input,
            )
        }
    }
}

/// Carry out an action. Display handles go stale when a monitor sleeps or is
/// re-plugged, so on any failure look for displays again and retry once.
fn apply_unrecorded(state: &AppState, action: &Action) -> Result<(), String> {
    let usb_follows_input = state.config.lock().unwrap().usb_follows_input;
    let mut monitors = state.monitors.lock().unwrap();
    if !monitors.displays.is_empty() && apply_once(&mut monitors, action, usb_follows_input).is_ok()
    {
        return Ok(());
    }
    monitors.displays = opendm_core::enumerate().map_err(|e| e.to_string())?;
    apply_once(&mut monitors, action, usb_follows_input)
}

/// [`apply_unrecorded`], plus keeping count of where the PiP window is.
fn apply(state: &AppState, action: &Action) -> Result<(), String> {
    apply_unrecorded(state, action)?;
    if let Action::Set {
        display,
        code,
        value,
    } = action
    {
        if is_next_corner(*code, *value) {
            let mut config = state.config.lock().unwrap();
            let corner = config.pip_corner.entry(display.clone()).or_insert(0);
            *corner = (*corner + 1) % CORNERS;
            let _ = config.save(&state.config_path);
        }
    }
    Ok(())
}

/// Re-scan for displays and read their current settings.
#[tauri::command(async)]
fn monitors(state: State<'_, AppState>) -> Result<Vec<MonitorView>, String> {
    let mut guard = state.monitors.lock().unwrap();
    guard.displays = opendm_core::enumerate().map_err(|e| e.to_string())?;
    let Monitors { displays, caps } = &mut *guard;
    let mut views: Vec<MonitorView> = displays.iter_mut().map(|d| view(d, caps)).collect();
    let config = state.config.lock().unwrap();
    for view in &mut views {
        if let (Some(corner), Some(&known)) =
            (&mut view.pip_corner, config.pip_corner.get(&view.id))
        {
            *corner = known % CORNERS;
        }
    }
    Ok(views)
}

/// Put the PiP window in a corner. The display only understands "next
/// corner", so step round from where the window is believed to be. With
/// `moved: false` nothing is sent: the user is telling us where it is.
#[tauri::command(async)]
fn set_pip_corner(
    state: State<'_, AppState>,
    id: String,
    corner: u8,
    moved: bool,
) -> Result<(), String> {
    let corner = corner % CORNERS;
    let known = |state: &AppState| {
        let config = state.config.lock().unwrap();
        config.pip_corner.get(&id).copied().unwrap_or(0) % CORNERS
    };
    if !moved {
        let mut config = state.config.lock().unwrap();
        config.pip_corner.insert(id, corner);
        return config.save(&state.config_path);
    }
    let mut first = true;
    // Each step is counted as it is sent, so a failure part-way leaves the
    // count matching the display.
    while known(&state) != corner {
        if !first {
            // The display ignores a second move sent too soon after one.
            std::thread::sleep(Duration::from_millis(600));
        }
        first = false;
        apply(
            &state,
            &Action::Set {
                display: id.clone(),
                code: vcp::DELL_PXP_MODE,
                value: vcp::DELL_PXP_NEXT_CORNER,
            },
        )?;
    }
    Ok(())
}

#[tauri::command(async)]
fn set_feature(state: State<'_, AppState>, id: String, code: u8, value: u16) -> Result<(), String> {
    apply(
        &state,
        &Action::Set {
            display: id,
            code,
            value,
        },
    )
}

fn settings_view(app: &AppHandle, state: &AppState) -> SettingsView {
    SettingsView {
        config: state.config.lock().unwrap().clone(),
        launch_at_login: app.autolaunch().is_enabled().unwrap_or(false),
        has_builtin_display: builtin::brightness().is_some(),
    }
}

#[tauri::command]
fn settings(app: AppHandle, state: State<'_, AppState>) -> SettingsView {
    settings_view(&app, &state)
}

fn parse_keys(keys: &str) -> Result<Shortcut, String> {
    keys.parse()
        .map_err(|_| format!("\"{keys}\" isn't a usable shortcut"))
}

/// Bind `keys` to `action`, replacing whatever the action was bound to.
/// `keys: None` just removes the binding.
#[tauri::command]
fn bind(
    app: AppHandle,
    state: State<'_, AppState>,
    action: Action,
    keys: Option<String>,
) -> Result<SettingsView, String> {
    {
        let mut config = state.config.lock().unwrap();
        let shortcuts = app.global_shortcut();

        let new = keys.as_deref().map(parse_keys).transpose()?;
        if let Some(new) = &new {
            let taken = config
                .shortcuts
                .iter()
                .any(|b| b.action != action && parse_keys(&b.keys).is_ok_and(|s| s == *new));
            if taken {
                return Err("That shortcut is already used for something else here".into());
            }
        }

        if let Some(old) = config.shortcuts.iter().position(|b| b.action == action) {
            let old = config.shortcuts.remove(old);
            if let Ok(shortcut) = parse_keys(&old.keys) {
                let _ = shortcuts.unregister(shortcut);
            }
        }
        if let (Some(new), Some(keys)) = (new, keys) {
            shortcuts
                .register(new)
                .map_err(|e| format!("The system refused that shortcut ({e})"))?;
            config.shortcuts.push(Binding { keys, action });
        }
        config.save(&state.config_path)?;
    }
    Ok(settings_view(&app, &state))
}

#[tauri::command]
fn set_usb_follows_input(state: State<'_, AppState>, on: bool) -> Result<(), String> {
    let mut config = state.config.lock().unwrap();
    config.usb_follows_input = on;
    config.save(&state.config_path)
}

#[tauri::command]
fn set_brightness_sync(state: State<'_, AppState>, on: bool, offset: i32) -> Result<(), String> {
    let mut config = state.config.lock().unwrap();
    config.brightness_sync = on;
    config.brightness_offset = offset.clamp(-MAX_BRIGHTNESS_OFFSET, MAX_BRIGHTNESS_OFFSET);
    state.resync.store(true, Ordering::Relaxed);
    config.save(&state.config_path)
}

#[tauri::command]
fn set_launch_at_login(app: AppHandle, on: bool) -> Result<(), String> {
    let autolaunch = app.autolaunch();
    let result = if on {
        autolaunch.enable()
    } else {
        autolaunch.disable()
    };
    result.map_err(|e| format!("Couldn't change the login setting ({e})"))
}

/// The page tells us how tall its content is so the panel fits it exactly.
#[tauri::command]
fn resize(window: WebviewWindow, height: f64) {
    // Never taller than the screen it's on; the page scrolls past that.
    let limit = window
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.size().height as f64 / m.scale_factor() - 60.0)
        .unwrap_or(700.0);
    let _ = window.set_size(LogicalSize::new(
        PANEL_WIDTH,
        height.clamp(80.0, limit.max(80.0)),
    ));
}

#[tauri::command]
fn set_recording(state: State<'_, AppState>, on: bool) {
    state.recording.store(on, Ordering::Relaxed);
}

/// Script errors in the panel would otherwise vanish; put them in the log.
#[tauri::command]
fn report_error(message: String) {
    eprintln!("opendm: panel error: {message}");
}

#[tauri::command]
fn hide_panel(window: WebviewWindow) {
    let _ = window.hide();
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

fn toggle_panel(app: &AppHandle) {
    let Some(panel) = app.get_webview_window(PANEL) else {
        return;
    };
    if panel.is_visible().unwrap_or(false) {
        let _ = panel.hide();
        return;
    }
    show_panel(app);
}

/// Top-right corner of the main screen, clear of a top bar. Worked out
/// from the panel's known width: a window that has never been shown may
/// not report its size yet.
fn place_top_right(panel: &WebviewWindow) {
    let Ok(Some(screen)) = panel.primary_monitor() else {
        return;
    };
    let scale = screen.scale_factor();
    let x =
        screen.position().x + screen.size().width as i32 - ((PANEL_WIDTH + 12.0) * scale) as i32;
    let y = screen.position().y + (40.0 * scale) as i32;
    let _ = panel.set_position(PhysicalPosition::new(x, y));
}

fn show_panel(app: &AppHandle) {
    let Some(panel) = app.get_webview_window(PANEL) else {
        return;
    };
    let just_hidden = app
        .state::<AppState>()
        .hidden_at
        .lock()
        .unwrap()
        .is_some_and(|at| at.elapsed() < Duration::from_millis(300));
    if just_hidden {
        return;
    }
    // Under the tray icon where the system says where that is (macOS,
    // Windows). Linux trays don't, so use the corner trays live in there.
    if panel.move_window(Position::TrayBottomCenter).is_err() {
        place_top_right(&panel);
    }
    let _ = panel.show();
    let _ = panel.set_focus();
    let _ = panel.emit("panel-shown", ());
}

/// Set every external display to match a built-in brightness of `level`.
fn match_brightness(state: &AppState, level: f32, offset: i32) -> Result<(), String> {
    let mut monitors = state.monitors.lock().unwrap();
    if monitors.displays.is_empty() {
        monitors.displays = opendm_core::enumerate().map_err(|e| e.to_string())?;
    }
    let mut reached = monitors.displays.is_empty();
    for display in &mut monitors.displays {
        let Ok(now) = display.get_vcp(vcp::BRIGHTNESS) else {
            continue;
        };
        let target = builtin::matching_level(level, offset, now.max);
        if now.current == target || display.set_vcp(vcp::BRIGHTNESS, target).is_ok() {
            reached = true;
        }
    }
    if !reached {
        // Stale handles (the display slept or was re-plugged): look again
        // on the next attempt.
        monitors.displays.clear();
        return Err("no display answered".into());
    }
    Ok(())
}

/// Background loop for "follow the built-in display's brightness".
fn sync_brightness(app: AppHandle) {
    const POLL: Duration = Duration::from_millis(500);
    const RETRY: Duration = Duration::from_secs(5);
    // The built-in level, in percent, that the displays were last set from.
    let mut synced: Option<i32> = None;
    let mut not_before = Instant::now();
    loop {
        std::thread::sleep(POLL);
        let state = app.state::<AppState>();
        let (on, offset) = {
            let config = state.config.lock().unwrap();
            (config.brightness_sync, config.brightness_offset)
        };
        if state.resync.swap(false, Ordering::Relaxed) {
            synced = None;
            not_before = Instant::now();
        }
        if !on {
            synced = None;
            continue;
        }
        let Some(level) = builtin::brightness() else {
            // Lid closed: leave the displays alone, and match again when
            // the built-in screen comes back.
            synced = None;
            continue;
        };
        let percent = (level * 100.0).round() as i32;
        if synced == Some(percent) || Instant::now() < not_before {
            continue;
        }
        match match_brightness(&state, level, offset) {
            Ok(()) => synced = Some(percent),
            Err(_) => not_before = Instant::now() + RETRY,
        }
    }
}

fn on_shortcut(app: &AppHandle, pressed: &Shortcut) {
    let state = app.state::<AppState>();
    if state.recording.load(Ordering::Relaxed) {
        return;
    }
    let action = state
        .config
        .lock()
        .unwrap()
        .shortcuts
        .iter()
        .find(|b| parse_keys(&b.keys).is_ok_and(|s| s == *pressed))
        .map(|b| b.action.clone());
    let Some(action) = action else { return };
    // DDC/CI is slow; never do it on the thread that delivers key events.
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = apply(&app.state::<AppState>(), &action) {
            eprintln!("opendm: shortcut failed: {e}");
        }
    });
}

fn main() {
    tauri::Builder::default()
        // Starting OpenDM again opens the running copy's panel. That makes
        // the launcher icon a way in on desktops with no tray.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_panel(app)
        }))
        .plugin(tauri_plugin_positioner::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        on_shortcut(app, shortcut);
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            monitors,
            set_feature,
            settings,
            bind,
            set_usb_follows_input,
            set_brightness_sync,
            set_pip_corner,
            set_launch_at_login,
            resize,
            set_recording,
            report_error,
            hide_panel,
            quit
        ])
        .setup(|app| {
            // Menu-bar only: no Dock icon, no app menu.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let config_path = app.path().app_config_dir()?.join("config.json");
            let config = Config::load(&config_path);
            for binding in &config.shortcuts {
                let registered = parse_keys(&binding.keys)
                    .and_then(|s| app.global_shortcut().register(s).map_err(|e| e.to_string()));
                if let Err(e) = registered {
                    eprintln!("opendm: couldn't register {}: {e}", binding.keys);
                }
            }
            app.manage(AppState {
                monitors: Mutex::default(),
                config: Mutex::new(config),
                config_path,
                recording: AtomicBool::new(false),
                hidden_at: Mutex::default(),
                resync: AtomicBool::new(false),
            });
            let handle = app.handle().clone();
            std::thread::spawn(move || sync_brightness(handle));

            // "Open at login" records where the app was at the time. If it
            // has been moved since (say, into /Applications), point the login
            // item at where it is now.
            let autolaunch = app.autolaunch();
            if autolaunch.is_enabled().unwrap_or(false) {
                let _ = autolaunch.enable();
            }

            // Linux trays only offer a menu (no click event reaches the
            // app), so the panel has to be reachable from it.
            let open = MenuItem::with_id(app, "open", "Show OpenDM", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit OpenDM", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quit])?;
            // macOS recolors a template icon to suit the menu bar. Linux
            // panels show it as drawn, and are usually dark.
            #[cfg(target_os = "linux")]
            let icon_bytes: &[u8] = include_bytes!("../icons/tray-light.png");
            #[cfg(not(target_os = "linux"))]
            let icon_bytes: &[u8] = include_bytes!("../icons/tray.png");
            let icon = tauri::image::Image::from_bytes(icon_bytes)?;

            TrayIconBuilder::new()
                .icon(icon)
                .icon_as_template(true)
                .tooltip("OpenDM")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => show_panel(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    let app = tray.app_handle();
                    tauri_plugin_positioner::on_tray_event(app, &event);
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_panel(app);
                    }
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Focused(false) = event {
                let _ = window.hide();
                let state = window.state::<AppState>();
                state.recording.store(false, Ordering::Relaxed);
                *state.hidden_at.lock().unwrap() = Some(Instant::now());
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to start OpenDM");
}

#[cfg(test)]
mod tests {
    use super::toggle_target;

    #[test]
    fn toggle_flips_between_the_pair_and_recovers_from_a_third_value() {
        assert_eq!(toggle_target(0x19, 0x19, 0x11), 0x11);
        assert_eq!(toggle_target(0x11, 0x19, 0x11), 0x19);
        // On some other input entirely: go to the first of the pair.
        assert_eq!(toggle_target(0x10, 0x19, 0x11), 0x19);
    }
}
