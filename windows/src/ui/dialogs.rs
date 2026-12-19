//! Add device, nickname, settings and remove confirmation. One dialog is open at a time, owned
//! by the management window, which is disabled meanwhile.
use super::{
    startup::{set_startup, startup_enabled},
    window::{Target, hwnd},
    *,
};
use crate::config::{MAX_LOW_THRESHOLD, MIN_LOW_THRESHOLD};
use slint::CloseRequestResponse;

const MAX_NICKNAME: usize = 48;
const MAX_PEERS: usize = 16;

/// What the tray icon shows; the order matches the drop-down and the tray menu.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum TrayChoice {
    Outline,
    Lowest,
    Device(u64),
}

impl TrayChoice {
    pub(super) fn current(settings: &config::Settings) -> Self {
        match settings.tray_peer {
            Some(address) => Self::Device(address),
            None if settings.tray_lowest => Self::Lowest,
            None => Self::Outline,
        }
    }

    pub(super) fn apply(self, settings: &mut config::Settings) {
        settings.tray_lowest = self == Self::Lowest;
        settings.tray_peer = match self {
            Self::Device(address) => Some(address),
            _ => None,
        };
    }

    /// Every choice with its label.
    pub(super) fn all(model: &Model) -> Vec<(Self, String)> {
        let mut choices = vec![
            (Self::Outline, t("Battery outline (default)").to_string()),
            (Self::Lowest, t("Show lowest battery level").to_string()),
        ];
        choices.extend(model.peers.iter().map(|(address, peer)| {
            let label = tf("Show {0} level as number", &[&peer.saved.label()]);
            (Self::Device(*address), label)
        }));
        choices
    }
}

pub(super) enum Dialog {
    Add {
        view: AddDialog,
        found: Rc<VecModel<SharedString>>,
    },
    Nickname {
        view: NicknameDialog,
        address: u64,
    },
    Settings {
        view: SettingsDialog,
        choices: Vec<TrayChoice>,
    },
    Remove {
        view: RemoveDialog,
        address: u64,
    },
}

/// Runs the same code for whichever component the dialog holds.
macro_rules! each {
    ($dialog:expr, $view:ident => $body:expr) => {
        match $dialog {
            Dialog::Add { view: $view, .. } => $body,
            Dialog::Nickname { view: $view, .. } => $body,
            Dialog::Settings { view: $view, .. } => $body,
            Dialog::Remove { view: $view, .. } => $body,
        }
    };
}

impl Dialog {
    pub(super) fn window(&self) -> &slint::Window {
        each!(self, view => view.window())
    }

    pub(super) fn paint(&self, app: &App) {
        each!(self, view => app.paint(view))
    }

    pub(super) fn show(&self) {
        let _ = each!(self, view => view.show());
        if let Self::Nickname { view, .. } = self {
            view.invoke_focus_start();
        }
    }

    fn hide(&self) {
        let _ = each!(self, view => view.hide());
    }

    pub(super) fn set_room(&self, room: (f32, f32)) {
        each!(self, view => {
            let ui = view.global::<Ui>();
            ui.set_room_width(room.0);
            ui.set_room_height(room.1);
        })
    }

    /// Logical content height at 100% text size, from the component itself.
    pub(super) fn height(&self) -> f32 {
        each!(self, view => view.get_content_height())
    }
}

/// Discovery rows say when a device is already on this PC's list, so it is not added twice.
fn discovered_label(model: &Model, peer: &crate::model::Discovered) -> String {
    match model.peers.get(&peer.address) {
        Some(saved) if saved.saved.enabled => tf("{0} · Already added", &[&peer.name]),
        Some(_) => tf("{0} · Added, receiving stopped", &[&peer.name]),
        None => peer.name.clone(),
    }
}

fn nickname(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NICKNAME)
        .collect()
}

fn threshold(text: &str) -> Option<u8> {
    text.trim()
        .parse()
        .ok()
        .filter(|value| (MIN_LOW_THRESHOLD..=MAX_LOW_THRESHOLD).contains(value))
}

impl App {
    /// Whether a dialog is already open; it then comes to the front instead of a second one.
    fn dialog_open(&self) -> bool {
        let Some(dialog) = &self.dialog else {
            return false;
        };
        if let Some(hwnd) = hwnd(dialog.window()) {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
        }
        true
    }

    fn open(&mut self, dialog: Result<Dialog, slint::PlatformError>) {
        match dialog {
            Ok(dialog) => {
                each!(&dialog, view => self.connect(view));
                dialog.window().on_close_requested(|| {
                    post(App::close_dialog);
                    CloseRequestResponse::KeepWindowShown
                });
                self.dialog = Some(dialog);
                self.bring_up(Target::Dialog);
            }
            Err(error) => report(error.to_string()),
        }
    }

    pub(super) fn close_dialog(&mut self) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        if matches!(dialog, Dialog::Add { .. }) {
            self.engine.cancel_scan();
            self.model.lock().unwrap().scanning = false;
        }
        unsafe {
            // Enable the owner first, or Windows activates some other app's window.
            if let Some(main) = self.main_hwnd() {
                let _ = EnableWindow(main, true);
                dialog.hide();
                if IsWindowVisible(main).as_bool() {
                    let _ = SetForegroundWindow(main);
                }
            }
        }
    }

    pub(super) fn open_add(&mut self) {
        if self.dialog_open() {
            return;
        }
        let found = Rc::new(VecModel::default());
        self.open(AddDialog::new().map(|view| {
            view.set_found(found.clone().into());
            Dialog::Add { view, found }
        }));
        if !self.preview {
            self.engine.scan();
        }
        self.refresh_dialog();
    }

    pub(super) fn open_nickname(&mut self) {
        let Some(address) = self.selected() else {
            return;
        };
        if self.dialog_open() {
            return;
        }
        let alias = self
            .model
            .lock()
            .unwrap()
            .peers
            .get(&address)
            .map(|peer| peer.saved.alias.clone())
            .unwrap_or_default();
        self.open(NicknameDialog::new().map(|view| {
            view.set_nickname(alias.into());
            Dialog::Nickname { view, address }
        }));
    }

    pub(super) fn open_settings(&mut self) {
        if self.dialog_open() {
            return;
        }
        let (settings, choices) = {
            let model = self.model.lock().unwrap();
            (model.settings.clone(), TrayChoice::all(&model))
        };
        self.open(SettingsDialog::new().map(|view| {
            view.set_low_alert(settings.notifications);
            view.set_threshold(settings.low_threshold.to_string().into());
            view.set_full_alert(settings.full_notifications);
            view.set_startup(unsafe { startup_enabled() });
            view.set_updates(settings.check_updates);
            let current = TrayChoice::current(&settings);
            let (choices, labels): (Vec<_>, Vec<SharedString>) = choices
                .into_iter()
                .map(|(choice, label)| (choice, label.into()))
                .unzip();
            view.set_tray_choices(Rc::new(VecModel::from(labels)).into());
            let row = choices.iter().position(|choice| *choice == current);
            view.set_tray_choice(row.unwrap_or(0) as i32);
            Dialog::Settings { view, choices }
        }));
    }

    pub(super) fn open_remove(&mut self) {
        let Some(address) = self.selected() else {
            return;
        };
        if self.dialog_open() {
            return;
        }
        let label = self
            .model
            .lock()
            .unwrap()
            .peers
            .get(&address)
            .map(|peer| peer.saved.label().to_string())
            .unwrap_or_default();
        self.open(RemoveDialog::new().map(|view| {
            view.set_question(
                tf(
                    "Remove {0} from this PC's list?\nWindows pairing is kept. To also stop Android from sending, stop the connection in the Android app.",
                    &[&label],
                )
                .into(),
            );
            Dialog::Remove { view, address }
        }));
    }

    pub(super) fn refresh_dialog(&self) {
        let Some(Dialog::Add { view, found }) = &self.dialog else {
            return;
        };
        let model = self.model.lock().unwrap();
        let labels: Vec<SharedString> = model
            .discovered
            .iter()
            .map(|peer| discovered_label(&model, peer).into())
            .collect();
        if !found.iter().eq(labels.iter().cloned()) {
            // A new search starts over, so a choice from the previous one must not carry over.
            if view.get_current() >= labels.len() as i32 {
                view.set_current(-1);
            }
            found.set_vec(labels);
        }
        view.set_scanning(model.scanning);
        let status = if model.scanning {
            tf(
                "Looking for devices… {0} found · The search ends in 15 seconds.",
                &[&model.discovered.len()],
            )
        } else if !model.message.is_empty() {
            model.message.clone()
        } else {
            tn(
                "Found {0} device. Select a device to connect.",
                "Found {0} devices. Select a device to connect.",
                model.discovered.len(),
            )
        };
        view.set_status(status.into());
    }

    pub(super) fn connect_selected(&mut self) {
        let Some(Dialog::Add { view, .. }) = &self.dialog else {
            return;
        };
        let Ok(index) = usize::try_from(view.get_current()) else {
            return;
        };
        let Some(candidate) = self.model.lock().unwrap().discovered.get(index).cloned() else {
            return;
        };
        // Only this thread adds peers, so the limit checked here still holds in the change below.
        let full = {
            let peers = &self.model.lock().unwrap().settings.peers;
            peers.len() >= MAX_PEERS && !peers.iter().any(|peer| peer.address == candidate.address)
        };
        if full {
            view.set_problem(
                t("You can add up to 16 devices. Remove an unused device first.").into(),
            );
            return;
        }
        if let Err(error) = self.change_settings(|settings| {
            match settings
                .peers
                .iter_mut()
                .find(|peer| peer.address == candidate.address)
            {
                Some(peer) => peer.enabled = true,
                None => settings.peers.push(SavedPeer::new(
                    candidate.address,
                    candidate.name.clone(),
                    candidate.random_address,
                )),
            }
        }) {
            return report(error);
        }
        {
            let mut model = self.model.lock().unwrap();
            let saved = model
                .settings
                .peers
                .iter()
                .find(|p| p.address == candidate.address)
                .unwrap()
                .clone();
            model
                .peers
                .entry(candidate.address)
                .and_modify(|p| p.saved = saved.clone())
                .or_insert_with(|| Peer::new(saved));
        }
        self.close_dialog();
        self.engine.start(candidate.address, true);
        self.refresh();
    }

    pub(super) fn save_dialog(&mut self) {
        // Read every control first; the change itself runs under the model lock.
        let change: Box<dyn FnOnce(&mut config::Settings)> = match &self.dialog {
            Some(Dialog::Nickname { view, address }) => {
                let (address, alias) = (*address, nickname(&view.get_nickname()));
                Box::new(move |settings| {
                    if let Some(peer) = settings
                        .peers
                        .iter_mut()
                        .find(|peer| peer.address == address)
                    {
                        peer.alias = alias;
                    }
                })
            }
            Some(Dialog::Settings { view, choices }) => {
                let Some(low_threshold) = threshold(&view.get_threshold()) else {
                    view.set_problem(
                        t("Enter a number from 5 to 50 for the low battery threshold.").into(),
                    );
                    view.invoke_focus_threshold();
                    return;
                };
                let startup = view.get_startup();
                unsafe {
                    if !self.preview
                        && startup != startup_enabled()
                        && let Err(error) = set_startup(startup)
                    {
                        return report(error);
                    }
                }
                let notifications = view.get_low_alert();
                let full_notifications = view.get_full_alert();
                let check_updates = view.get_updates();
                let tray = usize::try_from(view.get_tray_choice())
                    .ok()
                    .and_then(|row| choices.get(row).copied());
                Box::new(move |settings| {
                    settings.notifications = notifications;
                    settings.full_notifications = full_notifications;
                    settings.low_threshold = low_threshold;
                    settings.check_updates = check_updates;
                    if let Some(tray) = tray {
                        tray.apply(settings);
                    }
                })
            }
            _ => return,
        };
        if let Err(error) = self.change_settings(change) {
            return report(error);
        }
        self.close_dialog();
        self.refresh();
    }

    /// Removes the device the open confirmation asks about.
    pub(super) fn forget(&mut self) {
        let Some(Dialog::Remove { address, .. }) = &self.dialog else {
            return;
        };
        let address = *address;
        self.close_dialog();
        if let Err(error) = self.change_settings(|settings| {
            settings.peers.retain(|peer| peer.address != address);
            if settings.tray_peer == Some(address) {
                settings.tray_peer = None;
            }
        }) {
            return report(error);
        }
        self.engine.stop(address);
        self.model.lock().unwrap().peers.remove(&address);
        self.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_outside_the_range_are_rejected() {
        for (text, value) in [
            ("5", Some(5)),
            (" 50 ", Some(50)),
            ("4", None),
            ("51", None),
            ("", None),
            ("300", None),
        ] {
            assert_eq!(threshold(text), value, "{text}");
        }
    }

    #[test]
    fn nicknames_are_trimmed_and_limited() {
        assert_eq!(nickname("  Work\u{7} phone \n"), "Work phone");
        assert_eq!(nickname(&"가".repeat(60)).chars().count(), MAX_NICKNAME);
    }

    #[test]
    fn tray_choices_round_trip_through_settings() {
        let mut settings = config::Settings::default();
        for choice in [
            TrayChoice::Lowest,
            TrayChoice::Device(7),
            TrayChoice::Outline,
        ] {
            choice.apply(&mut settings);
            assert_eq!(TrayChoice::current(&settings), choice);
        }
    }
}
