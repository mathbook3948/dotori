use crate::window::identity;
use crate::window::identity::Particle;

/// Strings of the other PCs card and the PC list.
#[derive(Debug)]
pub(crate) struct Pcs {
    pub(crate) title: &'static str,
    /// The caption under the title, which calls the assistant by its name.
    pub(crate) about: fn() -> String,
    pub(crate) name_title: &'static str,
    pub(crate) name_hint: &'static str,
    pub(crate) reach_title: &'static str,
    /// Under the reach switch while it is off.
    pub(crate) reach_about: &'static str,
    /// Under the reach switch while it is on and no address was found.
    pub(crate) reach_unknown: &'static str,
    /// What an address in `[peers]` is called beside it.
    pub(crate) set_route: &'static str,
    /// What a Tailscale address is called beside it.
    pub(crate) tailscale_route: &'static str,
    /// What an address on the local network is called beside it.
    pub(crate) local_route: &'static str,
    pub(crate) invite_title: &'static str,
    pub(crate) invite_about: &'static str,
    pub(crate) make_invite: &'static str,
    /// How long a code stays open, given the minutes left.
    pub(crate) invite_left: fn(u64) -> String,
    /// Under a code that carries no address, since none was found.
    pub(crate) invite_without_address: &'static str,
    pub(crate) linked_section: &'static str,
    pub(crate) no_pcs: &'static str,
    pub(crate) connected: &'static str,
    /// A PC's state when it dropped the given number of seconds ago.
    pub(crate) dropped: fn(u64) -> String,
    pub(crate) never_connected: &'static str,
}

pub(crate) const KOREAN: Pcs = Pcs {
    title: "기기 연결",
    about: || {
        format!(
            "다른 PC와 연결하면 어디서 말을 걸어도 같은 {} 같은 기억으로 이어져요. 주고받는 내용은 모두 암호화해요.",
            identity::called(Particle::With)
        )
    },
    name_title: "이 PC의 이름",
    name_hint: "다른 PC에는 이 이름으로 보여요.",
    reach_title: "다른 PC가 찾아오기",
    reach_about: "켜 두면 다른 PC가 이 PC로 연결해 올 수 있어요.",
    reach_unknown: "이 PC의 주소를 찾지 못했어요. 새 PC에서 주소와 포트를 직접 적어 주세요.",
    set_route: "설정한 주소",
    tailscale_route: "Tailscale",
    local_route: "같은 네트워크",
    invite_title: "연결 코드",
    invite_about: "새로 설치한 PC의 시작 화면에서 이 코드를 붙여 넣으면 이 PC와 연결돼요.",
    make_invite: "코드 만들기",
    invite_left: |minutes| format!("{minutes}분 동안 한 번만 쓸 수 있어요"),
    invite_without_address: "주소 없이 만들었어요. 새 PC에서 이 PC의 주소와 포트를 함께 적어 주세요.",
    linked_section: "연결된 PC",
    no_pcs: "아직 연결된 PC가 없어요",
    connected: "연결됨",
    dropped: |passed| match passed {
        0..60 => String::from("방금 끊김"),
        60..3600 => format!("{}분 전 끊김", passed / 60),
        3600..86400 => format!("{}시간 전 끊김", passed / 3600),
        _ => format!("{}일 전 끊김", passed / 86400),
    },
    never_connected: "아직 연결되지 않음",
};

pub(crate) const ENGLISH: Pcs = Pcs {
    title: "Devices",
    about: || {
        format!(
            "Connect your other PCs, and {} keeps the same memory wherever you talk. Everything sent between them is encrypted.",
            identity::name()
        )
    },
    name_title: "This PC's name",
    name_hint: "Your other PCs see this name.",
    reach_title: "Reachable by your other PCs",
    reach_about: "While on, your other PCs can connect to this one.",
    reach_unknown: "I couldn't find this PC's address. Enter it with the port on the new PC.",
    set_route: "Your address",
    tailscale_route: "Tailscale",
    local_route: "Local network",
    invite_title: "Connection code",
    invite_about: "Paste it on the start screen of a newly installed PC to connect it with this one.",
    make_invite: "Create code",
    invite_left: |minutes| {
        let unit = if minutes == 1 { "minute" } else { "minutes" };
        format!("Works once, for the next {minutes} {unit}")
    },
    invite_without_address: "Created without an address. Enter this PC's address and port on the new PC.",
    linked_section: "Connected PCs",
    no_pcs: "No PCs connected yet",
    connected: "Connected",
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
};
