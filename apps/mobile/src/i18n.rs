use crate::probe::{
    Failure,
    app::{Problem, Status, ToolStatus},
};

pub fn pairings_locked() -> &'static str {
    tr(
        "Saved desktops are unavailable. Unlock your phone and reopen the app.",
        "暂时无法读取已配对的电脑。请解锁手机后重新打开应用。",
    )
}

pub fn notifications(permission: nsh_core::notifications::NotificationPermission) -> &'static str {
    use nsh_core::notifications::NotificationPermission::*;
    match permission {
        Granted => tr("Allowed", "已允许"),
        Denied => tr("Off", "已关闭"),
        Default => tr("Not set", "未设置"),
        _ => tr("Unavailable", "不可用"),
    }
}

pub fn notification_help(
    permission: nsh_core::notifications::NotificationPermission,
) -> &'static str {
    use nsh_core::notifications::NotificationPermission::*;
    match permission {
        Granted => tr(
            "Get alerts when an agent needs a decision.",
            "智能体需要审批时，你会收到通知。",
        ),
        Default | Denied => tr(
            "Enable notifications to see approval requests.",
            "开启通知，以便及时处理审批请求。",
        ),
        _ => tr(
            "Notifications are unavailable on this device.",
            "此设备暂不支持通知。",
        ),
    }
}

pub fn push_status(supported: Option<bool>, registered: bool, direct_only: bool) -> &'static str {
    if direct_only {
        return tr(
            "LAN-only pairing has no background notifications. Pair through a relay to enable push.",
            "仅局域网配对不支持后台推送。通过中继重新配对后可开启通知。",
        );
    }
    match supported {
        None => tr(
            "Connect to check background notifications.",
            "连接后可查看后台通知状态。",
        ),
        Some(false) => tr(
            "This relay does not support background notifications. Reopen the app to sync.",
            "此中继不支持后台通知。重新打开应用即可同步。",
        ),
        Some(true) if registered => tr("Registered for background updates.", "已注册后台推送。"),
        Some(true) => tr(
            "Relay supports push. This device is not registered yet.",
            "中继支持推送，当前设备尚未注册。",
        ),
    }
}

pub fn slash_title() -> &'static str {
    tr("Commands and skills", "命令和技能")
}

pub fn skills_title() -> &'static str {
    tr("Skills", "技能")
}

pub fn dismiss_skills() -> &'static str {
    tr(
        "Close command and skill suggestions",
        "关闭命令和技能候选列表",
    )
}

pub fn skills_status(loading: bool, empty: bool) -> &'static str {
    if loading {
        tr("Loading commands and skills…", "正在加载命令和技能…")
    } else if empty {
        tr("No commands or skills available.", "暂无可用命令或技能。")
    } else {
        tr("No matching commands or skills.", "没有匹配的命令或技能。")
    }
}

pub fn skipped_files() -> &'static str {
    tr(
        "Skipped duplicate, empty, invalid or oversized files (10 MiB each).",
        "已跳过重复、空白、无效或超过 10 MiB 的文件。",
    )
}

pub fn attachment_action(name: &str, image: bool) -> String {
    let action = if image {
        tr("Preview image", "预览图片")
    } else {
        tr("File details", "文件详情")
    };
    format!("{action} {name}")
}

pub fn remove_file(name: &str) -> String {
    if chinese() {
        format!("移除附件 {name}")
    } else {
        format!("Remove attachment {name}")
    }
}

pub fn upload_status(percent: usize) -> String {
    if percent == 100 {
        return tr("Waiting for desktop confirmation…", "等待桌面端确认…").into();
    }
    if chinese() {
        format!("正在发送附件 {percent}%")
    } else {
        format!("Sending attachments {percent}%")
    }
}

pub fn invitation_error(ticket: &str) -> &'static str {
    if ticket.trim().is_empty() {
        tr(
            "Paste a pairing code from your desktop first.",
            "请先粘贴桌面端的配对码。",
        )
    } else {
        tr(
            "Paste the complete pairing code starting with peno://pair? from your desktop.",
            "请粘贴以 peno://pair? 开头的完整配对码。",
        )
    }
}

pub fn link_error(error: Failure) -> &'static str {
    match error {
        Failure::Invitation => tr(
            "Pairing code expired, already used, removed, or from another relay. Generate a new pairing code.",
            "配对码已过期、已使用、配对已被移除或来自其他中继。请核对中继后重新生成配对码。",
        ),
        Failure::Timeout => tr(
            "Connection timed out. Generate a new pairing code.",
            "连接超时，请重新生成配对码。",
        ),
        Failure::Mismatch | Failure::Protocol => tr(
            "Could not verify this desktop. Check the address and pairing code.",
            "无法验证桌面端，请检查中继地址和配对码。",
        ),
        Failure::Transport | Failure::Cancelled => tr(
            "Disconnected. Check the desktop and relay, then use a new pairing code.",
            "连接已断开，请检查桌面端和中继，使用新配对码重新连接。",
        ),
        Failure::Tls => tr("Relay TLS verification failed", "中继证书校验失败"),
        Failure::RateLimited => tr(
            "Relay rate limit reached. Try again in a minute.",
            "中继已限流，请稍等一分钟再试。",
        ),
        Failure::PeerOffline => tr(
            "The desktop app is offline. Open the desktop app and retry.",
            "桌面端不在线，请打开桌面端应用后重试。",
        ),
        _ => tr(
            "Could not connect through this relay. Check the pairing code and try again.",
            "无法通过此中继连接，请核对配对码后重试。",
        ),
    }
}

pub fn approval_title(tool: &str) -> String {
    if peno_chat_presentation::tool_action(tool) == peno_chat_presentation::ToolAction::Run {
        return tr("Allow this command?", "允许执行此命令？").to_owned();
    }
    let title = tr("Allow this action?", "允许此操作？");
    if tool.is_empty() {
        title.to_owned()
    } else {
        format!("{title} · {tool}")
    }
}

pub fn rename() -> &'static str {
    tr("Rename", "重命名")
}

pub fn archive() -> &'static str {
    tr("Archive", "归档")
}

pub fn delete() -> &'static str {
    tr("Delete", "删除")
}

pub fn archive_session_message(title: &str, desktop: &str) -> String {
    if chinese() {
        format!("“{title}”将从“{desktop}”的活跃会话列表中移除。")
    } else {
        format!("“{title}” will leave the active session list on {desktop}.")
    }
}

pub fn delete_session_message(title: &str, desktop: &str) -> String {
    if chinese() {
        format!("将从“{desktop}”和这部手机上删除“{title}”。此操作无法撤销。")
    } else {
        format!("Remove “{title}” from {desktop} and this phone. This can’t be undone.")
    }
}

pub fn direct_reconnect_reason(error: Failure, dropped: bool) -> &'static str {
    if dropped {
        return match error {
            Failure::Transport => tr("LAN direct connection was lost", "局域网直连已断开"),
            Failure::Timeout => tr("LAN direct connection timed out", "局域网直连超时"),
            Failure::Invitation | Failure::Mismatch | Failure::Protocol | Failure::Cancelled => {
                tr("Connection lost", "连接已断开")
            }
            other => reconnect_reason(other, true),
        };
    }
    match error {
        Failure::Transport | Failure::Address => tr(
            "Cannot reach this desktop on the local network. Check you are on the same Wi-Fi and LAN access is on.",
            "无法在局域网内连接桌面端。请确认处于同一网络，且桌面端已开启局域网访问。",
        ),
        Failure::Timeout => tr(
            "LAN direct connection timed out. Check you are on the same network.",
            "局域网直连超时，请确认与桌面端处于同一网络。",
        ),
        Failure::PeerOffline => tr(
            "Desktop is offline on the local network",
            "桌面端在局域网内不在线",
        ),
        Failure::RateLimited => tr(
            "LAN pairing attempts are rate limited",
            "局域网配对尝试已限流",
        ),
        Failure::Rejected => tr(
            "Desktop rejected the LAN connection",
            "桌面端拒绝了局域网连接",
        ),
        other => reconnect_reason(other, false),
    }
}

pub fn direct_link_error(error: Failure) -> &'static str {
    match error {
        Failure::Transport | Failure::Timeout | Failure::Address | Failure::PeerOffline => tr(
            "Could not reach this desktop on the local network. Check you are on the same Wi-Fi and LAN access is on.",
            "无法通过局域网连接桌面端。请确认处于同一网络，且桌面端已开启局域网访问。",
        ),
        other => link_error(other),
    }
}

pub fn reconnect_reason(error: Failure, dropped: bool) -> &'static str {
    if dropped {
        return match error {
            Failure::PeerOffline => tr("Desktop app went offline", "桌面端已离线"),
            Failure::Transport => tr("Connection to the relay was lost", "与中继的连接已断开"),
            Failure::Tls => tr("Relay TLS verification failed", "中继证书校验失败"),
            Failure::Address => tr("Invalid relay address", "中继地址无效"),
            Failure::Timeout => tr("Connection timed out", "连接超时"),
            Failure::RateLimited => tr("Relay rate limit reached", "中继已限流"),
            Failure::Rejected => tr("Relay rejected the connection", "中继拒绝了连接"),
            Failure::Invitation | Failure::Mismatch | Failure::Protocol | Failure::Cancelled => {
                tr("Connection lost", "连接已断开")
            }
        };
    }
    match error {
        Failure::PeerOffline => tr(
            "Relay connected, waiting for the desktop app to come online",
            "已连接中继，等待桌面端上线",
        ),
        Failure::Transport => tr("Cannot reach the relay", "无法连接中继"),
        Failure::Tls => tr("Relay TLS verification failed", "中继证书校验失败"),
        Failure::Address => tr("Invalid relay address", "中继地址无效"),
        Failure::Timeout => tr("Relay connection timed out", "连接中继超时"),
        Failure::RateLimited => tr("Relay rate limit reached", "中继已限流，请稍后重试"),
        Failure::Rejected => tr("Relay rejected this device", "中继拒绝了此设备"),
        Failure::Invitation => tr(
            "Pairing expired or was removed on the desktop",
            "配对已过期，或已在桌面端移除",
        ),
        Failure::Mismatch | Failure::Protocol => {
            tr("Could not verify this desktop", "无法验证桌面端")
        }
        Failure::Cancelled => tr("Cancelled", "已取消"),
    }
}

pub fn reconnect_progress(attempt: u32, retry_ms: u64) -> String {
    if attempt == 0 {
        return String::new();
    }
    if retry_ms == 0 {
        return if chinese() {
            format!("第 {attempt} 次尝试 · 正在重试…")
        } else {
            format!("Attempt {attempt} · retrying…")
        };
    }
    let seconds = retry_ms.div_ceil(1000).max(1);
    if chinese() {
        format!("第 {attempt} 次尝试 · 约 {seconds} 秒后重试")
    } else {
        format!("Attempt {attempt} · retrying in {seconds}s")
    }
}

pub fn resume_error(error: Failure) -> &'static str {
    match error {
        Failure::Invitation => tr(
            "This pairing was removed or expired. Generate a new pairing code on the desktop and pair again.",
            "此配对已失效，桌面端可能已断开或移除了配对。请在桌面端重新生成配对码并重新配对。",
        ),
        Failure::Mismatch | Failure::Protocol => tr(
            "Could not verify this desktop. Pair again with a new pairing code.",
            "无法验证桌面端，请使用新的配对码重新配对。",
        ),
        other => link_error(other),
    }
}

pub fn loading_workspaces() -> &'static str {
    tr("Loading workspaces…", "正在加载工作区…")
}

pub fn workspace_disclosure(expanded: bool) -> &'static str {
    if expanded {
        tr("Hide sessions", "收起会话")
    } else {
        tr("Show sessions", "展开会话")
    }
}

pub fn workspace_unavailable() -> &'static str {
    tr(
        "Workspace unavailable. Choose another workspace.",
        "工作区不可用，请选择其他工作区。",
    )
}

pub fn empty_folders() -> &'static str {
    tr(
        "Open a folder in the desktop app to see it here.",
        "在电脑端打开文件夹后，就能在这里看到它。",
    )
}

pub fn empty_folders_title() -> &'static str {
    tr("No workspaces yet", "还没有工作区")
}

pub fn queued_title(count: usize) -> String {
    format!("{} · {count}", tr("Queued for next turn", "排队等待发送"))
}

pub fn queued_hint() -> &'static str {
    tr("Won't interrupt the current reply", "不会打断当前回复")
}

pub fn queued_paused_hint() -> &'static str {
    tr("Queue paused after stopping", "已停止，队列已暂停")
}

pub fn queued_edit() -> &'static str {
    tr("Edit", "编辑")
}

pub fn queued_edit_accessibility() -> &'static str {
    tr("Edit queued message", "编辑排队消息")
}

pub fn queued_send_now() -> &'static str {
    tr("Send now", "立即发送")
}

pub fn queued_send_now_accessibility() -> &'static str {
    tr("Send queued message now", "立即发送排队消息")
}

pub fn queued_steer_now() -> &'static str {
    tr("Steer now", "立即插入")
}

pub fn queued_steer_accessibility() -> &'static str {
    tr(
        "Send queued message into the current turn",
        "把排队消息插入当前回合",
    )
}

pub fn queued_interrupt_steer() -> &'static str {
    tr("Interrupt & steer", "中断并插入")
}

pub fn queued_interrupt_steer_accessibility() -> &'static str {
    tr(
        "Interrupt current reply and send queued message",
        "中断当前回复并发送排队消息",
    )
}

pub fn queued_steering() -> &'static str {
    tr("Steering…", "插入中…")
}

pub fn queued_attachments(count: usize) -> String {
    if chinese() {
        format!("{count} 个附件")
    } else if count == 1 {
        "1 attachment".to_owned()
    } else {
        format!("{count} attachments")
    }
}

pub fn queued_remove() -> &'static str {
    tr("Remove", "取消排队")
}

pub fn queued_remove_accessibility() -> &'static str {
    tr("Remove from queue", "取消排队")
}

pub fn queued_resume() -> &'static str {
    tr("Resume", "继续")
}

pub fn invite_valid() -> &'static str {
    tr("Pairing code valid", "配对码有效")
}

pub fn connect_desktop() -> &'static str {
    tr("Connect a desktop", "连接电脑")
}

pub fn pair_trust_note() -> &'static str {
    tr("End-to-end encrypted", "端到端加密")
}

pub fn pair_trust_first_note() -> &'static str {
    pair_trust_note()
}

pub fn pair_scan_primary_label() -> &'static str {
    tr("Scan pairing QR code…", "扫描配对二维码…")
}

pub fn pair_or_paste_divider() -> &'static str {
    tr("or paste a pairing code", "或粘贴配对码")
}

pub fn pair_paste_short() -> &'static str {
    tr("Paste", "粘贴")
}

pub fn pair_invite_placeholder() -> &'static str {
    tr("Pairing code", "配对码")
}

pub fn pair_desktop_hint() -> &'static str {
    tr(
        "On your computer, choose Remote connection in Peno’s sidebar.",
        "在电脑端 Peno 左侧栏选择「远程连接」。",
    )
}

pub fn pair_add_hint() -> &'static str {
    tr(
        "On the computer you want to add, choose Remote connection in Peno’s sidebar and generate a pairing code.",
        "在要添加的电脑上，从 Peno 左侧栏打开「远程连接」，生成配对码。",
    )
}

pub fn pair_valid_help() -> &'static str {
    tr(
        "Compare the codes on both devices after connecting.",
        "连接后请核对两端的验证码。",
    )
}

pub fn pair_guide_step_1() -> &'static str {
    tr(
        "Choose Generate pairing code on your computer.",
        "在电脑上选择「生成配对码」。",
    )
}

pub fn pair_guide_step_2() -> &'static str {
    tr(
        "Scan the QR code or paste the pairing code.",
        "扫描二维码或粘贴配对码。",
    )
}

pub fn pair_guide_step_3() -> &'static str {
    tr(
        "Compare both codes before connecting.",
        "核对两端的验证码，一致后再连接。",
    )
}

pub fn pair_guide_help() -> &'static str {
    tr("How to pair", "如何配对")
}

pub fn pair_sas_title() -> &'static str {
    tr("Compare codes", "核对验证码")
}

pub fn pair_sas_compare() -> &'static str {
    tr(
        "Only continue if the same code appears on your computer.",
        "请确认两端显示的验证码完全一致后再继续。",
    )
}

pub fn pair_sas_only_if_match() -> &'static str {
    tr(
        "Only confirm if both codes match.",
        "仅在两端验证码完全一致时确认。",
    )
}

pub fn pair_waiting_hint() -> &'static str {
    tr(
        "Confirm the matching code on your computer to finish pairing.",
        "请在电脑上确认验证码一致，完成配对。",
    )
}

pub fn pair_connecting_hint() -> &'static str {
    tr(
        "Setting up an encrypted connection to your computer.",
        "正在与电脑建立加密连接。",
    )
}

pub fn switch_description(next: &str, current: &str) -> String {
    if chinese() {
        format!("将连接到“{next}”。“{current}”仍会与这部手机保持配对。")
    } else {
        format!("Peno will switch to {next}. {current} will stay paired with this phone.")
    }
}

pub fn unpair_title(name: &str) -> String {
    if chinese() {
        format!("解除与“{name}”的配对？")
    } else {
        format!("Unpair {name}?")
    }
}

pub fn unpair_description() -> &'static str {
    tr(
        "This unpairs the phone and computer and removes local drafts. Desktop sessions won’t be deleted. You’ll need a new pairing code to reconnect.",
        "将解除手机与电脑的配对，并移除手机上的相关草稿。电脑上的会话不会删除。重新连接需要新的配对码。",
    )
}

pub fn open_system_settings() -> &'static str {
    tr("Open system settings", "打开系统设置")
}

pub fn voice_language_title() -> &'static str {
    tr("Voice input language", "语音识别语言")
}

pub fn pair_sas_confirm() -> &'static str {
    tr("Codes match, connect", "验证码一致，连接")
}

pub fn pair_sas_mismatch() -> &'static str {
    tr("Codes don't match", "验证码不一致")
}

pub fn scan_message(kind: &str) -> &'static str {
    match kind {
        "invalid_invite" => tr(
            "This pairing code is incomplete or unsupported. Generate a new one in Remote connection.",
            "配对码不完整或版本不支持。请在「远程连接」中重新生成配对码。",
        ),
        "no_qr" => tr(
            "No QR code found. Choose a clearer screenshot of the pairing code.",
            "未识别到二维码。请选择更清晰的配对二维码截图。",
        ),
        _ => tr(
            "Scan a new pairing QR code from Remote connection in Peno’s sidebar.",
            "请扫描电脑端 Peno「远程连接」中生成的新配对二维码。",
        ),
    }
}

pub fn scan_instructions() -> &'static str {
    tr(
        "Choose Remote connection in Peno’s sidebar, then Generate pairing code.",
        "在电脑端 Peno 左侧栏打开「远程连接」，选择「生成配对码」。",
    )
}

pub fn scan_camera_denied() -> &'static str {
    tr(
        "Allow camera access in Settings or choose a saved pairing code from Photos.",
        "在系统设置中允许使用相机，或从相册选择已保存的配对二维码。",
    )
}

pub fn scan_photos() -> &'static str {
    tr("Choose from Photos…", "从相册选择二维码…")
}

pub fn saved_desktops_hint(count: usize) -> String {
    if chinese() {
        format!("已保存 {count} 台电脑 · 点按直接切换")
    } else {
        match count {
            1 => "1 saved desktop · Tap to switch".into(),
            n => format!("{n} saved desktops · Tap to switch"),
        }
    }
}

/// Connection kind label from the invitation / pairing type:
/// official relay URL -> Official; custom relay URL -> Custom; no relay -> LAN direct.
pub fn connection_route_label(relay_url: &str) -> &'static str {
    if relay_url.is_empty() {
        tr("LAN direct", "局域网直连")
    } else if relay_url == crate::probe::OFFICIAL_URL {
        tr("Official", "官方")
    } else {
        tr("Custom", "自定义")
    }
}

pub fn new_session_empty_hint() -> &'static str {
    tr(
        "Start a session to let an agent work in this workspace.",
        "新建会话，让智能体帮你处理当前工作区的任务。",
    )
}

pub fn my_desktops() -> &'static str {
    tr("My desktops", "我的电脑")
}

pub fn about_title() -> &'static str {
    tr("About", "关于")
}

pub fn version_label(version: &str, build: Option<u64>) -> String {
    match build {
        Some(build) if chinese() => format!("版本 {version} · 构建 {build}"),
        Some(build) => format!("Version {version} · Build {build}"),
        None if chinese() => format!("版本 {version}"),
        None => format!("Version {version}"),
    }
}

pub fn check_updates() -> &'static str {
    tr("Check for updates", "检查更新")
}

pub fn check_updates_hint() -> &'static str {
    tr(
        "Download and install the latest Android build from GitHub Releases.",
        "从 GitHub Releases 下载并安装最新 Android 版本。",
    )
}

pub fn switch_desktop() -> &'static str {
    tr("Switch or add a desktop", "切换或添加电脑")
}

pub fn desktop_alias_placeholder() -> &'static str {
    tr("e.g. Studio Mac", "例如：工作室 Mac")
}

pub fn device_name_title() -> &'static str {
    tr("Device name", "设备名称")
}

pub fn device_name_label(name: &str) -> String {
    if chinese() {
        format!("设备名称：{name}")
    } else {
        format!("Device name: {name}")
    }
}

pub fn desktop_alias_label(name: &str) -> String {
    if chinese() {
        format!("电脑别名：{name}")
    } else {
        format!("Alias: {name}")
    }
}

pub fn desktop_alias_action() -> &'static str {
    tr("Alias", "别名")
}

pub fn save() -> &'static str {
    tr("Save", "保存")
}

pub fn current_desktop() -> &'static str {
    tr("Current", "当前使用")
}

pub fn default_desktop_name(id: u64) -> String {
    format!("{} {id}", tr("Desktop", "电脑"))
}

pub fn session_count(count: usize, truncated: bool) -> String {
    match (chinese(), truncated, count) {
        (true, true, _) => format!("已显示 {count} 个会话"),
        (true, false, _) => format!("{count} 个会话"),
        (false, true, 1) => "Showing 1 session".into(),
        (false, true, _) => format!("Showing {count} sessions"),
        (false, false, 1) => "1 session".into(),
        (false, false, _) => format!("{count} sessions"),
    }
}

pub fn workspace() -> &'static str {
    tr("Workspace", "工作区")
}

pub fn workspace_label(name: &str, sessions: Option<&str>) -> String {
    [Some(name), sessions]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(tr(", ", "，"))
}

pub fn no_messages() -> &'static str {
    tr("No messages yet", "暂无消息")
}

pub fn preview_unavailable() -> &'static str {
    tr("No preview available", "暂无消息预览")
}

pub fn search_sessions() -> &'static str {
    tr("Search all sessions", "搜索全部会话")
}

pub fn search_result_count(count: usize) -> String {
    match (chinese(), count) {
        (true, _) => format!("{count} 个匹配的会话"),
        (false, 1) => "1 matching session".into(),
        (false, _) => format!("{count} matching sessions"),
    }
}

pub fn search_group_count(count: usize) -> String {
    match (chinese(), count) {
        (true, _) => format!("{count} 个工作区"),
        (false, 1) => "1 workspace".into(),
        (false, _) => format!("{count} workspaces"),
    }
}

pub fn clear_search() -> &'static str {
    tr("Clear search", "清除搜索内容")
}

pub fn cancel() -> &'static str {
    tr("Cancel", "取消")
}

pub fn new_session() -> &'static str {
    tr("New session", "新建会话")
}

#[cfg(test)]
pub fn default_agent() -> &'static str {
    tr("Default", "默认")
}

pub fn agent() -> &'static str {
    tr("Agent", "智能体")
}

pub fn start_chat_with(agent: &str) -> String {
    if chinese() {
        format!("与 {agent} 开始聊天")
    } else {
        format!("Start a chat with {agent}")
    }
}

pub fn search_workspaces() -> &'static str {
    tr("Search workspaces", "搜索工作区")
}

pub fn no_matching_workspaces() -> &'static str {
    tr("No matching workspaces", "没有匹配的工作区")
}

pub fn empty_session_list(filtering: bool, can_create: bool) -> (&'static str, &'static str) {
    if filtering {
        (
            tr("No matching sessions", "没有匹配的会话"),
            tr(
                "Try a different title, agent, or workspace name.",
                "试试其他会话标题、智能体或工作区名称。",
            ),
        )
    } else {
        (
            tr("No sessions yet", "还没有会话"),
            if can_create {
                tr(
                    "Tap the plus button to start a session.",
                    "轻点右上角的加号新建会话。",
                )
            } else {
                request_error(Problem::NoAgent)
            },
        )
    }
}

pub fn session_badge_label(status: Status, writable: bool) -> Option<&'static str> {
    match status {
        Status::Idle if !writable => Some(tr("Unavailable", "不可用")),
        Status::Idle => None,
        Status::Running => Some(tr("Running", "运行中")),
        Status::Approval => Some(tr("Approval", "待审批")),
        Status::Loading => Some(tr("Loading", "加载中")),
    }
}

pub fn session_access(status: Status, writable: bool) -> &'static str {
    if !writable && status == Status::Idle {
        tr("Agent unavailable", "智能体不可用")
    } else {
        status_label(status)
    }
}

pub fn full_access_title() -> &'static str {
    tr("Enable Full access?", "开启完全访问？")
}

pub fn full_access_warning() -> &'static str {
    tr(
        "The agent can run commands and change files on your computer without asking. This also approves any pending request in this session.",
        "智能体将无需审批即可在电脑上执行命令、修改文件。此会话中等待审批的请求也会立即获准。",
    )
}

pub fn enable_full_access() -> &'static str {
    tr("Enable Full access", "开启完全访问")
}

pub fn permission_notice(mode: &str, has_modes: bool) -> Option<&'static str> {
    match mode {
        "" => None,
        "ask" if has_modes => None,
        "accept-edits" => Some(tr(
            "Auto accept edits: file changes won’t ask for approval.",
            "允许编辑：智能体修改文件时无需审批。",
        )),
        "auto" => Some(tr(
            "Auto-review: the agent can approve actions on its own.",
            "自动审批：智能体可自行批准部分操作。",
        )),
        "full-access" => None,
        _ if !has_modes => Some(tr(
            "This agent can run tools without asking for approval.",
            "此智能体可直接使用工具，无需审批。",
        )),
        _ => Some(tr(
            "Check the session permissions before sending.",
            "发送前请确认此会话的权限设置。",
        )),
    }
}

#[derive(Clone, PartialEq)]
pub struct SessionAge {
    pub compact: String,
    pub spoken: String,
}

pub fn session_age(updated_at_ms: Option<u64>, now_ms: u64) -> Option<SessionAge> {
    format_age(updated_at_ms, now_ms, chinese())
}

fn format_age(updated_at_ms: Option<u64>, now_ms: u64, zh: bool) -> Option<SessionAge> {
    let updated = updated_at_ms.filter(|&ms| ms != 0)?;
    let minutes = now_ms.saturating_sub(updated) / 60_000;
    let (count, unit, en, cn) = match minutes {
        0 => {
            return Some(SessionAge {
                compact: if zh { "刚刚" } else { "now" }.into(),
                spoken: if zh { "刚刚" } else { "just now" }.into(),
            });
        }
        1..=59 => (minutes, "m", "minute", "分钟"),
        60..=1439 => (minutes / 60, "h", "hour", "小时"),
        _ => (minutes / 1440, "d", "day", "天"),
    };
    let spoken = if zh {
        format!("{count} {cn}前")
    } else {
        let plural = if count == 1 { "" } else { "s" };
        format!("{count} {en}{plural} ago")
    };
    Some(SessionAge {
        compact: format!("{count}{unit}"),
        spoken,
    })
}

#[test]
fn session_age_formats_compact_and_spoken_times() {
    assert!(format_age(None, 100, true).is_none());
    assert!(format_age(Some(0), 100, false).is_none());
    assert_eq!(format_age(Some(101), 100, true).unwrap().compact, "刚刚");
    for (minutes, zh, compact, spoken) in [
        (0, false, "now", "just now"),
        (1, false, "1m", "1 minute ago"),
        (59, true, "59m", "59 分钟前"),
        (60, false, "1h", "1 hour ago"),
        (19 * 60, true, "19h", "19 小时前"),
        (1439, false, "23h", "23 hours ago"),
        (1440, true, "1d", "1 天前"),
        (2880, false, "2d", "2 days ago"),
    ] {
        let age = format_age(Some(1), 1 + minutes * 60_000_u64, zh).unwrap();
        assert_eq!(age.compact, compact);
        assert_eq!(age.spoken, spoken);
    }
}

pub fn status_label(status: Status) -> &'static str {
    match status {
        Status::Idle => tr("Ready", "就绪"),
        Status::Approval => tr("Approval required", "需要审批"),
        Status::Running => tr("Working…", "处理中…"),
        Status::Loading => tr("Loading history…", "正在加载历史…"),
    }
}

pub(crate) fn chinese() -> bool {
    prefers_chinese(locale_settings().languages.iter(), locale())
}

fn prefers_chinese(
    languages: impl IntoIterator<Item = nsh_core::platform::Locale>,
    fallback: nsh_core::platform::Locale,
) -> bool {
    languages
        .into_iter()
        .find(|language| matches!(language.language(), "zh" | "en"))
        .map(|language| language.language() == "zh")
        .unwrap_or_else(|| fallback.language() == "zh")
}

pub fn process_labels() -> peno_chat_presentation::ProcessLabels {
    peno_chat_presentation::ProcessLabels { chinese: chinese() }
}

#[cfg(test)]
pub fn process_disclosure(open: bool) -> &'static str {
    if open {
        tr("Collapse", "收起")
    } else {
        tr("Expand", "展开")
    }
}

#[cfg(test)]
pub fn copy_result(success: bool) -> &'static str {
    if success {
        tr("Copied", "已复制")
    } else {
        tr("Copy failed", "复制失败")
    }
}

pub fn tool_description(name: &str, label: &str, status: ToolStatus) -> String {
    let tool = tr("Tool", "工具");
    let status = process_labels().tool_status(status);
    format!("{tool} {name} — {label} ({status})")
}

pub fn request_error(error: Problem) -> &'static str {
    match error {
        Problem::Missing => tr("This session is no longer available.", "此会话已不可用。"),
        Problem::ReadOnly => tr(
            "Agent unavailable. Check that it’s installed and enabled on the desktop.",
            "智能体不可用。请在电脑上检查是否已安装并启用该智能体。",
        ),
        Problem::Busy => tr(
            "Wait for the current turn to finish before sending.",
            "请等待当前回复结束后再发送。",
        ),
        Problem::InvalidPrompt => tr(
            "Enter a message of up to 16 KiB.",
            "请输入不超过 16 KiB 的消息。",
        ),
        Problem::NoAgent => tr(
            "Install and enable an agent on the desktop to start a session.",
            "请在电脑上安装并启用智能体，再新建会话。",
        ),
        Problem::Stale => tr(
            "This approval is no longer pending.",
            "此审批请求已失效，无需再处理。",
        ),
        Problem::Unavailable => tr("This option is no longer available.", "此选项已不可用。"),
    }
}
use nsh_core::prelude::{locale, locale_settings};

pub fn tr(en: &'static str, zh: &'static str) -> &'static str {
    if chinese() { zh } else { en }
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod language_tests {
    use super::prefers_chinese;
    use nsh_core::platform::{Languages, Locale};

    #[test]
    fn follows_the_first_supported_system_language() {
        let chinese_first = Languages::parse(["zh-Hans-DE", "en-DE"]).unwrap();
        let english_first = Languages::parse(["en-DE", "zh-Hans-DE"]).unwrap();
        let region = Locale::parse("de-DE").unwrap();

        assert!(prefers_chinese(chinese_first.iter(), region));
        assert!(!prefers_chinese(english_first.iter(), region));
    }

    #[test]
    fn falls_back_to_the_locale_when_no_supported_language_is_preferred() {
        let only_german = Languages::parse(["de-DE"]).unwrap();

        assert!(prefers_chinese(
            only_german.iter(),
            Locale::parse("zh-Hans-DE").unwrap()
        ));
        assert!(!prefers_chinese(
            only_german.iter(),
            Locale::parse("en-DE").unwrap()
        ));
    }
}

pub fn usage_title() -> &'static str {
    tr("Usage", "用量")
}

pub fn usage_refresh_timeout() -> &'static str {
    tr(
        "Refresh timed out. Previous values are shown.",
        "刷新超时，暂时显示上次的用量。",
    )
}

pub fn usage_refresh_all() -> &'static str {
    tr("Refresh all usage", "刷新全部用量")
}

pub fn usage_window_label(id: &str, fallback: Option<&str>) -> String {
    match id {
        "five_hour" => tr("5-hour limit", "5 小时限额").to_owned(),
        "weekly" => tr("Weekly limit", "每周限额").to_owned(),
        "monthly" => tr("Monthly limit", "每月限额").to_owned(),
        "credits" => tr("Credits", "额度").to_owned(),
        "add_on_credits" => tr("Add-on credits", "附加额度").to_owned(),
        "shared_credits" => tr("Shared credits", "共享额度").to_owned(),
        "total_credits" => tr("Total credits", "总额度").to_owned(),
        "extra_credits" => tr("Extra credits", "额外额度").to_owned(),
        "prepaid_credits" => tr("Prepaid credits", "预付费额度").to_owned(),
        "extra_usage" => tr("Extra usage", "额外用量").to_owned(),
        "fable_weekly" => tr("Fable weekly", "Fable 每周限额").to_owned(),
        _ => fallback.unwrap_or(id).to_owned(),
    }
}

pub fn usage_percent_text(used: u8) -> String {
    let remaining = 100u8.saturating_sub(used);
    if chinese() {
        format!("已用 {used}% · 剩余 {remaining}%")
    } else {
        format!("{used}% used · {remaining}% remaining")
    }
}

pub fn usage_reset(now_ms: u64, resets_at_ms: Option<u64>) -> Option<String> {
    let reset = resets_at_ms?;
    if reset <= now_ms {
        return Some(tr("Resets soon", "即将重置").to_owned());
    }
    let seconds = (reset - now_ms) / 1000;
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let span = if days > 0 {
        if chinese() {
            format!("{days} 天 {hours} 小时")
        } else {
            format!("{days}d {hours}h")
        }
    } else if hours > 0 {
        if chinese() {
            format!("{hours} 小时 {minutes} 分钟")
        } else {
            format!("{hours}h {minutes}m")
        }
    } else if chinese() {
        format!("{} 分钟", minutes.max(1))
    } else {
        format!("{}m", minutes.max(1))
    };
    Some(format!("{} {span}", tr("Resets in", "距离重置")))
}

pub fn usage_amount(remaining: f64, limit: Option<f64>, unit: Option<&str>) -> String {
    let value = format_usage_amount(remaining);
    let Some(unit) = unit else {
        return value;
    };
    if let Some(limit) = limit {
        let limit = format_usage_amount(limit);
        return match unit {
            "credits" => format!("{value} / {limit} credits"),
            "usd" => format!("${value} / ${limit}"),
            "cny" => format!("¥{value} / ¥{limit}"),
            other => format!("{value} / {limit} {other}"),
        };
    }
    match unit {
        "credits" => format!("{value} credits"),
        "usd" => format!("${value}"),
        "cny" => format!("¥{value}"),
        "eur" => format!("€{value}"),
        other => format!("{value} {}", other.to_ascii_uppercase()),
    }
}

fn format_usage_amount(value: f64) -> String {
    if !value.is_finite() {
        return "—".to_owned();
    }
    let rounded = (value * 10_000.0).round() / 10_000.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        return format!("{}", rounded.round() as i64);
    }
    let mut text = format!("{rounded:.4}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

pub fn provider_display_name(provider: &str) -> String {
    match provider {
        "claude" => "Claude Code".to_owned(),
        "codex" => "Codex".to_owned(),
        "qoder" => "Qoder".to_owned(),
        "codebuddy" => "CodeBuddy".to_owned(),
        "antigravity" => "Antigravity".to_owned(),
        "commandcode" => "Command Code".to_owned(),
        "opencode" => "OpenCode".to_owned(),
        "dsh" => "DeepSeek Harness".to_owned(),
        _ => provider.to_owned(),
    }
}

pub fn provider_short_name(provider: &str) -> &'static str {
    match provider {
        "claude" => "Claude",
        "codex" => "Codex",
        "qoder" => "Qoder",
        "codebuddy" => "CodeBuddy",
        "antigravity" => "Antigravity",
        "commandcode" => "Command Code",
        "opencode" => "OpenCode",
        "dsh" => "DeepSeek",
        _ => "Agent",
    }
}

pub fn usage_loading_chip() -> &'static str {
    tr("Loading…", "加载中…")
}

pub fn usage_updated_label() -> &'static str {
    tr("Updated", "更新于")
}

pub fn usage_ago_label(seconds: u64) -> String {
    if seconds < 60 {
        return tr("just now", "刚刚").to_owned();
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return if chinese() {
            format!("{minutes} 分钟前")
        } else {
            format!("{minutes}m ago")
        };
    }
    let hours = minutes / 60;
    if hours < 24 {
        return if chinese() {
            format!("{hours} 小时前")
        } else {
            format!("{hours}h ago")
        };
    }
    let days = hours / 24;
    if chinese() {
        format!("{days} 天前")
    } else {
        format!("{days}d ago")
    }
}

pub fn usage_error_detail(name: &str, error: Option<&crate::probe::app::QuotaError>) -> String {
    use crate::probe::app::QuotaError::*;
    match error {
        Some(NotSignedIn) => {
            if chinese() {
                format!("电脑尚未登录 {name}。请在电脑使用 {name} CLI 登录后刷新。")
            } else {
                format!(
                    "{name} is not signed in on this computer. Sign in with the {name} CLI, then refresh."
                )
            }
        }
        Some(Unauthorized) => {
            if chinese() {
                format!("{name} 登录状态已失效，请在电脑重新登录后刷新。")
            } else {
                format!("{name} sign-in expired. Sign in again on your computer, then refresh.")
            }
        }
        Some(NoSubscription) => {
            if chinese() {
                format!("未找到此账号有效的 {name} 订阅。")
            } else {
                format!("No active {name} subscription was found for this account.")
            }
        }
        Some(UnsupportedPlan { plan_id }) => {
            if chinese() {
                format!("暂不支持此 {name} 套餐（{plan_id}）。")
            } else {
                format!("This {name} plan ({plan_id}) isn't supported yet.")
            }
        }
        Some(RateLimited { .. }) => {
            if chinese() {
                format!("{name} 暂时限制了用量查询，请稍后重试。")
            } else {
                format!("{name} is rate limiting usage checks. Try again shortly.")
            }
        }
        Some(Http { status }) => {
            if chinese() {
                format!("{name} 返回错误（HTTP {status}），请稍后重试。")
            } else {
                format!("{name} returned an error (HTTP {status}). Try again later.")
            }
        }
        Some(Timeout) => tr(
            "Usage check timed out. Try again.",
            "用量查询超时，请重试。",
        )
        .to_owned(),
        Some(Network) => {
            if chinese() {
                format!("无法连接 {name}，请检查网络后重试。")
            } else {
                format!("Couldn't reach {name}. Check your connection and try again.")
            }
        }
        _ => tr("Couldn't refresh usage.", "无法刷新用量。").to_owned(),
    }
}

#[cfg(test)]
mod tsx_locale_tests {
    #[test]
    fn tsx_locale_catalogs_are_in_sync_and_cover_every_key() {
        let en: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../locales/en.json")).unwrap();
        let zh: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../locales/zh-CN.json")).unwrap();
        assert_eq!(en.keys().collect::<Vec<_>>(), zh.keys().collect::<Vec<_>>());
        for (key, value) in &en {
            let en_text = value.as_str().unwrap_or_else(|| panic!("{key}: string"));
            let zh_text = zh[key].as_str().unwrap_or_else(|| panic!("{key}: string"));
            assert!(
                !en_text.trim().is_empty() && !zh_text.trim().is_empty(),
                "{key}"
            );
        }
        let mut seen = 0usize;
        for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/app"))
            .unwrap()
            .flatten()
        {
            let mut stack = vec![entry.path()];
            while let Some(path) = stack.pop() {
                if path.is_dir() {
                    stack.extend(std::fs::read_dir(path).unwrap().flatten().map(|e| e.path()));
                } else if matches!(
                    path.extension().and_then(|ext| ext.to_str()),
                    Some("ts" | "tsx")
                ) {
                    let source = std::fs::read_to_string(&path).unwrap();
                    for line in source.lines() {
                        for (index, _) in line.match_indices("t(\"") {
                            if line[..index]
                                .chars()
                                .next_back()
                                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
                            {
                                continue;
                            }
                            let key = line[index + 3..].split('"').next().unwrap();
                            if key.is_empty()
                                || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                            {
                                continue;
                            }
                            assert!(
                                en.contains_key(key) && zh.contains_key(key),
                                "missing key {key} in {}",
                                path.display()
                            );
                            seen += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(seen, en.len());
    }
}
