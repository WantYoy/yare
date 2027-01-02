use gpui::{
    AnyElement, App, ClipboardItem, Entity, FontWeight, Hsla, IntoElement, MouseButton,
    ParentElement, Styled, div, prelude::*, px,
};
use gpui_component::Sizable as _;
use gpui_component::input::Input;
use yare_remote::{
    AuthConfig, ConnectCredentials, HostKeyDecision, HostProfile, load_ssh_config_hosts,
    normalize_relay_http_url, save_config,
};
use yare_workbench::state::ConnectMode;

use crate::inputs::InputRegistry;
use crate::model::WorkbenchModel;
use crate::theme::GpuiPalette;

pub fn render_connect_overlays(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Vec<AnyElement> {
    let mut out = Vec::new();
    if let Some(modal) = render_connect_modal(model, inputs, pal, cx) {
        out.push(modal);
    }
    if let Some(hk) = render_host_key_dialog(model, pal, cx) {
        out.push(hk);
    }
    out
}

fn render_host_key_dialog(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let prompt = st.wb.connect_modal.pending_host_key.as_ref()?;
    let key_changed = prompt.key_changed;
    let host_port = format!("Host: {}:{}", prompt.host, prompt.port);
    let algo = format!("Algorithm: {}", prompt.algorithm);
    let fp = format!("SHA256: {}", prompt.fingerprint);
    let mono = st.font_family.clone();

    let send_decision = |decision: HostKeyDecision| {
        let m = model.clone();
        move |_: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut App| {
            cx.stop_propagation();
            m.update(cx, |st, cx| {
                if let Some(p) = st.wb.connect_modal.pending_host_key.take() {
                    let _ = p.responder.send(decision);
                }
                cx.notify();
            });
        }
    };

    Some(
        div()
            .id("yare_host_key_backdrop")
            .absolute()
            .inset_0()
            .bg(Hsla::black().opacity(0.55))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(500.0))
                    .p(px(18.0))
                    .rounded(px(6.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(if key_changed {
                        pal.accent_red
                    } else {
                        pal.border_strong
                    })
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if key_changed {
                                pal.accent_red
                            } else {
                                pal.text_bright
                            })
                            .child(if key_changed {
                                "WARNING: Remote Host Key Changed!"
                            } else {
                                "Verify Remote SSH Host Key"
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(if key_changed {
                                pal.accent_red
                            } else {
                                pal.text_secondary
                            })
                            .child(if key_changed {
                                "The host key for this server does NOT match ~/.ssh/known_hosts. This could indicate a server reinstall or a MITM attack."
                            } else {
                                "First connection to this remote host. Verify its fingerprint:"
                            }),
                    )
                    .child(
                        div()
                            .w_full()
                            .p(px(10.0))
                            .rounded(px(4.0))
                            .bg(pal.bg_editor)
                            .border_1()
                            .border_color(pal.border_subtle)
                            .font_family(mono)
                            .text_size(px(11.5))
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(div().text_color(pal.text_primary).child(host_port))
                            .child(div().text_color(pal.text_primary).child(algo))
                            .child(div().text_color(pal.accent_cyan).child(fp)),
                    )
                    .child(
                        div()
                            .mt(px(4.0))
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(px(8.0))
                            .when(!key_changed, |el| {
                                el.child(
                                    div()
                                        .id("hk_trust")
                                        .px(px(12.0))
                                        .py(px(5.0))
                                        .rounded(px(4.0))
                                        .bg(pal.accent_remote)
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(pal.text_on_accent)
                                        .child("Trust & Save to known_hosts")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            send_decision(HostKeyDecision::AcceptAndTrust),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .id("hk_once")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(pal.bg_chrome)
                                    .border_1()
                                    .border_color(pal.border_strong)
                                    .hover(move |s| s.bg(pal.bg_hover))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.text_primary)
                                    .child("Accept Once")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        send_decision(HostKeyDecision::AcceptOnce),
                                    ),
                            )
                            .child(
                                div()
                                    .id("hk_reject")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(pal.bg_chrome)
                                    .border_1()
                                    .border_color(pal.border_strong)
                                    .hover(move |s| s.bg(pal.bg_hover))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.accent_red)
                                    .child("Reject")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        send_decision(HostKeyDecision::Reject),
                                    ),
                            ),
                    ),
            )
            .into_any_element(),
    )
}

fn render_connect_modal(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    if !st.wb.connect_modal.open {
        return None;
    }

    let mode = st.wb.connect_modal.mode;
    let m_bg = model.clone();
    let m_close = model.clone();
    let m_ssh = model.clone();
    let m_relay = model.clone();

    let body: AnyElement = match mode {
        ConnectMode::DirectSsh => render_ssh_tab(model, inputs, pal, cx),
        ConnectMode::RelayTunnel => render_relay_tab(model, inputs, pal, cx),
    };

    Some(
        div()
            .id("yare_connect_backdrop")
            .absolute()
            .inset_0()
            .bg(Hsla::black().opacity(0.45))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m_bg.update(cx, |st, cx| {
                    st.wb.connect_modal.open = false;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w(px(760.0))
                    .max_w(px(900.0))
                    .h(px(520.0))
                    .p(px(16.0))
                    .rounded(px(6.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    // Header
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(pal.text_bright)
                                    .child("Connect to Remote Host"),
                            )
                            .child(
                                div()
                                    .id("conn_close")
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                                    .cursor_pointer()
                                    .text_size(px(14.0))
                                    .text_color(pal.text_secondary)
                                    .child("×")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_close.update(cx, |st, cx| {
                                            st.wb.connect_modal.open = false;
                                            cx.notify();
                                        });
                                    }),
                            ),
                    )
                    // Mode switcher
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .pb(px(8.0))
                            .border_b_1()
                            .border_color(pal.border_subtle)
                            .child(
                                div()
                                    .id("conn_mode_ssh")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .bg(if mode == ConnectMode::DirectSsh {
                                        pal.bg_list_active
                                    } else {
                                        pal.bg_chrome
                                    })
                                    .text_size(px(12.0))
                                    .text_color(if mode == ConnectMode::DirectSsh {
                                        pal.text_bright
                                    } else {
                                        pal.text_secondary
                                    })
                                    .child("Direct SSH (Public IP)")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_ssh.update(cx, |st, cx| {
                                            st.wb.connect_modal.mode = ConnectMode::DirectSsh;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .id("conn_mode_relay")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .bg(if mode == ConnectMode::RelayTunnel {
                                        pal.bg_list_active
                                    } else {
                                        pal.bg_chrome
                                    })
                                    .text_size(px(12.0))
                                    .text_color(if mode == ConnectMode::RelayTunnel {
                                        pal.text_bright
                                    } else {
                                        pal.text_secondary
                                    })
                                    .child("P2P Direct / Relay (No Public IP / NAT)")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_relay.update(cx, |st, cx| {
                                            st.wb.connect_modal.mode = ConnectMode::RelayTunnel;
                                            cx.notify();
                                        });
                                    }),
                            ),
                    )
                    // Body
                    .child(div().flex_1().w_full().min_h_0().flex().child(body)),
            )
            .into_any_element(),
    )
}

fn render_ssh_tab(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> AnyElement {
    let st = model.read(cx);
    let saved_hosts = st.wb.config.hosts.clone();
    let ssh_config_hosts = st.wb.ssh_config_hosts.clone();
    let auth_is_password = st.wb.connect_modal.auth_is_password;
    let connecting = st.wb.connect_modal.connecting;
    let error = st.wb.connect_modal.error.clone();
    let can_connect = !connecting
        && !st.wb.connect_modal.form.host.trim().is_empty()
        && !st.wb.connect_modal.form.username.trim().is_empty();
    let can_save = !st.wb.connect_modal.form.host.trim().is_empty();

    let saved_rows: Vec<AnyElement> = saved_hosts
        .iter()
        .enumerate()
        .map(|(idx, host)| {
            let label = format!(
                "{}  ({}@{}:{})",
                host.display_label(),
                host.username,
                host.host,
                host.port
            );
            let host_clone = host.clone();
            let m_load = model.clone();
            let m_del = model.clone();
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .id(("ssh_saved_host", idx))
                        .flex_1()
                        .min_w_0()
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .bg(pal.bg_chrome)
                        .border_1()
                        .border_color(pal.border_subtle)
                        .hover(move |s| s.bg(pal.bg_hover))
                        .cursor_pointer()
                        .overflow_hidden()
                        .text_size(px(11.5))
                        .text_color(pal.text_primary)
                        .child(label)
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_load.update(cx, |st, cx| {
                                load_profile_into_form(st, &host_clone);
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .id(("ssh_saved_del", idx))
                        .px(px(6.0))
                        .py(px(4.0))
                        .rounded(px(3.0))
                        .hover(move |s| s.bg(pal.bg_hover))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .text_color(pal.accent_red)
                        .child("×")
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_del.update(cx, |st, cx| {
                                if idx < st.wb.config.hosts.len() {
                                    st.wb.config.hosts.remove(idx);
                                    let _ = save_config(&st.wb.config);
                                }
                                cx.notify();
                            });
                        }),
                )
                .into_any_element()
        })
        .collect();

    let cfg_rows: Vec<AnyElement> = ssh_config_hosts
        .iter()
        .enumerate()
        .map(|(idx, host)| {
            let label = format!("{}  ({}@{}:{})", host.name, host.username, host.host, host.port);
            let host_clone = host.clone();
            let m_load = model.clone();
            div()
                .id(("ssh_cfg_host", idx))
                .w_full()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .bg(pal.bg_chrome)
                .border_1()
                .border_color(pal.border_subtle)
                .hover(move |s| s.bg(pal.bg_hover))
                .cursor_pointer()
                .overflow_hidden()
                .text_size(px(11.5))
                .text_color(pal.text_primary)
                .child(label)
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m_load.update(cx, |st, cx| {
                        load_profile_into_form(st, &host_clone);
                        cx.notify();
                    });
                })
                .into_any_element()
        })
        .collect();

    let m_reload = model.clone();
    let m_auth_key = model.clone();
    let m_auth_pw = model.clone();
    let m_conn = model.clone();
    let m_save = model.clone();

    let field_row = |label: &'static str, input: &Entity<gpui_component::input::InputState>| {
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .w(px(82.0))
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(pal.text_secondary)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(Input::new(input).xsmall()))
    };

    div()
        .flex_1()
        .w_full()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(pal.text_secondary)
                .child("All code stays in RAM and on the remote Linux host — zero local cache or temp mirrors."),
        )
        .child(
            div()
                .flex_1()
                .w_full()
                .min_h_0()
                .flex()
                .flex_row()
                .gap(px(12.0))
                // Left column: Saved Hosts + ~/.ssh/config
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .p(px(10.0))
                        .rounded(px(4.0))
                        .bg(pal.bg_editor)
                        .border_1()
                        .border_color(pal.border_subtle)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(pal.text_bright)
                                        .child("Saved Hosts"),
                                )
                                .child(
                                    div()
                                        .id("ssh_reload_cfg")
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(3.0))
                                        .bg(pal.bg_elevated)
                                        .hover(move |s| s.bg(pal.bg_hover))
                                        .cursor_pointer()
                                        .text_size(px(10.5))
                                        .text_color(pal.text_secondary)
                                        .child("Reload ~/.ssh/config")
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            m_reload.update(cx, |st, cx| {
                                                st.wb.ssh_config_hosts = load_ssh_config_hosts();
                                                let n = st.wb.ssh_config_hosts.len();
                                                st.wb.show_toast(
                                                    format!("Loaded {n} host(s) from ~/.ssh/config"),
                                                    false,
                                                );
                                                cx.notify();
                                            });
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .id("ssh_hosts_scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .children(if saved_rows.is_empty() {
                                    vec![
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(pal.text_muted)
                                            .child("No saved profiles yet.")
                                            .into_any_element(),
                                    ]
                                } else {
                                    saved_rows
                                })
                                .child(
                                    div()
                                        .mt(px(8.0))
                                        .pt(px(6.0))
                                        .border_t_1()
                                        .border_color(pal.border_subtle)
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(pal.text_secondary)
                                        .child("From ~/.ssh/config (read-only)"),
                                )
                                .children(if cfg_rows.is_empty() {
                                    vec![
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(pal.text_muted)
                                            .child("No concrete Host entries found in ~/.ssh/config.")
                                            .into_any_element(),
                                    ]
                                } else {
                                    cfg_rows
                                }),
                        ),
                )
                // Right column: Host Configuration Form
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .p(px(10.0))
                        .rounded(px(4.0))
                        .bg(pal.bg_editor)
                        .border_1()
                        .border_color(pal.border_subtle)
                        .flex()
                        .flex_col()
                        .gap(px(7.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.text_bright)
                                .child("Host Configuration"),
                        )
                        .child(field_row("Alias:", &inputs.ssh_alias))
                        .child(field_row("Host:", &inputs.ssh_host))
                        .child(field_row("Port:", &inputs.ssh_port))
                        .child(field_row("Username:", &inputs.ssh_user))
                        .child(field_row("Remote Dir:", &inputs.ssh_dir))
                        // Auth selector
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .w(px(82.0))
                                        .flex_none()
                                        .text_size(px(11.5))
                                        .text_color(pal.text_secondary)
                                        .child("Auth:"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id("ssh_auth_key")
                                                .px(px(8.0))
                                                .py(px(2.5))
                                                .rounded(px(3.0))
                                                .bg(if !auth_is_password {
                                                    pal.bg_list_active
                                                } else {
                                                    pal.bg_elevated
                                                })
                                                .cursor_pointer()
                                                .text_size(px(11.5))
                                                .text_color(pal.text_primary)
                                                .child("SSH Key")
                                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                    m_auth_key.update(cx, |st, cx| {
                                                        st.wb.connect_modal.auth_is_password = false;
                                                        if !matches!(
                                                            st.wb.connect_modal.form.auth,
                                                            AuthConfig::KeyFile { .. }
                                                        ) {
                                                            st.wb.connect_modal.form.auth =
                                                                AuthConfig::default();
                                                        }
                                                        cx.notify();
                                                    });
                                                }),
                                        )
                                        .child(
                                            div()
                                                .id("ssh_auth_pw")
                                                .px(px(8.0))
                                                .py(px(2.5))
                                                .rounded(px(3.0))
                                                .bg(if auth_is_password {
                                                    pal.bg_list_active
                                                } else {
                                                    pal.bg_elevated
                                                })
                                                .cursor_pointer()
                                                .text_size(px(11.5))
                                                .text_color(pal.text_primary)
                                                .child("Password")
                                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                    m_auth_pw.update(cx, |st, cx| {
                                                        st.wb.connect_modal.auth_is_password = true;
                                                        st.wb.connect_modal.form.auth =
                                                            AuthConfig::AskPassword;
                                                        cx.notify();
                                                    });
                                                }),
                                        ),
                                ),
                        )
                        .when(auth_is_password, |el| {
                            el.child(field_row("Password:", &inputs.ssh_password))
                        })
                        .when(!auth_is_password, |el| {
                            el.child(field_row("Key File:", &inputs.ssh_key_file))
                                .child(field_row("Passphrase:", &inputs.ssh_passphrase))
                        })
                        .when_some(error, |el, err| {
                            el.child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(pal.accent_red)
                                    .child(err),
                            )
                        })
                        .child(
                            div()
                                .mt_auto()
                                .flex()
                                .flex_row()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("ssh_connect_btn")
                                        .px(px(14.0))
                                        .py(px(5.0))
                                        .rounded(px(4.0))
                                        .bg(if can_connect {
                                            pal.accent_blue
                                        } else {
                                            pal.bg_chrome
                                        })
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(if can_connect {
                                            pal.text_on_accent
                                        } else {
                                            pal.text_muted
                                        })
                                        .child(if connecting {
                                            "Connecting..."
                                        } else {
                                            "Connect"
                                        })
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            if can_connect {
                                                m_conn.update(cx, |st, cx| {
                                                    let mut profile =
                                                        st.wb.connect_modal.form.clone();
                                                    profile.from_ssh_config = false;
                                                    if st.wb.connect_modal.auth_is_password {
                                                        profile.auth = AuthConfig::AskPassword;
                                                    }
                                                    let credentials = ConnectCredentials {
                                                        password: if st
                                                            .wb
                                                            .connect_modal
                                                            .auth_is_password
                                                        {
                                                            Some(
                                                                st.wb
                                                                    .connect_modal
                                                                    .password_buf
                                                                    .clone(),
                                                            )
                                                        } else {
                                                            None
                                                        },
                                                        key_passphrase: if !st
                                                            .wb
                                                            .connect_modal
                                                            .auth_is_password
                                                            && !st
                                                                .wb
                                                                .connect_modal
                                                                .passphrase_buf
                                                                .is_empty()
                                                        {
                                                            Some(
                                                                st.wb
                                                                    .connect_modal
                                                                    .passphrase_buf
                                                                    .clone(),
                                                            )
                                                        } else {
                                                            None
                                                        },
                                                    };
                                                    st.wb.start_connect(profile, credentials);
                                                    cx.notify();
                                                });
                                            }
                                        }),
                                )
                                .child(
                                    div()
                                        .id("ssh_save_btn")
                                        .px(px(12.0))
                                        .py(px(5.0))
                                        .rounded(px(4.0))
                                        .bg(pal.bg_elevated)
                                        .border_1()
                                        .border_color(pal.border_strong)
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(if can_save {
                                            pal.text_primary
                                        } else {
                                            pal.text_muted
                                        })
                                        .child("Save Host")
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            if can_save {
                                                m_save.update(cx, |st, cx| {
                                                    let mut profile =
                                                        st.wb.connect_modal.form.clone();
                                                    profile.from_ssh_config = false;
                                                    if st.wb.connect_modal.auth_is_password {
                                                        profile.auth = AuthConfig::AskPassword;
                                                    }
                                                    if let Some(existing) = st
                                                        .wb
                                                        .config
                                                        .hosts
                                                        .iter_mut()
                                                        .find(|h| {
                                                            h.display_label()
                                                                == profile.display_label()
                                                        })
                                                    {
                                                        *existing = profile;
                                                    } else {
                                                        st.wb.config.hosts.push(profile);
                                                    }
                                                    match save_config(&st.wb.config) {
                                                        Ok(()) => st.wb.show_toast(
                                                            "Host profile saved to config.toml",
                                                            false,
                                                        ),
                                                        Err(e) => st.wb.show_toast(
                                                            format!("Failed to save config: {e}"),
                                                            true,
                                                        ),
                                                    }
                                                    cx.notify();
                                                });
                                            }
                                        }),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

fn render_relay_tab(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> AnyElement {
    let st = model.read(cx);
    let cm = &st.wb.connect_modal;
    let fetching = cm.fetching_machines;
    let connecting = cm.connecting;
    let remember = cm.remember_relay_token;
    let relay_err = cm.relay_error.clone();
    let machines = cm.relay_machines.clone();
    let can_fetch = !fetching && !cm.relay_url.trim().is_empty() && !cm.relay_token.trim().is_empty();
    let http_base = if cm.relay_url.trim().is_empty() {
        "http://<RELAY_HOST>/yare-relay".to_string()
    } else {
        normalize_relay_http_url(&cm.relay_url)
    };
    let onboarding_cmd = format!(
        "curl -fsSL {http_base}/install.sh | sh -s -- --token <YOUR_TOKEN> --name my-cloud-pc"
    );
    let mono = st.font_family.clone();

    let m_fetch = model.clone();
    let m_rem = model.clone();
    let cmd_copy = onboarding_cmd.clone();

    let machine_cards: Vec<AnyElement> = machines
        .iter()
        .enumerate()
        .map(|(i, machine)| {
            let m_conn = model.clone();
            let mach = machine.clone();
            div()
                .w_full()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(4.0))
                .bg(pal.bg_elevated)
                .border_1()
                .border_color(pal.border_subtle)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded_full()
                                .bg(pal.accent_green),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(pal.text_primary)
                                        .child(machine.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(pal.text_secondary)
                                        .child(format!(
                                            "{}/{}  ·  host: {}  ·  root: {}",
                                            machine.os,
                                            machine.arch,
                                            machine.hostname,
                                            machine.default_root
                                        )),
                                ),
                        ),
                )
                .child(
                    div()
                        .id(("relay_connect_mach", i))
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .bg(if connecting {
                            pal.bg_chrome
                        } else {
                            pal.accent_remote
                        })
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(pal.text_on_accent)
                        .child(if connecting {
                            "Connecting..."
                        } else {
                            "Connect"
                        })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            if !connecting {
                                m_conn.update(cx, |st, cx| {
                                    let url = st.wb.connect_modal.relay_url.trim().to_string();
                                    let tok = st.wb.connect_modal.relay_token.trim().to_string();
                                    let rem = st.wb.connect_modal.remember_relay_token;
                                    let root = st
                                        .wb
                                        .connect_modal
                                        .relay_override_root
                                        .trim()
                                        .to_string();
                                    st.wb.start_connect_relay(url, tok, rem, mach.clone(), root);
                                    cx.notify();
                                });
                            }
                        }),
                )
                .into_any_element()
        })
        .collect();

    div()
        .flex_1()
        .w_full()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(pal.text_secondary)
                .child("Connect to NAT / no-public-IP cloud PCs through yare-relay with X25519 + ChaCha20-Poly1305 E2E encryption (no sshd required)."),
        )
        // Row 1: Relay URL + Fetch
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(86.0))
                        .flex_none()
                        .text_size(px(11.5))
                        .text_color(pal.text_secondary)
                        .child("Relay URL:"),
                )
                .child(div().flex_1().min_w_0().child(Input::new(&inputs.relay_url).xsmall()))
                .child(
                    div()
                        .id("relay_fetch_btn")
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .bg(if can_fetch {
                            pal.accent_blue
                        } else {
                            pal.bg_chrome
                        })
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(if can_fetch {
                            pal.text_on_accent
                        } else {
                            pal.text_muted
                        })
                        .child(if fetching {
                            "Refreshing..."
                        } else {
                            "Fetch Online Cloud PCs"
                        })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            if can_fetch {
                                m_fetch.update(cx, |st, cx| {
                                    let url = st.wb.connect_modal.relay_url.trim().to_string();
                                    let tok = st.wb.connect_modal.relay_token.trim().to_string();
                                    let rem = st.wb.connect_modal.remember_relay_token;
                                    st.wb.fetch_relay_machines(url, tok, rem);
                                    cx.notify();
                                });
                            }
                        }),
                ),
        )
        // Row 2: Relay Token + Remember
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(86.0))
                        .flex_none()
                        .text_size(px(11.5))
                        .text_color(pal.text_secondary)
                        .child("Relay Token:"),
                )
                .child(div().flex_1().min_w_0().child(Input::new(&inputs.relay_token).xsmall()))
                .child(
                    div()
                        .id("relay_remember")
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.5))
                        .text_color(pal.text_primary)
                        .child(if remember { "☑" } else { "☐" })
                        .child("Remember in config.toml")
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_rem.update(cx, |st, cx| {
                                st.wb.connect_modal.remember_relay_token =
                                    !st.wb.connect_modal.remember_relay_token;
                                cx.notify();
                            });
                        }),
                ),
        )
        // Row 3: Remote Dir + E2EE indicator
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(86.0))
                        .flex_none()
                        .text_size(px(11.5))
                        .text_color(pal.text_secondary)
                        .child("Remote Dir:"),
                )
                .child(div().flex_1().min_w_0().child(Input::new(&inputs.relay_dir).xsmall()))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(pal.accent_green)
                        .child("● E2EE enabled"),
                ),
        )
        .when_some(relay_err, |el, err| {
            el.child(div().text_size(px(11.5)).text_color(pal.accent_red).child(err))
        })
        // Online Cloud Computers list
        .child(
            div()
                .flex_1()
                .w_full()
                .min_h_0()
                .p(px(10.0))
                .rounded(px(4.0))
                .bg(pal.bg_editor)
                .border_1()
                .border_color(pal.border_subtle)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.text_bright)
                        .child(format!("Online Cloud Computers ({})", machines.len())),
                )
                .child(
                    div()
                        .id("relay_machines_scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .children(if machine_cards.is_empty() {
                            vec![
                                div()
                                    .text_size(px(11.5))
                                    .text_color(pal.text_muted)
                                    .child("No online cloud computers listed yet. Click 'Fetch Online Cloud PCs' after starting yare-agent on your cloud computer.")
                                    .into_any_element(),
                            ]
                        } else {
                            machine_cards
                        }),
                ),
        )
        // Onboarding command box
        .child(
            div()
                .w_full()
                .p(px(8.0))
                .rounded(px(4.0))
                .bg(pal.bg_editor)
                .border_1()
                .border_color(pal.border_subtle)
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(pal.text_secondary)
                                .child("Run on any Linux cloud PC (no public IP / no sshd):"),
                        )
                        .child(
                            div()
                                .id("relay_copy_cmd")
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .bg(pal.bg_elevated)
                                .hover(move |s| s.bg(pal.bg_hover))
                                .cursor_pointer()
                                .text_size(px(10.5))
                                .text_color(pal.text_primary)
                                .child("Copy Command")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        cmd_copy.clone(),
                                    ));
                                }),
                        ),
                )
                .child(
                    div()
                        .font_family(mono)
                        .text_size(px(11.0))
                        .text_color(pal.accent_cyan)
                        .child(onboarding_cmd),
                ),
        )
        .into_any_element()
}

fn load_profile_into_form(st: &mut WorkbenchModel, profile: &HostProfile) {
    st.wb.connect_modal.form = profile.clone();
    st.wb.connect_modal.auth_is_password = matches!(profile.auth, AuthConfig::AskPassword);
    st.wb.connect_modal.password_buf.clear();
    st.wb.connect_modal.passphrase_buf.clear();
    st.wb.connect_modal.error = None;
    st.ssh_port_text = profile.port.to_string();
    st.last_ssh_port_synced = profile.port;
}
