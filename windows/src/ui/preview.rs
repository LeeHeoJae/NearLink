use super::*;

/// Explicit, isolated, non-persistent fixtures for visual QA. Never start BLE or
/// raise notifications in this mode; every visible surface labels the preview.
pub(super) fn preview_model(model: &mut Model) {
    use std::time::{Duration, SystemTime};
    model.peers.clear();
    model.settings.peers.clear();
    if std::env::args().any(|a| a == "--preview-empty") {
        return;
    }
    for (address, name, level, charging, state, seconds) in [
        (1, "Galaxy S25", Some(73), Some(true), State::Connected, 24),
        (
            2,
            "Galaxy Tab S10",
            Some(42),
            Some(false),
            State::Connected,
            1860,
        ),
        (
            3,
            t("Work phone"),
            Some(18),
            Some(false),
            State::Retrying,
            420,
        ),
        (4, t("Device not received yet"), None, None, State::Stopped, 0),
    ] {
        let mut saved = SavedPeer::new(address, name.into(), false);
        saved.enabled = state != State::Stopped;
        model.settings.peers.push(saved.clone());
        let mut peer = Peer::new(saved);
        peer.state = state;
        peer.level = level;
        peer.charging = charging;
        peer.plugged = charging;
        peer.updated = level.map(|_| SystemTime::now() - Duration::from_secs(seconds));
        model.peers.insert(address, peer);
    }
}
