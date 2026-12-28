//! Inline actions and feedback for missing local commands.

use super::*;

const DOWNLOAD_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v12m-5-5 5 5 5-5M4 16v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3"/></svg>"#;

pub(super) fn command_path(kind: ProviderKind) -> String {
    let path = kind.install_relative_path();
    if cfg!(windows) {
        format!(r"$HOME\{path}")
    } else {
        format!("~/{path}")
    }
}

fn sign_in_command(kind: ProviderKind) -> String {
    let path = command_path(kind);
    #[cfg(windows)]
    let path = format!(r#"& "{path}""#);
    format!("{path}{}", kind.sign_in_args())
}

pub(super) fn install_spinner() -> impl IntoElement {
    let spin = motion();
    effect(move || {
        if reduce_motion() {
            spin.reset();
        } else {
            spin.play(MotionPreset::Spin);
        }
    });
    view()
        .mr_1()
        .bind_motion(&spin)
        .text_color(palette::brand_accent)
        .child(control_icon(REFRESH_ICON, 14.0))
}

pub(super) fn guide_button(kind: ProviderKind) -> impl IntoElement {
    let failed = signal(false);
    let label = move || {
        if failed.get() {
            tr("Copy URL", "复制网址")
        } else {
            tr("Install guide", "安装指南")
        }
    };
    Button::new(label)
        .test_id(format!("agent-guide-{}", kind.as_str()))
        .accessibility_label(move || format!("{} {}", kind.display_name(), label()))
        .tone(ButtonTone::Ghost)
        .size(ControlSize::Sm)
        .on_press(move || {
            spawn(async move {
                if failed.get_untracked() {
                    failed.set(
                        set_clipboard_text(kind.install_guide()).await == ClipboardWrite::Failed,
                    );
                } else {
                    failed.set(!open_url(kind.install_guide()).await);
                }
            });
        })
        .into_element()
}

pub(super) fn install_action(store: Store, kind: ProviderKind) -> AnyElement {
    if !can_install(kind) {
        return guide_button(kind).into_element();
    }
    let phase = store.install_phase(kind);
    let label = move || match phase.get() {
        InstallPhase::Installing | InstallPhase::Cancelling => tr("Cancel", "取消"),
        InstallPhase::Detecting
        | InstallPhase::Failed(InstallError::NotDetected | InstallError::Rescan) => {
            tr("Rescan", "重新扫描")
        }
        InstallPhase::Failed(_) => tr("Retry", "重试"),
        _ => tr("Install", "安装"),
    };
    Button::new(label)
        .test_id(format!("agent-install-{}", kind.as_str()))
        .accessibility_label(move || format!("{} {}", label(), kind.display_name()))
        .size(ControlSize::Sm)
        .leading(when(
            move || phase.get() == InstallPhase::Idle,
            || control_icon(DOWNLOAD_ICON, 14.0),
        ))
        .tone_fn(move || {
            if phase.get().busy() {
                ButtonTone::Ghost
            } else {
                ButtonTone::Outline
            }
        })
        .disabled(move || {
            matches!(
                phase.get(),
                InstallPhase::Cancelling | InstallPhase::Detecting
            )
        })
        .on_press(move || match phase.get_untracked() {
            InstallPhase::Installing => store.cancel_install(kind),
            _ => store.install_agent(kind),
        })
        .into_element()
        .into_element()
}

fn error_message(error: InstallError) -> String {
    match error {
        InstallError::NodeMissing => tr(
            "Install Node.js and npm, then retry or use the install guide.",
            "未找到 Node.js 或 npm，请安装后重试，或查看安装指南。",
        ),
        InstallError::NodeVersion => tr(
            "This package requires a different Node.js version. Check the install guide.",
            "Node.js 版本不兼容，请按安装指南更新后重试。",
        ),
        InstallError::Verification => tr(
            "The download could not be verified. Nothing was installed. Retry or use the official guide.",
            "安装包校验失败，未安装。请重试或查看官方安装指南。",
        ),
        InstallError::Network => tr(
            "Download failed. Check your connection or proxy and retry.",
            "下载失败，请检查网络或代理后重试。",
        ),
        InstallError::Permission => tr(
            "Check write permissions for your user directory or install manually.",
            "请检查用户目录的写入权限，或按指南手动安装。",
        ),
        InstallError::Conflict => tr(
            "A file already exists at the install location. Check the command path.",
            "安装位置已有同名文件，未覆盖。请检查启动命令路径。",
        ),
        InstallError::NotDetected => tr(
            "Installed but not detected. Expand the row and enter the full command path.",
            "已安装但未检测到，请展开此行填写完整的启动命令路径。",
        ),
        InstallError::Rescan => tr(
            "Could not verify installation. Check the Peno service and rescan.",
            "无法确认安装结果，请检查 Peno 后台服务并重新扫描。",
        ),
        InstallError::Failed => tr(
            "Could not install the command. Retry or follow the install guide.",
            "命令行工具安装失败，请重试或查看安装指南。",
        ),
    }
}

pub(super) fn install_feedback(
    store: Store,
    kind: ProviderKind,
    available: impl Fn() -> bool + Copy + 'static,
    custom: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let phase = store.install_phase(kind);
    let key = kind.as_str();
    view()
        .w_full()
        .child(when(
            move || !available() && matches!(phase.get(), InstallPhase::Failed(_)),
            move || {
                view()
                    .w_full()
                    .pl_10()
                    .pb_2()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        text(move || match phase.get() {
                            InstallPhase::Failed(error) => error_message(error),
                            _ => String::new(),
                        })
                        .test_id(&format!("agent-install-error-{key}"))
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .role(AccessibilityRole::Alert)
                        .accessibility_live_region(|| nsh_core::LiveRegion::Assertive)
                        .text_color(move || theme().destructive),
                    )
                    .child(guide_button(kind))
            },
        ))
        .child(when(
            move || available() && !custom() && phase.get() == InstallPhase::Installed,
            move || {
                let copied = signal(false);
                let command = sign_in_command(kind);
                let copy = command.clone();
                view()
                    .w_full()
                    .pl_10()
                    .pb_2()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        text(move || format!("{} {command}", crate::i18n::sign_in_instructions()))
                            .test_id(&format!("agent-login-{key}"))
                            .flex_1()
                            .min_w_0()
                            .select_text()
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(
                        Button::new(move || {
                            if copied.get() {
                                tr("Copied", "已复制")
                            } else {
                                tr("Copy command", "复制命令")
                            }
                        })
                        .size(ControlSize::Sm)
                        .tone(ButtonTone::Outline)
                        .on_press(move || {
                            let value = copy.clone();
                            spawn(async move {
                                copied
                                    .set(set_clipboard_text(value).await != ClipboardWrite::Failed);
                            });
                        })
                        .into_element(),
                    )
                    .child(
                        IconButton::new(
                            format!("agent-login-dismiss-{key}"),
                            move || tr("Dismiss sign-in instructions", "关闭登录提示"),
                            control_icon(CLOSE_ICON, 14.0),
                        )
                        .size(ControlSize::Sm)
                        .on_press(move || phase.set(InstallPhase::Idle))
                        .into_element(),
                    )
            },
        ))
}
