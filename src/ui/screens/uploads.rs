//! The Uploads screen: a switch for intervals.icu and one for Strava, the intervals.icu
//! API key, and Strava's Client ID, client secret and connection. Keys go to the system
//! keychain through the app; the switches and the Client ID go to `settings.toml`.

use egui::{Button, RichText, ScrollArea, TextEdit, Ui};

use crate::secrets::Secret;
use crate::storage::settings::Settings;
use crate::sync::intervals::check_api_key;
use crate::sync::service::{KeyCheck, Saved};
use crate::sync::strava::{check_client_id, check_client_secret};
use crate::sync::{Job, SyncError};
use crate::ui::widgets::{accessible_name, error_text, heading, section};

/// Why a button is greyed out while a key check or save is running.
const WAIT: &str = "Wait until the current check finishes.";

/// What the rider asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum UploadsAction {
    None,
    Back,
    /// Save the switches and the Client ID to `settings.toml`.
    Save,
    SaveIntervalsKey(Secret),
    RemoveIntervalsKey,
    SaveStravaSecret(Secret),
    RemoveStravaSecret,
    ConnectStrava,
    DisconnectStrava,
    /// Open this page in the browser.
    OpenPage(String),
}

/// A keychain or Strava request in progress.
#[derive(Debug)]
pub enum UploadsJob {
    Saved(Job<Saved>),
    SaveKey(Job<KeyCheck>),
    RemoveKey(Job<()>),
    SaveSecret(Job<()>),
    RemoveSecret(Job<()>),
    Connect(Job<()>),
    Disconnect(Job<Option<String>>),
}

/// The switches and Client ID, as saved in `settings.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Switches {
    intervals: bool,
    strava: bool,
    client_id: Option<u64>,
}

/// A message and whether it's an error.
type Status = Option<(String, bool)>;

/// The Uploads screen.
#[derive(Debug)]
pub struct UploadsScreen {
    saved_switches: Switches,
    intervals_on: bool,
    strava_on: bool,
    client_id: String,
    /// Pasted, until saved. Never shown: the fields hide them.
    pasted_key: String,
    pasted_secret: String,
    /// What the keychain holds, once read.
    saved: Option<Saved>,
    /// The keychain couldn't be read.
    keychain_failed: bool,
    job: Option<UploadsJob>,
    form_error: Option<String>,
    intervals_status: Status,
    strava_status: Status,
    /// The page Connect opened, in case the browser didn't.
    pub connect_page: Option<String>,
    /// A problem with the upload list; set by the app.
    pub problem: Option<String>,
}

const INTERVALS_HELP: &str = "Find your API key on intervals.icu: Settings, then Developer \
    Settings, then API Key. It's kept in the system keychain, never in the data folder.";
const STRAVA_HELP: [&str; 3] = [
    "1. Strava needs an API application of your own (Strava asks for a subscription to \
     create one). Create it at strava.com/settings/api with any name and website, and set \
     Authorization Callback Domain to localhost.",
    "2. Type its Client ID above, turn Strava on and save. Paste its Client Secret below and \
     save it: it's kept in the system keychain.",
    "3. Connect Strava: the browser opens Strava's page; allow Indoor Ride to upload your \
     activities.",
];
const STRAVA_PAGE: &str = "https://www.strava.com/settings/api";

impl UploadsScreen {
    /// The screen for `settings`, reading what the keychain holds with `saved`.
    pub fn new(settings: &Settings, saved: Option<Job<Saved>>) -> Self {
        let switches = Switches {
            intervals: settings.intervals.enabled,
            strava: settings.strava.enabled,
            client_id: settings.strava.client_id,
        };
        Self {
            saved_switches: switches,
            intervals_on: switches.intervals,
            strava_on: switches.strava,
            client_id: switches
                .client_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
            pasted_key: String::new(),
            pasted_secret: String::new(),
            saved: None,
            keychain_failed: false,
            job: saved.map(UploadsJob::Saved),
            form_error: None,
            intervals_status: None,
            strava_status: None,
            connect_page: None,
            problem: None,
        }
    }

    /// The edited switches and Client ID, to save: (intervals.icu on, Strava on, Client
    /// ID).
    pub fn edited(&self) -> Result<(bool, bool, Option<u64>), String> {
        let client_id = check_client_id(&self.client_id)?;
        if self.strava_on && client_id.is_none() {
            return Err(
                "Strava needs the Client ID of your API application (step 1 below).".to_string(),
            );
        }
        Ok((self.intervals_on, self.strava_on, client_id))
    }

    /// The edited switches were saved.
    pub fn mark_saved(&mut self) {
        if let Ok((intervals, strava, client_id)) = self.edited() {
            self.saved_switches = Switches {
                intervals,
                strava,
                client_id,
            };
        }
        self.form_error = None;
    }

    /// Saving the settings failed.
    pub fn save_failed(&mut self, why: String) {
        self.form_error = Some(why);
    }

    /// The app started a request.
    pub fn start(&mut self, job: UploadsJob) {
        match &job {
            UploadsJob::SaveKey(_) | UploadsJob::RemoveKey(_) => self.intervals_status = None,
            UploadsJob::Saved(_) => {}
            _ => self.strava_status = None,
        }
        self.job = Some(job);
    }

    /// Connecting couldn't start.
    pub fn connect_failed(&mut self, error: &SyncError) {
        self.strava_status = Some((format!("Strava wasn't connected: {error}."), true));
    }

    /// Waiting for Strava in the browser.
    pub fn connecting(&self) -> bool {
        matches!(self.job, Some(UploadsJob::Connect(_)))
    }

    fn saved(&mut self) -> &mut Saved {
        self.saved.get_or_insert_with(Saved::default)
    }

    /// Take the result of the request in progress, if it's in.
    fn poll(&mut self) {
        let Some(job) = self.job.as_mut() else {
            return;
        };
        match job {
            UploadsJob::Saved(job) => match job.take() {
                None => return,
                Some(Ok(saved)) => self.saved = Some(saved),
                Some(Err(e)) => {
                    self.keychain_failed = true;
                    self.intervals_status = Some((sentence(&e.to_string()), true));
                }
            },
            UploadsJob::SaveKey(job) => {
                let Some(result) = job.take() else { return };
                self.intervals_status = Some(match result {
                    Ok(check) => {
                        self.pasted_key.clear();
                        let accepted = check != KeyCheck::Refused;
                        self.saved().intervals_key = accepted;
                        match check {
                            KeyCheck::Accepted => {
                                ("Key saved; intervals.icu accepted it.".to_string(), false)
                            }
                            KeyCheck::Refused => (
                                "intervals.icu refused that key, so it wasn't kept. Copy it \
                                 again from intervals.icu."
                                    .to_string(),
                                true,
                            ),
                            KeyCheck::NotChecked(why) => {
                                (format!("Key saved, but not checked: {why}."), false)
                            }
                        }
                    }
                    Err(e) => (format!("The key wasn't saved: {e}."), true),
                });
            }
            UploadsJob::RemoveKey(job) => {
                let Some(result) = job.take() else { return };
                self.intervals_status = Some(match result {
                    Ok(()) => {
                        self.saved().intervals_key = false;
                        ("Key removed from the keychain.".to_string(), false)
                    }
                    Err(e) => (format!("The key wasn't removed: {e}."), true),
                });
            }
            UploadsJob::SaveSecret(job) => {
                let Some(result) = job.take() else { return };
                self.strava_status = Some(match result {
                    Ok(()) => {
                        self.pasted_secret.clear();
                        self.saved().strava_secret = true;
                        ("Client secret saved in the keychain.".to_string(), false)
                    }
                    Err(e) => (format!("The client secret wasn't saved: {e}."), true),
                });
            }
            UploadsJob::RemoveSecret(job) => {
                let Some(result) = job.take() else { return };
                self.strava_status = Some(match result {
                    Ok(()) => {
                        self.saved().strava_secret = false;
                        (
                            "Client secret removed from the keychain.".to_string(),
                            false,
                        )
                    }
                    Err(e) => (format!("The client secret wasn't removed: {e}."), true),
                });
            }
            UploadsJob::Connect(job) => {
                let Some(result) = job.take() else { return };
                self.connect_page = None;
                self.strava_status = Some(match result {
                    Ok(()) => {
                        self.saved().strava_connected = true;
                        (
                            "Strava connected: rides upload there from now on.".to_string(),
                            false,
                        )
                    }
                    Err(e) => (format!("Strava wasn't connected: {e}."), true),
                });
            }
            UploadsJob::Disconnect(job) => {
                let Some(result) = job.take() else { return };
                self.strava_status = Some(match result {
                    Ok(None) => {
                        self.saved().strava_connected = false;
                        ("Strava disconnected.".to_string(), false)
                    }
                    Ok(Some(warning)) => {
                        self.saved().strava_connected = false;
                        (
                            format!(
                                "Disconnected here, but Strava wasn't told ({warning}). To \
                                 remove the app's access there too, use \
                                 strava.com/settings/apps."
                            ),
                            true,
                        )
                    }
                    Err(e) => (format!("Strava wasn't disconnected: {e}."), true),
                });
            }
        }
        self.job = None;
    }

    /// Render the screen.
    pub fn show(&mut self, ui: &mut Ui) -> UploadsAction {
        self.poll();
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.show_contents(ui))
            .inner
    }

    fn show_contents(&mut self, ui: &mut Ui) -> UploadsAction {
        let mut action = UploadsAction::None;
        ui.horizontal(|ui| {
            if ui.button("⬅ Back").clicked() {
                action = UploadsAction::Back;
            }
            heading(ui, "Uploads");
        });
        ui.label(
            "Each ride is uploaded as soon as it's saved, to each service that's on. If the \
             internet is down, it waits and tries again, also after the app restarts. While a \
             service is off, nothing is sent to it.",
        );
        if let Some(problem) = &self.problem {
            ui.label(error_text(ui, problem));
        }
        ui.add_space(12.0);

        section(ui, "Services");
        // The switches and the Save that applies them, boxed together.
        egui::Frame::group(ui.style()).show(ui, |ui| {
            egui::Grid::new("uploads_switches")
                .num_columns(2)
                .spacing([24.0, 10.0])
                .show(ui, |ui| {
                    ui.label("intervals.icu");
                    ui.checkbox(
                        &mut self.intervals_on,
                        "On: upload rides, and show today's planned workout under Workouts",
                    );
                    ui.end_row();
                    ui.label("Strava");
                    ui.checkbox(&mut self.strava_on, "On: upload rides");
                    ui.end_row();
                    let label = ui.label("Strava Client ID");
                    ui.add(
                        TextEdit::singleline(&mut self.client_id)
                            .hint_text("e.g. 12345")
                            .desired_width(120.0),
                    )
                    .labelled_by(label.id);
                    ui.end_row();
                });
            let edited = self.edited();
            let changed = match &edited {
                Ok((intervals, strava, client_id)) => {
                    Switches {
                        intervals: *intervals,
                        strava: *strava,
                        client_id: *client_id,
                    } != self.saved_switches
                }
                Err(_) => true,
            };
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(changed, Button::new("Save"))
                    .on_disabled_hover_text("Nothing has changed since the last save.")
                    .clicked()
                {
                    match &edited {
                        Ok(_) => action = UploadsAction::Save,
                        Err(why) => self.form_error = Some(why.clone()),
                    }
                }
                if changed {
                    ui.label(RichText::new("Save to use these.").weak());
                }
            });
            if let Some(error) = &self.form_error {
                ui.label(error_text(ui, error));
            }
        });

        let busy = self.job.is_some();
        let saved = self.saved;
        ui.add_space(20.0);
        section(ui, "intervals.icu API key");
        ui.label(INTERVALS_HELP);
        let unknown = if self.keychain_failed {
            "Not known: the keychain couldn't be read (see above)."
        } else {
            "Checking the keychain…"
        };
        ui.label(match saved {
            None => unknown,
            Some(s) if s.intervals_key => "A key is saved.",
            Some(_) => "No key saved yet.",
        });
        ui.horizontal(|ui| {
            accessible_name(
                ui.add(
                    TextEdit::singleline(&mut self.pasted_key)
                        .password(true)
                        .hint_text("Paste the key")
                        .desired_width(320.0),
                ),
                "intervals.icu API key",
            );
            if ui.add_enabled(!busy, Button::new("Save key")).clicked() {
                match check_api_key(&self.pasted_key) {
                    Ok(key) => action = UploadsAction::SaveIntervalsKey(key),
                    Err(why) => self.intervals_status = Some((why, true)),
                }
            }
            let has_key = saved.is_some_and(|s| s.intervals_key);
            if ui
                .add_enabled(!busy && has_key, Button::new("Remove key"))
                .on_disabled_hover_text(if busy { WAIT } else { "No key is saved." })
                .clicked()
            {
                action = UploadsAction::RemoveIntervalsKey;
            }
        });
        match &self.job {
            Some(UploadsJob::SaveKey(_)) => spinner(ui, "Saving and checking the key…"),
            Some(UploadsJob::RemoveKey(_)) => spinner(ui, "Removing the key…"),
            _ => status(ui, &self.intervals_status),
        }

        ui.add_space(20.0);
        section(ui, "Strava");
        for step in STRAVA_HELP {
            ui.label(step);
        }
        if ui.link(STRAVA_PAGE).clicked() {
            action = UploadsAction::OpenPage(STRAVA_PAGE.to_string());
        }
        ui.label(
            RichText::new(
                "Rides reach intervals.icu directly, never through Strava. Keep intervals.icu's \
                 own Strava import off, or a ride sent to both would show there twice.",
            )
            .weak(),
        );
        ui.add_space(8.0);
        ui.label(match saved {
            None => unknown,
            Some(s) if s.strava_secret => "A client secret is saved.",
            Some(_) => "No client secret saved yet.",
        });
        ui.horizontal(|ui| {
            accessible_name(
                ui.add(
                    TextEdit::singleline(&mut self.pasted_secret)
                        .password(true)
                        .hint_text("Paste the Client Secret")
                        .desired_width(320.0),
                ),
                "Strava client secret",
            );
            if ui.add_enabled(!busy, Button::new("Save secret")).clicked() {
                match check_client_secret(&self.pasted_secret) {
                    Ok(secret) => action = UploadsAction::SaveStravaSecret(secret),
                    Err(why) => self.strava_status = Some((why, true)),
                }
            }
            let has_secret = saved.is_some_and(|s| s.strava_secret);
            if ui
                .add_enabled(!busy && has_secret, Button::new("Remove secret"))
                .on_disabled_hover_text(if busy { WAIT } else { "No secret is saved." })
                .clicked()
            {
                action = UploadsAction::RemoveStravaSecret;
            }
        });
        ui.add_space(8.0);
        let connected = saved.is_some_and(|s| s.strava_connected);
        ui.label(if connected {
            "Strava is connected."
        } else {
            "Strava isn't connected."
        });
        let ready = self.saved_switches.strava
            && self.saved_switches.client_id.is_some()
            && saved.is_some_and(|s| s.strava_secret);
        let why_not_connect = if busy {
            WAIT
        } else if !self.saved_switches.strava {
            "Turn on Strava uploads and save first."
        } else if self.saved_switches.client_id.is_none() {
            "Save the Strava client ID first."
        } else {
            "Save the Strava client secret first."
        };
        ui.horizontal(|ui| {
            let connect = if connected {
                "Connect again"
            } else {
                "Connect Strava"
            };
            if ui
                .add_enabled(!busy && ready, Button::new(connect))
                .on_disabled_hover_text(why_not_connect)
                .clicked()
            {
                action = UploadsAction::ConnectStrava;
            }
            if ui
                .add_enabled(!busy && connected, Button::new("Disconnect"))
                .clicked()
            {
                action = UploadsAction::DisconnectStrava;
            }
        });
        if !ready && !busy {
            ui.label(
                RichText::new(
                    "Connect works once Strava is on and saved with its Client ID, and the \
                     client secret is saved.",
                )
                .weak(),
            );
        }
        match &self.job {
            Some(UploadsJob::Connect(_)) => {
                spinner(
                    ui,
                    "Waiting for you to allow Indoor Ride on Strava's page in the browser \
                     (up to 5 minutes)…",
                );
                if let Some(page) = &self.connect_page {
                    ui.label("If the browser didn't open, open this page:");
                    if ui.link(page).clicked() {
                        action = UploadsAction::OpenPage(page.clone());
                    }
                }
                if ui.button("Stop waiting").clicked() {
                    self.job = None;
                    self.connect_page = None;
                    self.strava_status = Some(("Stopped waiting for Strava.".to_string(), false));
                }
            }
            Some(UploadsJob::Disconnect(_)) => spinner(ui, "Disconnecting Strava…"),
            Some(UploadsJob::SaveSecret(_)) => spinner(ui, "Saving the client secret…"),
            Some(UploadsJob::RemoveSecret(_)) => spinner(ui, "Removing the client secret…"),
            _ => status(ui, &self.strava_status),
        }
        action
    }
}

/// `text` with a capital and a full stop.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
    format!("{}{}.", first.unwrap_or_default(), chars.as_str())
}

fn spinner(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(text);
    });
}

fn status(ui: &mut Ui, status: &Status) {
    match status {
        Some((text, true)) => {
            ui.label(error_text(ui, text));
        }
        Some((text, false)) => {
            ui.label(text);
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::SecretError;
    use crate::sync::Service;
    use crate::ui::render_check::{assert_shows, painted_text};

    fn settings(intervals: bool, strava: bool, client_id: Option<u64>) -> Settings {
        let mut settings = Settings::default();
        settings.intervals.enabled = intervals;
        settings.strava.enabled = strava;
        settings.strava.client_id = client_id;
        settings
    }

    fn texts(screen: &mut UploadsScreen) -> Vec<String> {
        painted_text(|ui| {
            screen.show(ui);
        })
    }

    #[test]
    fn the_screen_says_what_is_saved_and_how_to_set_each_service_up() {
        let mut screen = UploadsScreen::new(
            &settings(true, false, None),
            Some(Job::done(Ok(Saved {
                intervals_key: true,
                strava_secret: false,
                strava_connected: false,
            }))),
        );
        let texts = texts(&mut screen);
        for needle in [
            "Uploads",
            "intervals.icu API key",
            "Developer Settings",
            "A key is saved.",
            "No client secret saved yet.",
            "Strava isn't connected.",
            "Authorization Callback Domain to localhost",
            "strava.com/settings/api",
            "Keep intervals.icu's own Strava import off",
            "Connect works once Strava is on",
        ] {
            assert_shows(&texts, needle);
        }
    }

    #[test]
    fn strava_on_needs_a_client_id() {
        let mut screen = UploadsScreen::new(&settings(false, false, None), None);
        screen.strava_on = true;
        assert!(screen.edited().unwrap_err().contains("Client ID"));
        screen.client_id = "12a".to_string();
        assert!(screen.edited().is_err());
        screen.client_id = " 12345 ".to_string();
        assert_eq!(screen.edited(), Ok((false, true, Some(12345))));
        screen.mark_saved();
        assert_eq!(screen.saved_switches.client_id, Some(12345));
    }

    #[test]
    fn results_show_under_their_section_and_pasted_keys_never_show() {
        let mut screen = UploadsScreen::new(
            &settings(true, true, Some(12345)),
            Some(Job::done(Ok(Saved::default()))),
        );
        screen.pasted_key = "secret-key-value".to_string();
        screen.start(UploadsJob::SaveKey(Job::done(Ok(KeyCheck::Refused))));
        let shown = texts(&mut screen);
        assert_shows(&shown, "intervals.icu refused that key");
        assert!(
            !shown.iter().any(|t| t.contains("secret-key-value")),
            "{shown:?}"
        );

        screen.start(UploadsJob::SaveSecret(Job::done(Err(SyncError::Keychain(
            SecretError::Unavailable,
        )))));
        let shown = texts(&mut screen);
        assert_shows(
            &shown,
            "The client secret wasn't saved: couldn't use the keychain",
        );

        screen.start(UploadsJob::SaveSecret(Job::done(Ok(()))));
        let shown = texts(&mut screen);
        assert_shows(&shown, "A client secret is saved.");
        assert_shows(&shown, "Connect Strava");

        screen.start(UploadsJob::Connect(Job::done(Err(SyncError::Connect(
            "Strava wasn't allowed: Cancel was chosen on Strava's page".to_string(),
        )))));
        let shown = texts(&mut screen);
        assert_shows(&shown, "Strava wasn't connected: Strava wasn't allowed");

        screen.start(UploadsJob::Connect(Job::done(Ok(()))));
        let shown = texts(&mut screen);
        assert_shows(&shown, "Strava connected");
        assert_shows(&shown, "Strava is connected.");

        screen.start(UploadsJob::Disconnect(Job::done(Ok(Some(
            "couldn't reach Strava: no connection".to_string(),
        )))));
        let shown = texts(&mut screen);
        assert_shows(
            &shown,
            "Disconnected here, but Strava wasn't told (couldn't reach Strava",
        );
        assert_shows(&shown, "Strava isn't connected.");
    }

    #[test]
    fn a_keychain_that_cannot_be_read_says_so() {
        let mut screen = UploadsScreen::new(
            &settings(false, false, None),
            Some(Job::done(Err(SyncError::Keychain(
                SecretError::Unavailable,
            )))),
        );
        let shown = texts(&mut screen);
        assert_shows(
            &shown,
            "Couldn't use the keychain: this computer has no keychain the app can use.",
        );
        assert_shows(
            &shown,
            "Not known: the keychain couldn't be read (see above).",
        );
        assert!(!shown.iter().any(|t| t.contains("Checking")), "{shown:?}");
    }

    #[test]
    fn a_connect_that_could_not_start_says_why() {
        let mut screen = UploadsScreen::new(&settings(false, false, None), None);
        screen.connect_failed(&SyncError::Off(Service::Strava));
        let shown = texts(&mut screen);
        assert_shows(&shown, "Strava wasn't connected: Strava is off");
    }
}
