use crate::window::identity::Particle;
use crate::window::identity::followed;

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
    /// Above the command that runs dotori by hand, when the service did not start.
    pub(crate) no_service: &'static str,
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
    no_service: "서비스를 시작하지 못했어요. 직접 실행하려면 이 명령을 써 보세요.",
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
    no_service: "The service didn't start. To run it yourself, try this command.",
};
