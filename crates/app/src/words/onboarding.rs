use dotori_connectors::sandbox::Blocked;

use crate::sandbox::Failure;
use crate::window::identity;
use crate::window::identity::Particle;
use crate::window::identity::called;

/// Strings of the onboarding window.
#[derive(Debug)]
pub(crate) struct Onboarding {
    pub(crate) key_step: &'static str,
    pub(crate) look_step: &'static str,
    pub(crate) elsewhere_step: &'static str,
    pub(crate) start: &'static str,
    pub(crate) next: &'static str,
    pub(crate) begin_chat: &'static str,
    pub(crate) back: &'static str,
    /// The greeting's first line, which names the assistant.
    pub(crate) hello: fn() -> String,
    pub(crate) ask_anything: &'static str,
    pub(crate) on_it: &'static str,
    pub(crate) schedule_ask: &'static str,
    pub(crate) web_ask: &'static str,
    pub(crate) pc_ask: &'static str,
    /// What the assistant answers to each ask on the first screen, in the same order.
    pub(crate) greet_replies: [&'static str; 3],
    pub(crate) connect_title: &'static str,
    /// What the assistant does with the key, before the link that makes one.
    pub(crate) key_use: fn() -> String,
    /// The same for an OpenAI key.
    pub(crate) openai_key_use: fn() -> String,
    pub(crate) make_key: &'static str,
    pub(crate) server_hint: &'static str,
    pub(crate) compatible: &'static str,
    pub(crate) address_label: &'static str,
    pub(crate) model_label: &'static str,
    pub(crate) key_label: &'static str,
    /// What a key field that a server may not need says while it is empty.
    pub(crate) key_optional: &'static str,
    pub(crate) key_safe: &'static str,
    pub(crate) key_refused: &'static str,
    pub(crate) no_anthropic: &'static str,
    pub(crate) no_openai: &'static str,
    pub(crate) no_server: &'static str,
    pub(crate) look_title: &'static str,
    pub(crate) look_hint: &'static str,
    pub(crate) name_label: &'static str,
    pub(crate) theme_label: &'static str,
    pub(crate) elsewhere_title: &'static str,
    /// What turning a channel on does, which names the assistant.
    pub(crate) elsewhere_hint: fn() -> String,
    pub(crate) slack_app_token: &'static str,
    pub(crate) slack_bot_token: &'static str,
    pub(crate) slack_member: &'static str,
    pub(crate) bot_token: &'static str,
    pub(crate) user_id: &'static str,
    pub(crate) join_existing: &'static str,
    pub(crate) join_title: &'static str,
    pub(crate) join_hint: &'static str,
    pub(crate) code_label: &'static str,
    /// What the address field on the join screen is called, shown only when the code did not do.
    pub(crate) pc_address_label: &'static str,
    pub(crate) address_placeholder: &'static str,
    /// The join screen's button while the code field is empty.
    pub(crate) paste_and_join: &'static str,
    /// When the join screen's button found no code on the clipboard.
    pub(crate) nothing_to_paste: &'static str,
    /// When joining stopped before the other PC answered.
    pub(crate) join_stopped: &'static str,
    pub(crate) join: &'static str,
    pub(crate) joining: &'static str,
    pub(crate) code_unreadable: &'static str,
    pub(crate) address_needed: &'static str,
    /// Why joining failed, naming the assistant the other PC runs.
    pub(crate) join_failed: fn() -> String,
    /// Why joining failed when the other PC runs another version of dotori.
    pub(crate) join_other_version: &'static str,
    /// What went wrong on this PC after the other one took the code, given the error.
    pub(crate) join_here_failed: fn(&str) -> String,
    /// The line after joining the PC of the given name, while its settings are on the way.
    pub(crate) joined: fn(&str) -> String,
    /// The line once the settings and keys came from the PC of the given name.
    pub(crate) received: fn(&str) -> String,
    pub(crate) receiving: &'static str,
    pub(crate) set_up_here: &'static str,
    pub(crate) sandbox_step: &'static str,
    pub(crate) sandbox_title: &'static str,
    pub(crate) sandbox_hidden: &'static str,
    /// Beside what the sandbox hides from the commands.
    pub(crate) sandbox_hides: &'static str,
    pub(crate) sandbox_open: &'static str,
    /// Beside what the commands still use.
    pub(crate) sandbox_keeps: &'static str,
    /// Under the sandbox step when setting it up shows an admin prompt.
    pub(crate) sandbox_admin: &'static str,
    /// While that prompt waits for the owner.
    pub(crate) sandbox_allow: &'static str,
    pub(crate) sandbox_checking: &'static str,
    pub(crate) sandbox_install: &'static str,
    pub(crate) sandbox_later: &'static str,
    pub(crate) sandbox_on: &'static str,
    pub(crate) sandbox_failed: &'static str,
    /// Why setting the sandbox up failed.
    pub(crate) sandbox_failure: fn(Failure) -> String,
    pub(crate) sandbox_by_hand: &'static str,
    pub(crate) sandbox_retry: &'static str,
    pub(crate) sandbox_blocked: &'static str,
    /// Why the commands are refused, and what brings them back.
    pub(crate) sandbox_blocked_why: fn(Blocked) -> String,
}

pub(crate) const KOREAN: Onboarding = Onboarding {
    key_step: "API 키",
    look_step: "이름과 테마",
    elsewhere_step: "연결",
    start: "시작하기",
    next: "다음",
    begin_chat: "대화 시작",
    back: "이전",
    hello: || format!("안녕하세요, {}", called(Particle::Is)),
    ask_anything: "어떤 일이든 부탁해 보세요",
    on_it: "대신 해드릴게요",
    schedule_ask: "\"매일 아침 9시에 할 일 알려 줘\"",
    web_ask: "\"이 키보드 제일 싸게 파는 곳 찾아 줘\"",
    pc_ask: "\"다운로드 폴더 좀 정리해 줘\"",
    greet_replies: [
        "알겠어요. 매일 아침 9시에 오늘 할 일을 알려 드릴게요.",
        "세 곳을 찾았어요. 가장 싼 곳은 89,000원이에요.",
        "영수증 12개를 문서 폴더로 옮겼어요",
    ],
    connect_title: "대화 모델을 연결해 주세요",
    key_use: || {
        format!(
            "{} Claude 모델로 생각할 때 이 키를 써요",
            called(Particle::Subject)
        )
    },
    openai_key_use: || {
        format!(
            "{} OpenAI 모델로 생각할 때 이 키를 써요",
            called(Particle::Subject)
        )
    },
    make_key: "키 만들기 ↗",
    server_hint: "Ollama, LM Studio 같은 서버를 연결해 보세요",
    compatible: "OpenAI 호환",
    address_label: "API 주소",
    model_label: "모델",
    key_label: "API 키",
    key_optional: "없으면 비워 둬요",
    key_safe: "키는 PC에 암호화되어 보관돼요",
    key_refused: "키가 맞지 않아요. 다시 확인해 보세요.",
    no_anthropic: "Anthropic에 연결하지 못했어요. 인터넷 연결을 확인해 보세요.",
    no_openai: "OpenAI에 연결하지 못했어요. 인터넷 연결을 확인해 보세요.",
    no_server: "서버에 연결하지 못했어요. 주소와 서버가 켜져 있는지 확인해 보세요.",
    look_title: "뭐라고 부를까요?",
    look_hint: "대화창과 다른 앱에서 이 이름으로 답해요",
    name_label: "이름",
    theme_label: "테마",
    elsewhere_title: "다른 곳에서도 이야기할까요?",
    elsewhere_hint: || {
        format!(
            "켜 둔 곳에서 말을 걸면 {} 답해요",
            called(Particle::Subject)
        )
    },
    slack_app_token: "앱 토큰 (xapp-…)",
    slack_bot_token: "봇 토큰 (xoxb-…)",
    slack_member: "내 멤버 ID",
    bot_token: "봇 토큰",
    user_id: "내 사용자 ID",
    join_existing: "기존 PC에 연결하기",
    join_title: "기존 PC에 연결해 주세요",
    join_hint: "기존 PC의 설정 → 기기 연결에서 \"코드 만들기\"를 누르고, 복사된 코드를 여기에 붙여 넣어 주세요",
    code_label: "연결 코드",
    pc_address_label: "기존 PC의 주소",
    address_placeholder: "주소:포트",
    paste_and_join: "붙여넣고 연결",
    nothing_to_paste: "복사된 연결 코드가 없어요. 기존 PC에서 \"코드 만들기\"를 먼저 눌러 주세요.",
    join_stopped: "연결하다가 멈췄어요. 다시 연결해 보세요.",
    join: "연결하기",
    joining: "연결하고 있어요",
    code_unreadable: "코드를 읽지 못했어요. 코드 전체를 다시 붙여 넣거나, 기존 PC에서 새 코드를 만들어 보세요.",
    address_needed: "코드에 주소가 없어요. 기존 PC의 주소와 포트를 적어 주세요.",
    join_failed: || {
        format!(
            "연결하지 못했어요. 기존 PC에서 {} 켜져 있는지 보고 새 코드로 다시 해 보세요.",
            called(Particle::Subject)
        )
    },
    join_other_version: "기존 PC와 버전이 달라서 연결하지 못했어요. 두 PC를 같은 버전으로 맞춘 뒤 다시 해 보세요.",
    join_here_failed: |error| format!("이 PC에서 연결을 마치지 못했어요. {error}"),
    joined: |name| format!("{name}에 연결했어요"),
    received: |name| format!("{name}에서 설정과 키를 받아 왔어요"),
    receiving: "설정과 키를 받고 있어요",
    set_up_here: "여기서 직접 설정하기",
    sandbox_step: "샌드박스",
    sandbox_title: "명령을 샌드박스에서 실행할까요?",
    sandbox_hidden: "금고, 대화 기록, 브라우저 로그인",
    sandbox_hides: "가려요",
    sandbox_open: "그 밖의 폴더와 인터넷",
    sandbox_keeps: "그대로 써요",
    sandbox_admin: "설치할 때 관리자 확인이 한 번 떠요",
    sandbox_allow: "관리자 확인 창에서 허락해 주세요",
    sandbox_checking: "샌드박스가 도는지 확인하는 중이에요",
    sandbox_install: "설치",
    sandbox_later: "나중에 할게요",
    sandbox_on: "샌드박스를 켰어요",
    sandbox_failed: "설치하지 못했어요",
    sandbox_failure: |failure| match failure {
        Failure::Refused => String::from("관리자 확인을 받지 못했어요"),
        Failure::NoPrompt => String::from("관리자 확인 창을 띄울 수 없었어요"),
        Failure::NoBubblewrap => String::from("bubblewrap을 설치하지 못했어요"),
        Failure::NoAppArmor => String::from("AppArmor에 샌드박스를 허락하는 설정을 넣지 못했어요"),
        Failure::NoNamespaces => {
            String::from("이 PC는 사용자 네임스페이스가 꺼져 있어서 샌드박스를 만들 수 없어요")
        }
        Failure::StillOff => String::from("설치는 끝났지만 샌드박스가 아직 돌지 않아요"),
        Failure::UnsafePlace => format!(
            "{} 실행 파일이나 그 위 폴더를 관리자가 아닌 계정도 바꿀 수 있어서, 관리자 확인 창을 띄우지 않았어요",
            identity::name()
        ),
        Failure::Other => String::from("설치하는 중에 문제가 생겼어요"),
    },
    sandbox_by_hand: "다시 해 보거나, 터미널에서 아래 명령을 직접 실행해 보세요",
    sandbox_retry: "다시 해 보기",
    sandbox_blocked: "명령을 실행하지 않고 있어요",
    sandbox_blocked_why: |blocked| match blocked {
        Blocked::WorkNotPlain => format!(
            "{} 폴더 안의 work 폴더가 링크로 바뀌어 있어요. work를 보통 폴더로 되돌리면 다시 실행해요.",
            identity::name()
        ),
        Blocked::Failed => format!(
            "샌드박스가 이 PC에서 돌지 않아요. {} 다시 켜 보고, 그래도 그대로면 알려 주세요.",
            called(Particle::Object)
        ),
    },
};

pub(crate) const ENGLISH: Onboarding = Onboarding {
    key_step: "API key",
    look_step: "Name and theme",
    elsewhere_step: "Connections",
    start: "Get started",
    next: "Next",
    begin_chat: "Start chatting",
    back: "Back",
    hello: || format!("Hi, I'm {}", identity::name()),
    ask_anything: "Ask me for anything.",
    on_it: "I'll take care of it.",
    schedule_ask: "\"Tell me my to-dos at 9 every morning\"",
    web_ask: "\"Find the cheapest place to buy this keyboard\"",
    pc_ask: "\"Tidy up my Downloads folder\"",
    greet_replies: [
        "Got it. I'll tell you today's to-dos at 9 every morning.",
        "I found three shops. The cheapest is $65.",
        "I moved 12 receipts to your Documents folder.",
    ],
    connect_title: "Connect a chat model",
    key_use: || String::from("I use this key to think with Claude models."),
    openai_key_use: || String::from("I use this key to think with OpenAI models."),
    make_key: "Create a key ↗",
    server_hint: "Works with Ollama, LM Studio and more.",
    compatible: "OpenAI compatible",
    address_label: "API URL",
    model_label: "Model",
    key_label: "API key",
    key_optional: "Leave empty if it has none",
    key_safe: "Your key stays encrypted on your PC.",
    key_refused: "That key didn't work. Check it and try again.",
    no_anthropic: "I couldn't reach Anthropic. Check your internet connection.",
    no_openai: "I couldn't reach OpenAI. Check your internet connection.",
    no_server: "I couldn't reach the server. Check the address and that it's running.",
    look_title: "What should you call me?",
    look_hint: "I'll answer by this name in chat and other apps.",
    name_label: "Name",
    theme_label: "Theme",
    elsewhere_title: "Talk to me elsewhere?",
    elsewhere_hint: || String::from("Turn one on and I'll answer you there."),
    slack_app_token: "App token (xapp-…)",
    slack_bot_token: "Bot token (xoxb-…)",
    slack_member: "Your member ID",
    bot_token: "Bot token",
    user_id: "Your user ID",
    join_existing: "Connect to an existing PC",
    join_title: "Connect your other PC",
    join_hint: "On that PC, open Settings → Devices, press \"Create code\", and paste the copied code here.",
    code_label: "Connection code",
    pc_address_label: "That PC's address",
    address_placeholder: "address:port",
    paste_and_join: "Paste and connect",
    nothing_to_paste: "No connection code is copied yet. Press \"Create code\" on your existing PC first.",
    join_stopped: "Connecting stopped partway. Try again.",
    join: "Connect",
    joining: "Connecting",
    code_unreadable: "I couldn't read that code. Paste the whole code again, or make a new one on the other PC.",
    address_needed: "The code has no address. Enter that PC's address and port.",
    join_failed: || {
        format!(
            "I couldn't connect. Check that {} is running on that PC, then try a new code.",
            identity::name()
        )
    },
    join_other_version: "That PC runs another version, so they can't connect. Update both PCs to the same version, then try again.",
    join_here_failed: |error| format!("This PC couldn't finish connecting. {error}"),
    joined: |name| format!("Connected to {name}."),
    received: |name| format!("Got the settings and keys from {name}."),
    receiving: "Getting settings and keys",
    set_up_here: "Set up here instead",
    sandbox_step: "Sandbox",
    sandbox_title: "Run commands in a sandbox?",
    sandbox_hidden: "Vault, chats, browser sign-ins",
    sandbox_hides: "Hidden",
    sandbox_open: "Other folders and the internet",
    sandbox_keeps: "Open as usual",
    sandbox_admin: "An admin prompt shows once while it installs.",
    sandbox_allow: "Allow it in the admin prompt.",
    sandbox_checking: "Checking whether the sandbox runs.",
    sandbox_install: "Install",
    sandbox_later: "Maybe later",
    sandbox_on: "I turned the sandbox on",
    sandbox_failed: "I couldn't install it",
    sandbox_failure: |failure| match failure {
        Failure::Refused => String::from("The admin prompt wasn't allowed."),
        Failure::NoPrompt => String::from("I couldn't show an admin prompt."),
        Failure::NoBubblewrap => String::from("I couldn't install bubblewrap."),
        Failure::NoAppArmor => {
            String::from("I couldn't add the AppArmor setting that allows the sandbox.")
        }
        Failure::NoNamespaces => {
            String::from("This PC has user namespaces turned off, so it can't make a sandbox.")
        }
        Failure::StillOff => {
            String::from("Installing finished, but the sandbox still doesn't run.")
        }
        Failure::UnsafePlace => format!(
            "Accounts other than admins can change the {} program or a folder above it, so I didn't show the admin prompt.",
            identity::name()
        ),
        Failure::Other => String::from("Something went wrong while installing."),
    },
    sandbox_by_hand: "Try again, or run this command in a terminal.",
    sandbox_retry: "Try again",
    sandbox_blocked: "I'm not running commands",
    sandbox_blocked_why: |blocked| match blocked {
        Blocked::WorkNotPlain => format!(
            "The work folder inside the {} folder became a link. Make it a plain folder again and I'll run them again.",
            identity::name()
        ),
        Blocked::Failed => format!(
            "The sandbox doesn't run on this PC. If restarting {} doesn't help, let me know.",
            identity::name()
        ),
    },
};
