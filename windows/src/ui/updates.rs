use super::*;

impl App {
    pub(super) fn auto_check_updates(&mut self) {
        if !self.preview && self.model.lock().unwrap().settings.check_updates {
            self.start_update_check(false);
        }
    }

    pub(super) fn start_update_check(&mut self, manual: bool) {
        if self.preview || self.update_busy {
            return;
        }
        self.update_busy = true;
        self.update_manual = manual;
        std::thread::spawn(|| {
            let result = update::fetch_latest();
            post(move |app| app.update_finished(result));
        });
    }

    fn update_finished(&mut self, result: Result<String, String>) {
        self.update_busy = false;
        let manual = std::mem::take(&mut self.update_manual);
        match result {
            Ok(latest) if update::is_newer(&latest, update::CURRENT) => {
                let announce = manual || self.update_found.as_deref() != Some(&latest);
                if announce {
                    self.balloon(
                        t("NearLink · Update available"),
                        &tf(
                            "Version {0} is available. Select this message to open the download page.",
                            &[&latest],
                        ),
                    );
                    self.update_balloon = true;
                }
                self.update_found = Some(latest);
            }
            Ok(_) => {
                self.update_found = None;
                if manual {
                    self.balloon(
                        t("NearLink · No updates"),
                        &tf("You're using the latest version ({0}).", &[&update::CURRENT]),
                    );
                }
            }
            Err(message) => {
                if manual {
                    self.balloon(t("NearLink · Update check failed"), &message);
                }
            }
        }
    }

    pub(super) fn open_update_page(&self) {
        if let Some(url) = self.update_found.as_deref().and_then(update::release_url) {
            open_uri(&url);
        }
    }
}
