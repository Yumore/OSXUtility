use crate::macports_credentials::{self, CredentialError};
use crate::material_card;
use app_material::ThemeMode;
use eframe::egui;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use zeroize::{Zeroize, Zeroizing};

enum Event {
    Status(bool),
    Saved,
    Forgotten,
}

enum Notice {
    Saved,
    Forgotten,
    Error(CredentialError),
}

pub struct MacPortsCredentialsPanel {
    password: Zeroizing<String>,
    status_loaded: bool,
    has_saved_password: bool,
    pending: Option<Receiver<Result<Event, CredentialError>>>,
    notice: Option<Notice>,
}

impl Default for MacPortsCredentialsPanel {
    fn default() -> Self {
        Self {
            password: Zeroizing::new(String::new()),
            status_loaded: false,
            has_saved_password: false,
            pending: None,
            notice: None,
        }
    }
}

impl MacPortsCredentialsPanel {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        self.poll();
        if !self.status_loaded && self.pending.is_none() {
            self.start_worker(macports_credentials::status, Event::Status);
        }

        let mut save = false;
        let mut forget = false;
        let pending = self.pending.is_some();
        material_card(ui, theme, |ui| {
            ui.strong(crate::language::text(
                language,
                "macports_credentials_title",
            ));
            ui.label(crate::language::text(
                language,
                "macports_credentials_description",
            ));
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut *self.password)
                        .password(true)
                        .interactive(!pending)
                        .hint_text(crate::language::text(
                            language,
                            "macports_credentials_password_hint",
                        )),
                );
                let save_label = if self.has_saved_password {
                    "macports_credentials_update"
                } else {
                    "macports_credentials_save"
                };
                if ui
                    .add_enabled(
                        !pending && !self.password.is_empty(),
                        egui::Button::new(crate::language::text(language, save_label)),
                    )
                    .clicked()
                {
                    save = true;
                }
                if self.has_saved_password
                    && ui
                        .add_enabled(
                            !pending,
                            egui::Button::new(crate::language::text(
                                language,
                                "macports_credentials_forget",
                            )),
                        )
                        .clicked()
                {
                    forget = true;
                }
                if pending {
                    ui.spinner();
                }
            });
            if !self.status_loaded {
                ui.small(crate::language::text(
                    language,
                    "macports_credentials_checking",
                ));
            } else if self.has_saved_password {
                ui.small(crate::language::text(
                    language,
                    "macports_credentials_saved",
                ));
            }
            if let Some(notice) = &self.notice {
                let (key, is_error) = match notice {
                    Notice::Saved => ("macports_credentials_saved_notice", false),
                    Notice::Forgotten => ("macports_credentials_forgotten_notice", false),
                    Notice::Error(CredentialError::InvalidPassword) => {
                        ("macports_credentials_invalid_password", true)
                    }
                    Notice::Error(CredentialError::InvalidStoredPassword) => {
                        ("macports_credentials_invalid_saved_password", true)
                    }
                    Notice::Error(CredentialError::UserNameUnavailable) => {
                        ("macports_credentials_user_unavailable", true)
                    }
                    Notice::Error(CredentialError::Keychain) => {
                        ("macports_credentials_keychain_error", true)
                    }
                };
                if is_error {
                    ui.colored_label(app_material::error(), crate::language::text(language, key));
                } else {
                    ui.colored_label(
                        app_material::success(),
                        crate::language::text(language, key),
                    );
                }
            }
        });
        if pending {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }

        if save {
            let password = Zeroizing::new(std::mem::take(&mut *self.password));
            self.notice = None;
            self.start_worker(
                move || macports_credentials::save_password(&password).map(|()| ()),
                |_| Event::Saved,
            );
        } else if forget {
            self.password.zeroize();
            self.notice = None;
            self.start_worker(macports_credentials::forget_password, |_| Event::Forgotten);
        }
    }

    fn start_worker<T, F, M>(&mut self, operation: F, map: M)
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T, CredentialError> + Send + 'static,
        M: FnOnce(T) -> Event + Send + 'static,
    {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = operation().map(map);
            let _ = sender.send(result);
        });
        self.pending = Some(receiver);
    }

    fn poll(&mut self) {
        let Some(receiver) = &self.pending else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                self.status_loaded = true;
                self.notice = Some(Notice::Error(CredentialError::Keychain));
                return;
            }
        };
        self.pending = None;
        self.status_loaded = true;
        match result {
            Ok(Event::Status(has_password)) => {
                self.has_saved_password = has_password;
                if !has_password {
                    self.notice = None;
                }
            }
            Ok(Event::Saved) => {
                self.has_saved_password = true;
                self.notice = Some(Notice::Saved);
            }
            Ok(Event::Forgotten) => {
                self.has_saved_password = false;
                self.notice = Some(Notice::Forgotten);
            }
            Err(error) => self.notice = Some(Notice::Error(error)),
        }
    }
}
