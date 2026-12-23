use crate::identity::Particle;
use crate::identity::followed;

/// Strings `dotori join` and `dotori serve` print in the terminal of a Linux server.
#[derive(Debug)]
pub(crate) struct Server {
    /// Above the command that links a server, when dotori is started where there is no desktop.
    pub(crate) no_desktop: &'static str,
    pub(crate) not_root: &'static str,
    /// When `dotori join` runs where the owner already set dotori up.
    pub(crate) in_use: &'static str,
    /// Above the command that links a server, when none is linked yet.
    pub(crate) not_joined: &'static str,
    /// Above how the address is given beside the command.
    pub(crate) address_needed: &'static str,
    /// Once this server joined the PC of the given name.
    pub(crate) joined: fn(&str) -> String,
    pub(crate) already_joined: &'static str,
    /// Once dotori runs as a service that starts with the server.
    pub(crate) running: &'static str,
    /// Above the command that keeps dotori running once the owner logs out.
    pub(crate) lingers_not: &'static str,
    /// Above the command that lets dotori run shell commands.
    pub(crate) commands_blocked: &'static str,
    /// Above the command that installs Chrome, where the system keeps the browser dotori downloads
    /// from starting.
    pub(crate) browser_blocked: &'static str,
    /// Above the command that runs dotori by hand, when the service did not start.
    pub(crate) no_service: &'static str,
    /// When `dotori update` finds nothing newer than the given version.
    pub(crate) newest: fn(&str) -> String,
    pub(crate) fetching: fn(&str) -> String,
    /// Once the given version is in place, before the service starts again.
    pub(crate) updated: fn(&str) -> String,
    /// Above the release's address, when this server cannot take it by itself.
    pub(crate) update_by_hand: &'static str,
    /// Above the command that starts the service again, when it did not.
    pub(crate) not_restarted: &'static str,
}

pub(crate) const KOREAN: Server = Server {
    no_desktop: "화면이 없어서 창을 열 수 없어요. 서버라면 이 명령으로 이미 쓰는 PC에 연결해 보세요.",
    not_root: "root 말고 일반 계정으로 실행해 주세요. root로는 브라우저를 쓸 수 없어요.",
    in_use: "이 계정에서 이미 쓰고 있어서 다른 PC에 연결할 수 없어요",
    not_joined: "아직 연결한 PC가 없어요. 먼저 이 명령을 실행해 주세요.",
    address_needed: "코드에 주소가 없어요. 기존 PC의 주소와 포트를 함께 적어 주세요.",
    joined: |name| format!("{} 연결했어요", followed(name, Particle::With)),
    already_joined: "이미 연결돼 있어요",
    running: "이제 서버가 켜져 있는 동안 계속 실행돼요. 대화는 폰이나 다른 PC에서 해 주세요.",
    lingers_not: "로그아웃하면 멈춰요. 계속 실행하려면 이 명령을 실행해 주세요.",
    commands_blocked: "아직 셸 명령을 실행할 수 없어요. 쓰려면 이 명령을 실행해 주세요.",
    browser_blocked: "아직 브라우저를 쓸 수 없어요. 쓰려면 이 명령으로 Chrome을 설치해 주세요.",
    no_service: "서비스를 시작하지 못했어요. 직접 실행하려면 이 명령을 써 보세요.",
    newest: |version| format!("이미 최신 버전이에요 ({version})"),
    fetching: |version| format!("새 버전을 받고 있어요 ({version})"),
    updated: |version| format!("새 버전으로 업데이트했어요 ({version})"),
    update_by_hand: "이 서버에서는 업데이트하지 못했어요. 이 페이지에서 직접 받아 주세요.",
    not_restarted: "업데이트했지만 다시 시작하지 못했어요. 이 명령을 실행해 주세요.",
};

pub(crate) const ENGLISH: Server = Server {
    no_desktop: "There's no desktop to open a window on. On a server, run this command to connect it to a PC you already use.",
    not_root: "Run this as an ordinary user, not root. The browser doesn't work as root.",
    in_use: "This account is already set up, so it can't connect to another PC.",
    not_joined: "No PC is connected yet. Run this command first.",
    address_needed: "The code has no address. Add your other PC's address and port.",
    joined: |name| format!("Connected to {name}."),
    already_joined: "Already connected.",
    running: "It now runs whenever this server is on. Chat from your phone or another PC.",
    lingers_not: "It stops when you log out. To keep it running, run this command.",
    commands_blocked: "Shell commands can't run yet. To use them, run this command.",
    browser_blocked: "The browser can't run yet. To use it, install Chrome with this command.",
    no_service: "The service didn't start. To run it yourself, try this command.",
    newest: |version| format!("Already the newest version. ({version})"),
    fetching: |version| format!("Downloading the new version. ({version})"),
    updated: |version| format!("Updated to the new version. ({version})"),
    update_by_hand: "This server couldn't take the update. Download it from this page.",
    not_restarted: "Updated, but it didn't start again. Run this command.",
};
