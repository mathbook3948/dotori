use crate::window::identity::Particle;
use crate::window::identity::called;
use crate::window::identity::name;

/// Strings of the browser window.
#[derive(Debug)]
pub(crate) struct Screen {
    pub(crate) upload_prompt: &'static str,
    pub(crate) select_title: &'static str,
    pub(crate) value_title: &'static str,
    pub(crate) files_title: &'static str,
    pub(crate) dialog_title: &'static str,
    pub(crate) ok: &'static str,
    pub(crate) put: &'static str,
    pub(crate) files_owner: &'static str,
    pub(crate) files_agent: &'static str,
    pub(crate) close: &'static str,
    pub(crate) login_title: &'static str,
    pub(crate) login_name: &'static str,
    pub(crate) login_secret: &'static str,
    pub(crate) login_failed: &'static str,
    pub(crate) login_kept: &'static str,
    pub(crate) cancel: &'static str,
    pub(crate) log_in: &'static str,
    pub(crate) done: &'static str,
    pub(crate) take: &'static str,
    /// The empty page while the assistant's browser connects.
    pub(crate) page_connecting: fn() -> String,
    /// The empty page before the assistant opens anything.
    pub(crate) page_empty: fn() -> String,
    /// What the assistant asked the owner to do, given that ask.
    pub(crate) asks: fn(&str) -> String,
}

pub(crate) const KOREAN: Screen = Screen {
    upload_prompt: "브라우저에 업로드할 파일",
    select_title: "선택",
    value_title: "값 입력",
    files_title: "파일 선택",
    dialog_title: "페이지 메시지",
    ok: "확인",
    put: "입력",
    files_owner: "파일을 선택하면 브라우저에 업로드돼요",
    files_agent: "페이지에서 파일을 요청했어요. 직접 조작해서 선택해 보세요.",
    close: "닫기",
    login_title: "로그인이 필요해요",
    login_name: "아이디",
    login_secret: "비밀번호",
    login_failed: "아이디나 비밀번호가 올바르지 않아요. 다시 입력해 주세요.",
    login_kept: "이 페이지에만 전달하고 대화 기록에는 남기지 않아요",
    cancel: "취소",
    log_in: "로그인",
    done: "완료",
    take: "직접 조작",
    page_connecting: || format!("{} 브라우저에 연결하고 있어요", called(Particle::Of)),
    page_empty: || {
        format!(
            "{} 브라우저를 사용하면 여기에 표시돼요",
            called(Particle::Subject)
        )
    },
    asks: |asked| format!("{} 요청했어요: {asked}", called(Particle::Subject)),
};

pub(crate) const ENGLISH: Screen = Screen {
    upload_prompt: "Files to upload",
    select_title: "Choose an option",
    value_title: "Enter a value",
    files_title: "Choose a file",
    dialog_title: "Message from the page",
    ok: "OK",
    put: "Enter",
    files_owner: "Pick a file in the dialog to upload it to the page.",
    files_agent: "The page wants a file. Take over to pick one.",
    close: "Close",
    login_title: "Log in to continue",
    login_name: "Username",
    login_secret: "Password",
    login_failed: "That username or password didn't work. Try again.",
    login_kept: "These go to this page only and stay out of the chat history.",
    cancel: "Cancel",
    log_in: "Log in",
    done: "Done",
    take: "Take over",
    page_connecting: || format!("Connecting to {}'s browser.", name()),
    page_empty: || format!("When {} uses the browser, it shows up here.", name()),
    asks: |asked| format!("{} asks: {asked}", name()),
};
