//! System tray icon and menu, mirroring the Electron tray in `desktop/main.js`.
//!
//! Menu items are created once and updated in place (`set_text`,
//! `set_checked`, `set_enabled`) because the Linux AppIndicator backend cannot
//! replace a menu after it is set.

use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub struct Tray {
    icon: TrayIcon,
    ptt_item: MenuItem,
    login_item: CheckMenuItem,
}

pub fn ptt_label(mode: &str, hotkey: &str) -> String {
    match mode {
        "hold" => format!("Push-to-talk: hold {hotkey}"),
        "toggle" => format!("Push-to-talk: press {hotkey} to start or stop"),
        _ => "Push-to-talk unavailable".to_string(),
    }
}

pub fn create(tray_png: &[u8], launch_at_login: bool, hotkey: &str, ptt_mode: &str) -> Result<Tray, String> {
    let image = crate::png_icon::decode_png(tray_png)?;
    let icon = Icon::from_rgba(image.rgba, image.width, image.height)
        .map_err(|error| format!("invalid tray icon: {error:?}"))?;

    let menu = Menu::new();
    let show_item = MenuItem::with_id("show", "Show J.A.R.V.I.S. HUD", true, None);
    let separator_one = PredefinedMenuItem::separator();
    let ptt_item = MenuItem::with_id("ptt", ptt_label(ptt_mode, hotkey), false, None);
    let login_item = CheckMenuItem::with_id("login", "Start on login", true, launch_at_login, None);
    let separator_two = PredefinedMenuItem::separator();
    let quit_item = MenuItem::with_id("quit", "Quit J.A.R.V.I.S.", true, None);
    let items: [&dyn IsMenuItem; 6] = [
        &show_item,
        &separator_one,
        &ptt_item,
        &login_item,
        &separator_two,
        &quit_item,
    ];
    menu.append_items(&items)
        .map_err(|error| format!("could not build the tray menu: {error:?}"))?;

    let tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_icon(icon)
        .with_tooltip(format!("J.A.R.V.I.S. — {}", ptt_label(ptt_mode, hotkey)))
        .with_menu_on_left_click(false)
        .build()
        .map_err(|error| format!("tray icon unavailable: {error:?}"))?;

    Ok(Tray {
        icon: tray_icon,
        ptt_item,
        login_item,
    })
}

impl Tray {
    /// Refresh the hotkey text, the login check mark and the tooltip.
    pub fn refresh(&self, hotkey: &str, ptt_mode: &str, launch_at_login: bool) {
        let label = ptt_label(ptt_mode, hotkey);
        self.ptt_item.set_text(&label);
        self.login_item.set_checked(launch_at_login);
        let _ = self.icon.set_tooltip(Some(format!("J.A.R.V.I.S. — {label}")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_labels_match_electron() {
        assert_eq!(ptt_label("hold", "Ctrl+Shift+Space"), "Push-to-talk: hold Ctrl+Shift+Space");
        assert_eq!(
            ptt_label("unavailable", "Ctrl+Shift+Space"),
            "Push-to-talk unavailable"
        );
        assert_eq!(ptt_label("toggle", "Alt+F9"), "Push-to-talk: press Alt+F9 to start or stop");
    }
}
