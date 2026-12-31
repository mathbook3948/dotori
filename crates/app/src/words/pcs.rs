use crate::identity::Particle;
use crate::identity::followed;

/// Strings of the other PCs card and the PC list.
#[derive(Debug)]
pub(crate) struct Pcs {
    pub(crate) title: &'static str,
    pub(crate) name_title: &'static str,
    pub(crate) name_hint: &'static str,
    pub(crate) reach_title: &'static str,
    /// What a Tailscale address is called beside it.
    pub(crate) tailscale_route: &'static str,
    /// What an address on the local network is called beside it.
    pub(crate) local_route: &'static str,
    pub(crate) web_title: &'static str,
    pub(crate) web_address: &'static str,
    /// Under the address for browsers when it is one on the local network.
    pub(crate) web_unsafe: &'static str,
    /// Under the switch for browsers while the page is not open yet.
    pub(crate) web_waiting: &'static str,
    /// Under the switch for browsers when the port could not be opened.
    pub(crate) web_failed: &'static str,
    /// Under the switch for browsers when this PC has no address to open.
    pub(crate) web_nowhere: &'static str,
    /// What a code is for: another PC or the phone app, or a browser.
    pub(crate) for_app: &'static str,
    pub(crate) for_browser: &'static str,
    pub(crate) make_invite: &'static str,
    /// Under an open code: where it goes and how long it stays open, given the minutes left.
    pub(crate) invite_left: fn(u64) -> String,
    /// Under an open link for a browser, given the minutes left.
    pub(crate) link_left: fn(u64) -> String,
    pub(crate) cancel_invite: &'static str,
    /// Once the PC of the given name joined with the code.
    pub(crate) joined: fn(&str) -> String,
    /// Under a code that carries no address, since none was found.
    pub(crate) invite_without_address: &'static str,
    pub(crate) linked_section: &'static str,
    pub(crate) this_pc_section: &'static str,
    pub(crate) no_devices: &'static str,
    /// The names of the linked devices table's columns, and the tooltip of its remove button.
    pub(crate) device_column: &'static str,
    pub(crate) state_column: &'static str,
    pub(crate) remove: &'static str,
    pub(crate) connected: &'static str,
    /// A PC's state when it is reached only through the PC of the given name.
    pub(crate) connected_through: fn(&str) -> String,
    /// A PC's state when it dropped the given number of seconds ago.
    pub(crate) dropped: fn(u64) -> String,
    pub(crate) never_connected: &'static str,
    /// A PC's state when it runs another version and so does not link.
    pub(crate) other_version: &'static str,
}

pub(crate) const KOREAN: Pcs = Pcs {
    title: "기기",
    name_title: "이름",
    name_hint: "다른 PC에 이 이름으로 표시돼요",
    reach_title: "다른 PC의 연결 허용",
    tailscale_route: "Tailscale",
    local_route: "같은 네트워크",
    web_title: "브라우저의 연결 허용",
    web_address: "브라우저 주소",
    web_unsafe: "같은 Wi-Fi에 있는 사람이 연결을 가로챌 수 있어요",
    web_waiting: "페이지를 준비하고 있어요",
    web_failed: "다른 프로그램이 같은 포트를 쓰고 있어서 열지 못했어요",
    web_nowhere: "네트워크에 연결되어 있지 않아요",
    for_app: "PC, 앱",
    for_browser: "브라우저",
    make_invite: "새 기기 연결",
    invite_left: |minutes| {
        format!(
            "새 PC의 시작 화면에 붙여 넣거나 휴대폰으로 QR 코드를 스캔해 주세요. {minutes}분 동안 한 번만 사용할 수 있어요."
        )
    },
    link_left: |minutes| format!("{minutes}분 동안 한 번만 사용할 수 있어요"),
    cancel_invite: "연결 취소",
    joined: |name| format!("{} 연결했어요", followed(name, Particle::With)),
    invite_without_address: "주소 없이 만들었어요. 새 PC에서 이 PC의 주소와 포트를 함께 입력해 주세요.",
    linked_section: "연결된 기기",
    this_pc_section: "이 PC",
    no_devices: "아직 연결된 기기가 없어요",
    device_column: "기기",
    state_column: "상태",
    remove: "연결 해제",
    connected: "연결돼 있어요",
    connected_through: |name| format!("{} 거쳐 연결돼 있어요", followed(name, Particle::Object)),
    dropped: |passed| match passed {
        0..60 => String::from("방금 끊겼어요"),
        60..3600 => format!("{}분 전에 끊겼어요", passed / 60),
        3600..86400 => format!("{}시간 전에 끊겼어요", passed / 3600),
        _ => format!("{}일 전에 끊겼어요", passed / 86400),
    },
    never_connected: "아직 연결한 적이 없어요",
    other_version: "버전이 달라 연결할 수 없어요",
};

pub(crate) const ENGLISH: Pcs = Pcs {
    title: "Devices",
    name_title: "Name",
    name_hint: "Your other PCs see this name.",
    reach_title: "Allow connections from other PCs",
    tailscale_route: "Tailscale",
    local_route: "Local network",
    web_title: "Allow connections from browsers",
    web_address: "Browser address",
    web_unsafe: "Someone on the same Wi-Fi could intercept the connection.",
    web_waiting: "Getting the page ready.",
    web_failed: "Another program is using the same port, so the page couldn’t open.",
    web_nowhere: "This PC isn’t connected to a network.",
    for_app: "PC, app",
    for_browser: "Browser",
    make_invite: "Connect a new device",
    invite_left: |minutes| {
        let unit = if minutes == 1 { "minute" } else { "minutes" };
        format!(
            "Paste it on the new PC's start screen, or scan the QR code with your phone. It works once, for the next {minutes} {unit}."
        )
    },
    link_left: |minutes| {
        let unit = if minutes == 1 { "minute" } else { "minutes" };
        format!("Works once, for the next {minutes} {unit}.")
    },
    cancel_invite: "Cancel",
    joined: |name| format!("Connected to {name}."),
    invite_without_address: "Created without an address. Enter this PC's address and port on the new PC.",
    linked_section: "Connected devices",
    this_pc_section: "This PC",
    no_devices: "No devices connected yet",
    device_column: "Device",
    state_column: "Status",
    remove: "Disconnect",
    connected: "Connected",
    connected_through: |name| format!("Connected through {name}"),
    dropped: |passed| {
        let (count, unit) = match passed {
            0..60 => return String::from("Disconnected just now"),
            60..3600 => (passed / 60, "minute"),
            3600..86400 => (passed / 3600, "hour"),
            _ => (passed / 86400, "day"),
        };
        let plural = if count == 1 { "" } else { "s" };
        format!("Disconnected {count} {unit}{plural} ago")
    },
    never_connected: "Not connected yet",
    other_version: "Can't connect, different version",
};
