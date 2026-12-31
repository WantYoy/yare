use egui::{Align2, Color32, RichText, Stroke, Window};
use yare_remote::{AuthConfig, ConnectCredentials, HostKeyDecision, HostProfile};

use crate::state::ConnectModalState;
use crate::ui::theme;

pub enum ConnectModalAction {
    Connect {
        profile: HostProfile,
        credentials: ConnectCredentials,
    },
    SaveProfile(HostProfile),
    DeleteSavedProfile(usize),
    ReloadSshConfig,
}

pub fn show_connect_modal(
    ctx: &egui::Context,
    state: &mut ConnectModalState,
    saved_hosts: &[HostProfile],
    ssh_config_hosts: &[HostProfile],
) -> Option<ConnectModalAction> {
    // First, if an SSH host key verification prompt is pending, render a dedicated modal on top.
    if let Some(prompt) = state.pending_host_key.take() {
        let mut decision: Option<HostKeyDecision> = None;
        let title = if prompt.key_changed {
            "WARNING: Remote Host Key Changed!"
        } else {
            "Verify Remote SSH Host Key"
        };
        Window::new(title)
            .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(false)
            .fixed_size(egui::vec2(480.0, 210.0))
            .show(ctx, |ui| {
                if prompt.key_changed {
                    ui.label(
                        RichText::new(
                            "The host key for this server does NOT match ~/.ssh/known_hosts. \
                             This could indicate a server reinstall or a MITM attack.",
                        )
                        .color(theme::ACCENT_RED),
                    );
                } else {
                    ui.label(
                        RichText::new("First connection to this remote host. Verify its fingerprint:")
                            .color(theme::TEXT_SECONDARY),
                    );
                }
                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(theme::BG_EDITOR)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(egui::CornerRadius::same(4))
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("Host: {}:{}", prompt.host, prompt.port))
                                .monospace(),
                        );
                        ui.label(
                            RichText::new(format!("Algorithm: {}", prompt.algorithm)).monospace(),
                        );
                        ui.label(
                            RichText::new(format!("SHA256: {}", prompt.fingerprint))
                                .monospace()
                                .color(theme::ACCENT_CYAN),
                        );
                    });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if !prompt.key_changed
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Trust & Save to known_hosts").color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(0x2F, 0x6B, 0x48)),
                            )
                            .clicked()
                    {
                        decision = Some(HostKeyDecision::AcceptAndTrust);
                    }
                    if ui.button("Accept Once").clicked() {
                        decision = Some(HostKeyDecision::AcceptOnce);
                    }
                    if ui
                        .button(RichText::new("Reject").color(theme::ACCENT_RED))
                        .clicked()
                    {
                        decision = Some(HostKeyDecision::Reject);
                    }
                });
            });

        if let Some(d) = decision {
            let _ = prompt.responder.send(d);
        } else {
            state.pending_host_key = Some(prompt);
        }
    }

    if !state.open {
        return None;
    }

    let mut action = None;
    let mut keep_open = state.open;

    Window::new("Connect to Remote Host (SSH)")
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .fixed_size(egui::vec2(720.0, 440.0))
        .open(&mut keep_open)
        .show(ctx, |ui| {
            ui.label(
                RichText::new(
                    "All code stays in RAM and on the remote Linux host — zero local cache or temp mirrors.",
                )
                .size(12.0)
                .color(theme::TEXT_SECONDARY),
            );
            ui.add_space(8.0);

            ui.columns(2, |cols| {
                // Left column: Saved hosts & ~/.ssh/config hosts
                cols[0].group(|ui| {
                    ui.set_min_height(355.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Saved Hosts").strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Reload ~/.ssh/config").clicked() {
                                action = Some(ConnectModalAction::ReloadSshConfig);
                            }
                        });
                    });
                    ui.separator();

                    egui::ScrollArea::vertical()
                        .max_height(315.0)
                        .show(ui, |ui| {
                            if saved_hosts.is_empty() {
                                ui.label(
                                    RichText::new("No saved profiles yet.")
                                        .size(12.0)
                                        .color(theme::TEXT_MUTED),
                                );
                            } else {
                                for (idx, host) in saved_hosts.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        let label = format!(
                                            "{}\n{}@{}:{}",
                                            host.display_label(),
                                            host.username,
                                            host.host,
                                            host.port
                                        );
                                        if ui
                                            .add_sized(
                                                egui::vec2(260.0, 36.0),
                                                egui::Button::new(
                                                    RichText::new(label).size(12.0),
                                                ),
                                            )
                                            .clicked()
                                        {
                                            load_profile_into_form(state, host);
                                        }
                                        if ui
                                            .small_button(RichText::new("X").color(theme::ACCENT_RED))
                                            .on_hover_text("Delete saved profile")
                                            .clicked()
                                        {
                                            action =
                                                Some(ConnectModalAction::DeleteSavedProfile(idx));
                                        }
                                    });
                                }
                            }

                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("From ~/.ssh/config (read-only)")
                                    .strong()
                                    .color(theme::TEXT_SECONDARY),
                            );
                            ui.separator();

                            if ssh_config_hosts.is_empty() {
                                ui.label(
                                    RichText::new("No concrete Host entries found in ~/.ssh/config.")
                                        .size(11.5)
                                        .color(theme::TEXT_MUTED),
                                );
                            } else {
                                for host in ssh_config_hosts {
                                    let label = format!(
                                        "{}  ({}@{}:{})",
                                        host.name, host.username, host.host, host.port
                                    );
                                    if ui
                                        .add_sized(
                                            egui::vec2(295.0, 26.0),
                                            egui::Button::new(RichText::new(label).size(12.0)),
                                        )
                                        .clicked()
                                    {
                                        load_profile_into_form(state, host);
                                    }
                                }
                            }
                        });
                });

                // Right column: Connection form
                cols[1].group(|ui| {
                    ui.set_min_height(355.0);
                    ui.label(RichText::new("Host Configuration").strong());
                    ui.separator();

                    egui::Grid::new("ssh_connect_form_grid")
                        .num_columns(2)
                        .spacing([10.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("Alias:");
                            ui.add(
                                egui::TextEdit::singleline(&mut state.form.name)
                                    .hint_text("e.g. prod-devbox")
                                    .desired_width(215.0),
                            );
                            ui.end_row();

                            ui.label("Host:");
                            ui.add(
                                egui::TextEdit::singleline(&mut state.form.host)
                                    .hint_text("IP or hostname")
                                    .desired_width(215.0),
                            );
                            ui.end_row();

                            ui.label("Port:");
                            let mut port_val = state.form.port;
                            if ui
                                .add(egui::DragValue::new(&mut port_val).range(1..=65535))
                                .changed()
                            {
                                state.form.port = port_val;
                            }
                            ui.end_row();

                            ui.label("Username:");
                            ui.add(
                                egui::TextEdit::singleline(&mut state.form.username)
                                    .hint_text("ubuntu / root")
                                    .desired_width(215.0),
                            );
                            ui.end_row();

                            ui.label("Remote Dir:");
                            ui.add(
                                egui::TextEdit::singleline(&mut state.form.default_dir)
                                    .hint_text("optional (default: $HOME)")
                                    .desired_width(215.0),
                            );
                            ui.end_row();

                            ui.label("Auth:");
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(!state.auth_is_password, "SSH Key")
                                    .clicked()
                                {
                                    state.auth_is_password = false;
                                    if !matches!(state.form.auth, AuthConfig::KeyFile { .. }) {
                                        state.form.auth = AuthConfig::default();
                                    }
                                }
                                if ui
                                    .selectable_label(state.auth_is_password, "Password")
                                    .clicked()
                                {
                                    state.auth_is_password = true;
                                    state.form.auth = AuthConfig::AskPassword;
                                }
                            });
                            ui.end_row();

                            if state.auth_is_password {
                                ui.label("Password:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.password_buf)
                                        .password(true)
                                        .hint_text("memory-only, never saved")
                                        .desired_width(215.0),
                                );
                                ui.end_row();
                            } else {
                                let key_path = match &mut state.form.auth {
                                    AuthConfig::KeyFile { path } => path,
                                    AuthConfig::AskPassword => {
                                        state.form.auth = AuthConfig::default();
                                        match &mut state.form.auth {
                                            AuthConfig::KeyFile { path } => path,
                                            _ => unreachable!(),
                                        }
                                    }
                                };
                                ui.label("Key File:");
                                ui.add(
                                    egui::TextEdit::singleline(key_path)
                                        .hint_text("~/.ssh/id_ed25519")
                                        .desired_width(215.0),
                                );
                                ui.end_row();

                                ui.label("Passphrase:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.passphrase_buf)
                                        .password(true)
                                        .hint_text("optional (memory-only)")
                                        .desired_width(215.0),
                                );
                                ui.end_row();
                            }
                        });

                    if let Some(err) = &state.error {
                        ui.add_space(6.0);
                        ui.label(RichText::new(err).size(12.0).color(theme::ACCENT_RED));
                    }

                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        let connect_btn = egui::Button::new(
                            RichText::new(if state.connecting {
                                "Connecting..."
                            } else {
                                "Connect"
                            })
                            .color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(0x36, 0x52, 0x8F));

                        let can_connect = !state.connecting
                            && !state.form.host.trim().is_empty()
                            && !state.form.username.trim().is_empty();

                        if ui.add_enabled(can_connect, connect_btn).clicked() {
                            let mut profile = state.form.clone();
                            profile.from_ssh_config = false;
                            if state.auth_is_password {
                                profile.auth = AuthConfig::AskPassword;
                            }
                            let credentials = ConnectCredentials {
                                password: if state.auth_is_password {
                                    Some(state.password_buf.clone())
                                } else {
                                    None
                                },
                                key_passphrase: if !state.auth_is_password
                                    && !state.passphrase_buf.is_empty()
                                {
                                    Some(state.passphrase_buf.clone())
                                } else {
                                    None
                                },
                            };
                            action = Some(ConnectModalAction::Connect {
                                profile,
                                credentials,
                            });
                        }

                        if ui
                            .add_enabled(
                                !state.form.host.trim().is_empty(),
                                egui::Button::new("Save Host"),
                            )
                            .clicked()
                        {
                            let mut profile = state.form.clone();
                            profile.from_ssh_config = false;
                            if state.auth_is_password {
                                profile.auth = AuthConfig::AskPassword;
                            }
                            action = Some(ConnectModalAction::SaveProfile(profile));
                        }
                    });
                });
            });
        });

    if !keep_open {
        state.open = false;
    }

    action
}

fn load_profile_into_form(state: &mut ConnectModalState, profile: &HostProfile) {
    state.form = profile.clone();
    state.auth_is_password = matches!(profile.auth, AuthConfig::AskPassword);
    state.password_buf.clear();
    state.passphrase_buf.clear();
    state.error = None;
}
