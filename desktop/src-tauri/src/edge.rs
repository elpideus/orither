//! What of Edge stays in Orither's window on Windows: from its menu what has a use for selected words
//! and in a field, and none of its keys. Its Print, Find, Refresh and passwords are nothing here.

/// Edge's own names for what stays. `spellCheck` stands for each word it suggests.
const KEPT: [&str; 7] = ["spellCheck", "undo", "redo", "cut", "copy", "paste", "selectAll"];

/// What a menu of `items` leaves out, by their places. A line, which is `None`, only stays between two
/// that stay.
fn left_out(items: &[Option<String>]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut line = None;
    let mut any = false;
    for (at, item) in items.iter().enumerate() {
        match item {
            None if any && line.is_none() => line = Some(at),
            Some(name) if KEPT.contains(&name.as_str()) => (any, line) = (true, None),
            _ => out.push(at),
        }
    }
    out.extend(line);
    out.sort_unstable();
    out
}

#[cfg(windows)]
pub fn keep_out(window: &tauri::WebviewWindow) {
    let set = window.with_webview(|view| {
        if let Err(err) = windows_only::trim(&view.controller()) {
            tracing::warn!("Edge's menu and keys stay as they are: {err}");
        }
    });
    if let Err(err) = set {
        tracing::warn!("Edge's menu and keys stay as they are: {err}");
    }
}

#[cfg(windows)]
mod windows_only {
    use webview2_com::{ContextMenuRequestedEventHandler, Microsoft::Web::WebView2::Win32::*, take_pwstr};
    use windows::core::{Interface, PWSTR, Result};

    pub fn trim(controller: &ICoreWebView2Controller) -> Result<()> {
        unsafe {
            let core = controller.CoreWebView2()?;
            core.Settings()?.cast::<ICoreWebView2Settings3>()?.SetAreBrowserAcceleratorKeysEnabled(false)?;
            let asked = ContextMenuRequestedEventHandler::create(Box::new(|_, args| args.map_or(Ok(()), |args| menu(&args))));
            core.cast::<ICoreWebView2_11>()?.add_ContextMenuRequested(&asked, &mut 0)
        }
    }

    fn menu(args: &ICoreWebView2ContextMenuRequestedEventArgs) -> Result<()> {
        unsafe {
            let items = args.MenuItems()?;
            let mut count = 0;
            items.Count(&mut count)?;
            let mut shown = Vec::new();
            for at in 0..count {
                let item = items.GetValueAtIndex(at)?;
                let mut kind = COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND;
                item.Kind(&mut kind)?;
                let mut name = PWSTR::null();
                item.Name(&mut name)?;
                shown.push((kind != COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR).then(|| take_pwstr(name)));
            }
            for at in super::left_out(&shown).into_iter().rev() {
                items.RemoveValueAtIndex(at as u32)?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stays(menu: &[&str]) -> Vec<String> {
        let items: Vec<_> = menu.iter().map(|name| (*name != "-").then(|| (*name).to_owned())).collect();
        let out = left_out(&items);
        menu.iter().enumerate().filter(|(at, _)| !out.contains(at)).map(|(_, name)| (*name).to_owned()).collect()
    }

    #[test]
    fn only_what_has_a_use_here_stays_with_no_line_too_many() {
        assert_eq!(stays(&["copy", "copyLinkToHighlight", "-", "print", "-", "importPasswords", "-", "inspectElement"]), ["copy"]);
        let field = ["spellCheck", "spellCheck", "-", "emoji", "-", "undo", "redo", "-", "cut", "copy", "paste", "pasteAsPlainText", "selectAll", "-", "print"];
        assert_eq!(stays(&field), ["spellCheck", "spellCheck", "-", "undo", "redo", "-", "cut", "copy", "paste", "selectAll"]);
        assert!(stays(&["back", "-", "reload"]).is_empty());
    }
}
