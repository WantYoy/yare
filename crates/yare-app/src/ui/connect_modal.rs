use egui::{Align2, Color32, CornerRadius, RichText, Stroke, Window};
use yare_remote::{
    AuthConfig, ConnectCredentials, HostKeyDecision, HostProfile, MachineInfo,
    normalize_relay_http_url,
};

use crate::state::{ConnectModalState, ConnectMode};
use crate::ui::theme;

pub enum ConnectModalAction {
    ConnectSsh {
        profile: HostProfile,
        credentials: ConnectCredentials,
    },
    SaveProfile(HostProfile),
    DeleteSavedProfile(usize),
    ReloadSshConfig,
    FetchRelayMachines {
        relay_url: String,
        token: String,
        remember_token: bool,
    },
    ConnectRelay {
        relay_url: String,
        token: String,
        remember_token: bool,
        machine: MachineInfo,
        override_root: String,
    },
}

pub fn show_connect_modal(
    ctx: &egui::Context,
    state: &mut ConnectModalState,
    saved_hosts: &[HostProfile],
    ssh_config_hosts: &[HostProfile],
) -> Option<ConnectModalAction> {
    // Dedicated host-key verification dialog on top when Direct SSH sees a new/changed host key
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
                        .color(theme::accent_red()),
                    );
                } else {
                    ui.label(
                        RichText::new("First connection to this remote host. Verify its fingerprint:")
                            .color(theme::text_secondary()),
                    );
                }
                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(theme::bg_editor())
                    .stroke(Stroke::new(1.0, theme::border_subtle()))
                    .corner_radius(CornerRadius::same(4))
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
                                .color(theme::accent_cyan()),
                        );
                    });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if !prompt.key_changed
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Trust & Save to known_hosts")
                                        .color(Color32::WHITE),
                                )
                                .fill(theme::accent_remote()),
                            )
                            .clicked()
                    {
                        decision = Some(HostKeyDecision::AcceptAndTrust);
                    }
                    if ui.button("Accept Once").clicked() {
                        decision = Some(HostKeyDecision::AcceptOnce);
                    }
                    if ui
                        .button(RichText::new("Reject").color(theme::accent_red()))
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

    Window::new("Connect to Remote Host")
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .fixed_size(egui::vec2(740.0, 480.0))
        .open(&mut keep_open)
        .show(ctx, |ui| {
            // Mode Switcher Bar
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui
                    .selectable_label(
                        state.mode == ConnectMode::DirectSsh,
                        RichText::new("  Direct SSH (Public IP)  ").size(13.0),
                    )
                    .clicked()
                {
                    state.mode = ConnectMode::DirectSsh;
                }
                if ui
                    .selectable_label(
                        state.mode == ConnectMode::RelayTunnel,
                        RichText::new("  P2P Direct / Relay (No Public IP / NAT)  ").size(13.0),
                    )
                    .clicked()
                {
                    state.mode = ConnectMode::RelayTunnel;
                }
            });
            ui.separator();

            match state.mode {
                ConnectMode::DirectSsh => {
                    action = show_ssh_tab(ui, state, saved_hosts, ssh_config_hosts);
                }
                ConnectMode::RelayTunnel => {
                    action = show_relay_tab(ui, state);
                }
            }
        });

    if !keep_open {
        state.open = false;
    }

    action
}

fn show_ssh_tab(
    ui: &mut egui::Ui,
    state: &mut ConnectModalState,
    saved_hosts: &[HostProfile],
    ssh_config_hosts: &[HostProfile],
) -> Option<ConnectModalAction> {
    let mut action = None;

    ui.label(
        RichText::new(
            "All code stays in RAM and on the remote Linux host — zero local cache or temp mirrors.",
        )
        .size(12.0)
        .color(theme::text_secondary()),
    );
    ui.add_space(8.0);

    ui.columns(2, |cols| {
        // Left column: Saved hosts & ~/.ssh/config hosts
        cols[0].group(|ui| {
            ui.set_min_height(370.0);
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
                .max_height(325.0)
                .show(ui, |ui| {
                    if saved_hosts.is_empty() {
                        ui.label(
                            RichText::new("No saved profiles yet.")
                                .size(12.0)
                                .color(theme::text_muted()),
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
                                        egui::vec2(265.0, 36.0),
                                        egui::Button::new(RichText::new(label).size(12.0)),
                                    )
                                    .clicked()
                                {
                                    load_profile_into_form(state, host);
                                }
                                if ui
                                    .small_button(RichText::new("X").color(theme::accent_red()))
                                    .on_hover_text("Delete saved profile")
                                    .clicked()
                                {
                                    action = Some(ConnectModalAction::DeleteSavedProfile(idx));
                                }
                            });
                        }
                    }

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("From ~/.ssh/config (read-only)")
                            .strong()
                            .color(theme::text_secondary()),
                    );
                    ui.separator();

                    if ssh_config_hosts.is_empty() {
                        ui.label(
                            RichText::new("No concrete Host entries found in ~/.ssh/config.")
                                .size(11.5)
                                .color(theme::text_muted()),
                        );
                    } else {
                        for host in ssh_config_hosts {
                            let label = format!(
                                "{}  ({}@{}:{})",
                                host.name, host.username, host.host, host.port
                            );
                            if ui
                                .add_sized(
                                    egui::vec2(300.0, 26.0),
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
            ui.set_min_height(370.0);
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
                            .desired_width(220.0),
                    );
                    ui.end_row();

                    ui.label("Host:");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.form.host)
                            .hint_text("IP or hostname")
                            .desired_width(220.0),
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
                            .desired_width(220.0),
                    );
                    ui.end_row();

                    ui.label("Remote Dir:");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.form.default_dir)
                            .hint_text("optional (default: $HOME)")
                            .desired_width(220.0),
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
                                .desired_width(220.0),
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
                                .desired_width(220.0),
                        );
                        ui.end_row();

                        ui.label("Passphrase:");
                        ui.add(
                            egui::TextEdit::singleline(&mut state.passphrase_buf)
                                .password(true)
                                .hint_text("optional (memory-only)")
                                .desired_width(220.0),
                        );
                        ui.end_row();
                    }
                });

            if let Some(err) = &state.error {
                ui.add_space(6.0);
                ui.label(RichText::new(err).size(12.0).color(theme::accent_red()));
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
                .fill(theme::accent_blue());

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
                    action = Some(ConnectModalAction::ConnectSsh {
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

    action
}

fn show_relay_tab(
    ui: &mut egui::Ui,
    state: &mut ConnectModalState,
) -> Option<ConnectModalAction> {
    let mut action = None;

    ui.label(
        RichText::new(
            "Connect to NAT / no-public-IP cloud PCs through yare-relay with X25519 + ChaCha20-Poly1305 E2E encryption (no sshd required).",
        )
        .size(12.0)
        .color(theme::text_secondary()),
    );
    ui.add_space(8.0);

    egui::Grid::new("relay_connect_grid")
        .num_columns(3)
        .spacing([10.0, 6.0])
        .show(ui, |ui| {
            ui.label("Relay URL:");
            ui.add(
                egui::TextEdit::singleline(&mut state.relay_url)
                    .hint_text("ws://47.120.50.190/yare-relay")
                    .desired_width(360.0),
            );
            let can_fetch = !state.fetching_machines
                && !state.relay_url.trim().is_empty()
                && !state.relay_token.trim().is_empty();
            if ui
                .add_enabled(
                    can_fetch,
                    egui::Button::new(
                        RichText::new(if state.fetching_machines {
                            "Refreshing..."
                        } else {
                            "Fetch Online Cloud PCs"
                        })
                        .color(Color32::WHITE),
                    )
                    .fill(theme::accent_blue()),
                )
                .clicked()
            {
                action = Some(ConnectModalAction::FetchRelayMachines {
                    relay_url: state.relay_url.trim().to_string(),
                    token: state.relay_token.trim().to_string(),
                    remember_token: state.remember_relay_token,
                });
            }
            ui.end_row();

            ui.label("Relay Token:");
            ui.add(
                egui::TextEdit::singleline(&mut state.relay_token)
                    .password(true)
                    .hint_text("YARE_RELAY_TOKEN")
                    .desired_width(360.0),
            );
            ui.checkbox(&mut state.remember_relay_token, "Remember in config.toml");
            ui.end_row();

            ui.label("Remote Dir:");
            ui.add(
                egui::TextEdit::singleline(&mut state.relay_override_root)
                    .hint_text("optional (default: agent's --root / $HOME)")
                    .desired_width(360.0),
            );
            ui.label(
                RichText::new("E2EE enabled")
                    .size(11.5)
                    .color(theme::accent_green()),
            );
            ui.end_row();
        });

    if let Some(err) = &state.relay_error {
        ui.add_space(4.0);
        ui.label(RichText::new(err).size(12.0).color(theme::accent_red()));
    }

    ui.add_space(8.0);
    ui.group(|ui| {
        ui.set_min_width(ui.available_width());
        ui.set_min_height(180.0);
        ui.label(
            RichText::new(format!(
                "Online Cloud Computers ({})",
                state.relay_machines.len()
            ))
            .strong(),
        );
        ui.separator();

        egui::ScrollArea::vertical()
            .max_height(145.0)
            .show(ui, |ui| {
                if state.relay_machines.is_empty() {
                    ui.label(
                        RichText::new(
                            "No online cloud computers listed yet. Click 'Fetch Online Cloud PCs' after starting yare-agent on your cloud computer.",
                        )
                        .size(12.0)
                        .color(theme::text_muted()),
                    );
                } else {
                    for machine in &state.relay_machines {
                        egui::Frame::new()
                            .fill(theme::bg_editor())
                            .stroke(Stroke::new(1.0, theme::border_subtle()))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (dot_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(8.0, 8.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(
                                        dot_rect.center(),
                                        4.0,
                                        theme::accent_green(),
                                    );
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(&machine.name)
                                                .strong()
                                                .size(13.0)
                                                .color(theme::text_primary()),
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{}/{}  ·  host: {}  ·  root: {}",
                                                machine.os,
                                                machine.arch,
                                                machine.hostname,
                                                machine.default_root
                                            ))
                                            .size(11.5)
                                            .color(theme::text_secondary()),
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add_enabled(
                                                    !state.connecting,
                                                    egui::Button::new(
                                                        RichText::new(if state.connecting {
                                                            "Connecting..."
                                                        } else {
                                                            "Connect"
                                                        })
                                                        .color(Color32::WHITE),
                                                    )
                                                    .fill(theme::accent_remote()),
                                                )
                                                .clicked()
                                            {
                                                action = Some(ConnectModalAction::ConnectRelay {
                                                    relay_url: state.relay_url.trim().to_string(),
                                                    token: state.relay_token.trim().to_string(),
                                                    remember_token: state.remember_relay_token,
                                                    machine: machine.clone(),
                                                    override_root: state
                                                        .relay_override_root
                                                        .trim()
                                                        .to_string(),
                                                });
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(4.0);
                    }
                }
            });
    });

    ui.add_space(6.0);
    let http_base = if state.relay_url.trim().is_empty() {
        "http://<RELAY_HOST>/yare-relay".to_string()
    } else {
        normalize_relay_http_url(&state.relay_url)
    };
    let onboarding_cmd = format!(
        "curl -fsSL {http_base}/install.sh | sh -s -- --token <YOUR_TOKEN> --name my-cloud-pc"
    );

    egui::Frame::new()
        .fill(theme::bg_editor())
        .stroke(Stroke::new(1.0, theme::border_subtle()))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Run on any Linux cloud PC (no public IP / no sshd):")
                        .size(11.5)
                        .color(theme::text_secondary()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Copy Command").clicked() {
                        ui.ctx().copy_text(onboarding_cmd.clone());
                    }
                });
            });
            ui.label(
                RichText::new(&onboarding_cmd)
                    .monospace()
                    .size(11.5)
                    .color(theme::accent_cyan()),
            );
        });

    action
}

fn load_profile_into_form(state: &mut ConnectModalState, profile: &HostProfile) {
    state.form = profile.clone();
    state.auth_is_password = matches!(profile.auth, AuthConfig::AskPassword);
    state.password_buf.clear();
    state.passphrase_buf.clear();
    state.error = None;
}
