use dotori_core::llm::Failure;
use dotori_core::sub_session::Step;

use crate::window::identity;
use crate::window::identity::Particle;
use crate::window::identity::called;
use crate::window::identity::followed;

/// Strings of the chat window.
#[derive(Debug)]
pub(crate) struct Chat {
    /// The first item of the settings list, which goes back to the conversation.
    pub(crate) back: &'static str,
    pub(crate) declined: &'static str,
    pub(crate) expired: &'static str,
    pub(crate) decline: &'static str,
    pub(crate) allow: &'static str,
    pub(crate) allow_app: &'static str,
    /// The title of a card that waits for the owner's OK, naming the assistant where the language
    /// needs it.
    pub(crate) asking: fn(&str) -> String,
    /// The title of a card that waits for the owner's OK to erase memories.
    pub(crate) asking_to_erase: fn(&str) -> String,
    /// The titles of the cards that wait for the owner's OK to save, change, remove or add a
    /// skill, naming the assistant where the language needs it.
    pub(crate) asking_to_add_skill: fn(&str) -> String,
    pub(crate) asking_to_edit_skill: fn(&str) -> String,
    pub(crate) asking_to_remove_skill: fn(&str) -> String,
    pub(crate) asking_to_fetch_skill: fn(&str) -> String,
    pub(crate) asking_to_upload: fn(&str) -> String,
    /// The title of a card that waits for the owner's OK to act on another app's window.
    pub(crate) asking_to_act: fn(&str) -> String,
    /// The title of a card that waits for the owner's OK to remember what they asked for.
    pub(crate) asking_to_remember: fn(&str) -> String,
    /// The title of a card that waits for the owner's OK to change their instructions.
    pub(crate) asking_to_change_instructions: fn(&str) -> String,
    /// The titles of the cards that wait for the owner's OK to set up or change a routine.
    pub(crate) asking_to_add_routine: fn(&str) -> String,
    pub(crate) asking_to_change_routine: fn(&str) -> String,
    /// The labels of the rows of such a card.
    pub(crate) routine_name_field: &'static str,
    pub(crate) routine_schedule_field: &'static str,
    pub(crate) routine_description_field: &'static str,
    pub(crate) routine_deliver_field: &'static str,
    pub(crate) routine_secrets_field: &'static str,
    pub(crate) routine_tools_field: &'static str,
    pub(crate) routine_hosts_field: &'static str,
    /// The title of a card where a coding agent doing a job dotori handed out asks leave.
    pub(crate) asking_in_sub_session: fn(&str) -> String,
    pub(crate) job_field: &'static str,
    pub(crate) details_field: &'static str,
    pub(crate) paths_field: &'static str,
    pub(crate) fact_field: &'static str,
    pub(crate) fact_about_field: &'static str,
    /// The label of the line that says what an act on another app's window does, where a card
    /// shows labels, as in a chat app.
    pub(crate) action_field: &'static str,
    pub(crate) text_field: &'static str,
    /// Where an act on another app's window happens, given the PC's name when more than one PC
    /// is linked and the app's name, as the acts below take it.
    pub(crate) act_in: fn(Option<&str>, &str) -> String,
    /// What an act on another app's window does, given where and what the element is called.
    pub(crate) act_press: fn(&str, &str) -> String,
    pub(crate) act_double_click: fn(&str, &str) -> String,
    pub(crate) act_set_text: fn(&str, &str) -> String,
    pub(crate) act_focus: fn(&str, &str) -> String,
    pub(crate) act_key: fn(&str, &str, &str) -> String,
    /// What a click at the point marked in the window's picture does, given where.
    pub(crate) act_spot: fn(&str) -> String,
    pub(crate) act_spot_double: fn(&str) -> String,
    pub(crate) skill_name_field: &'static str,
    pub(crate) skill_description_field: &'static str,
    pub(crate) skill_source_field: &'static str,
    pub(crate) skill_files_field: &'static str,
    pub(crate) skill_skipped_field: &'static str,
    /// Under a skill that is bound to the given origin.
    pub(crate) skill_origin_note: fn(&str) -> String,
    /// How a file of a skill that is replaced changes.
    pub(crate) skill_added: &'static str,
    pub(crate) skill_changed: &'static str,
    pub(crate) skill_removed: &'static str,
    pub(crate) show_whole: &'static str,
    /// The button on an erase card that shows the records erased with the memory, given how many
    /// they are.
    pub(crate) related_records: fn(usize) -> String,
    /// The button under the first records of an erase card that shows the rest, given how many
    /// are left.
    pub(crate) more_records: fn(usize) -> String,
    pub(crate) in_browser: &'static str,
    /// What the owner does when the browser window is open, and that the assistant goes on.
    pub(crate) in_browser_hint: fn() -> String,
    pub(crate) show_browser: &'static str,
    pub(crate) browser_done: &'static str,
    /// The title of a login card for the given site.
    pub(crate) log_in_to: fn(&str) -> String,
    pub(crate) login_name: &'static str,
    pub(crate) login_secret: &'static str,
    pub(crate) login_wrong: &'static str,
    pub(crate) login_kept: &'static str,
    pub(crate) login_in_browser: &'static str,
    pub(crate) cancel: &'static str,
    pub(crate) log_in: &'static str,
    pub(crate) finish_in_browser: &'static str,
    pub(crate) later: &'static str,
    pub(crate) open_browser: &'static str,
    /// The splash's first line, under the assistant's picture, when it did not come up.
    pub(crate) could_not_start: &'static str,
    pub(crate) open_again: &'static str,
    /// The line under the composer when the assistant hung up, naming it.
    pub(crate) closed: fn() -> String,
    /// The line under the composer when the assistant cannot be reached, naming it.
    pub(crate) unreachable: fn() -> String,
    /// The line under the composer when the link failed some other way, naming the assistant.
    pub(crate) not_connected: fn() -> String,
    /// The line under the composer when the running assistant is another build than the window,
    /// naming it.
    pub(crate) other_build: fn() -> String,
    /// The composer's placeholder.
    pub(crate) welcome: &'static str,
    /// The composer's button that picks files to send.
    pub(crate) attach: &'static str,
    /// The composer's microphone button, held to speak or pressed to start and again to send.
    pub(crate) dictate: &'static str,
    /// The line under the composer when the microphone could not be used.
    pub(crate) microphone_failed: &'static str,
    /// The line under the composer when what the owner said could not be written down.
    pub(crate) dictation_failed: &'static str,
    /// The button that opens the search of the conversation, and its field while nothing is typed.
    pub(crate) find: &'static str,
    pub(crate) find_none: &'static str,
    pub(crate) find_failed: &'static str,
    /// The name of the round button that takes the conversation down to its latest line.
    pub(crate) to_latest: &'static str,
    /// The button on a file waiting to be sent that takes it off.
    pub(crate) take_off: &'static str,
    /// The item of a line's menu that answers that line.
    pub(crate) reply: &'static str,
    /// The button on the line being answered, above the composer, that stops answering it.
    pub(crate) reply_off: &'static str,
    /// Who said a quoted line when the owner said it.
    pub(crate) me: &'static str,
    /// A sent file's second line once the file is not where it was.
    pub(crate) file_gone: &'static str,
    /// How a call the owner allowed reads once it went well, and once it did not.
    pub(crate) succeeded: &'static str,
    pub(crate) failed: &'static str,
    pub(crate) declined_not_run: &'static str,
    pub(crate) already_settled: &'static str,
    /// The line over what a call the owner allowed gave, when its card is not shown.
    pub(crate) result: &'static str,
    /// The line over why a call the owner allowed failed.
    pub(crate) error: &'static str,
    pub(crate) stdout: &'static str,
    pub(crate) stderr: &'static str,
    pub(crate) only_the_end: &'static str,
    pub(crate) left_running: &'static str,
    pub(crate) purpose_field: &'static str,
    pub(crate) command_field: &'static str,
    pub(crate) folder_field: &'static str,
    pub(crate) path_field: &'static str,
    pub(crate) title_field: &'static str,
    pub(crate) url_field: &'static str,
    pub(crate) code_field: &'static str,
    pub(crate) files_field: &'static str,
    pub(crate) site_field: &'static str,
    pub(crate) content_field: &'static str,
    pub(crate) input_field: &'static str,
    pub(crate) empty_value: &'static str,
    pub(crate) old_field: &'static str,
    pub(crate) new_field: &'static str,
    pub(crate) all_field: &'static str,
    pub(crate) facts_shown_field: &'static str,
    pub(crate) records_shown_field: &'static str,
    pub(crate) carriers_shown_field: &'static str,
    pub(crate) counted_field: &'static str,
    /// How many memories and records an erase takes away, from those counts.
    pub(crate) erase_count: fn(usize, usize) -> String,
    /// The note under a value cut short, given how many characters the whole has.
    pub(crate) cut_note: fn(usize) -> String,
    pub(crate) routine_channel: &'static str,
    /// Where else a routine's answer went, from the name of the connection.
    pub(crate) also_sent: fn(&str) -> String,
    /// Above what the assistant said on another connection, from the connection's name.
    pub(crate) sent_to: fn(&str) -> String,
    /// Above what the owner said on another connection, from the connection's name.
    pub(crate) sent_from: fn(&str) -> String,
    /// The owner's direct messages with dotori in the given chat app.
    pub(crate) direct: fn(&str) -> String,
    /// A thread without a title in the given room.
    pub(crate) thread: fn(&str) -> String,
    pub(crate) decision_channel: &'static str,
    pub(crate) tool_row: &'static str,
    /// What a card in a chat room says once the given owner allowed it (`true`) or declined it.
    pub(crate) decided_by: fn(&str, bool) -> String,
    pub(crate) sent_by_dm: &'static str,
    /// Said on a chat room card for a click at a marked point, which the room cannot show.
    pub(crate) spot_in_window: &'static str,
    /// The title of a card that says the model could not answer.
    pub(crate) no_answer: &'static str,
    pub(crate) retry: &'static str,
    pub(crate) open_settings: &'static str,
    /// The button that shows what the model server sent.
    pub(crate) details: &'static str,
    /// What a chat room's failure card says once the given owner tried again.
    pub(crate) retried_by: fn(&str) -> String,
    /// What a phone's notification says until the phone opens the sealed words it carries.
    pub(crate) sealed_notice: &'static str,
    /// Why the model could not answer, and what to do, as the window says it.
    pub(crate) failure_reason: fn(Failure) -> &'static str,
    /// What a chat room says in place of `failure_reason` where that sends the owner to the
    /// settings or the chat window, which are on the PC.
    pub(crate) failure_reason_away: fn(Failure) -> Option<&'static str>,
    /// What a chat room hears when the window shows a card that takes typed values, given the
    /// host and whether the card is a login.
    pub(crate) card_on_pc: fn(&str, bool) -> String,
    /// What a chat room hears when the window shows a card of typed values with no host.
    pub(crate) input_card_on_pc: fn() -> String,
    /// The title of a card that asks to log in with a kept account, given the host and the site.
    pub(crate) log_in_with_kept: fn(&str, &str) -> String,
    /// Where a log-in card's account goes, given the assistant with its particle, the host and
    /// the path, and that the model never sees its password.
    pub(crate) log_in_note: fn(&str, &str, &str) -> String,
    pub(crate) choose_account: &'static str,
    pub(crate) account: &'static str,
    pub(crate) stop_asking: &'static str,
    pub(crate) log_in_and_stop_asking: &'static str,
    /// The button that logs in with the account of the given username.
    pub(crate) log_in_as: fn(&str) -> String,
    pub(crate) log_in_without_id: &'static str,
    pub(crate) without_id: &'static str,
    /// Where a chat room's owner picks from the accounts left, naming the assistant's window.
    pub(crate) rest_on_pc: fn() -> String,
    /// The checkbox that keeps a login card's account in the vault, given the host.
    pub(crate) keep_account: fn(&str) -> String,
    /// The field for the id a login card with no id field keeps its account under.
    pub(crate) keep_id: &'static str,
    /// The button that opens the drawer of routines, memory, skills and the settings.
    pub(crate) menu: &'static str,
    /// The heading of the drawer's routines that run next.
    pub(crate) side_routines: &'static str,
    /// The heading of the drawer's newest remembered facts.
    pub(crate) side_remembered: &'static str,
    /// The heading of the drawer's part that lists the skills dotori kept.
    pub(crate) side_skills: &'static str,
    /// What an answered card says the owner pressed, given the button's label.
    pub(crate) pressed: fn(&str) -> String,
    pub(crate) code_entered: &'static str,
    /// What an answered card says the owner filled in, given the card's title.
    pub(crate) filled: fn(&str) -> String,
    /// What an answered card says when the account it logged in with went into the vault, given
    /// the site.
    pub(crate) linked: fn(&str) -> String,
    pub(crate) unlink_in_vault: &'static str,
    pub(crate) chose_later: &'static str,
    /// What a card closed for lack of an answer says, given its title.
    pub(crate) lapsed: fn(&str) -> String,
    /// What a login with a kept account says, given the site.
    pub(crate) logged_in_with_kept: fn(&str) -> String,
    /// What a declined login says, given the site.
    pub(crate) login_declined: fn(&str) -> String,
    /// The title of a card that asks for a secret, given its name and whether it is an id and
    /// password.
    pub(crate) form_title: fn(&str, bool) -> String,
    /// Where a secret on a card may be sent, given its hosts.
    pub(crate) form_hosts: fn(&str) -> String,
    /// That the card replaces what the vault keeps under the same name: with the same hosts, or
    /// given the other hosts the old value went to.
    pub(crate) form_replaces_same: &'static str,
    pub(crate) form_replaces: fn(&str) -> String,
    /// The field for a token's value.
    pub(crate) form_value: &'static str,
    pub(crate) form_keep: &'static str,
    /// What a card says once the vault kept the secret, given its name and whether it is an id
    /// and password.
    pub(crate) form_kept: fn(&str, bool) -> String,
    pub(crate) form_failed: &'static str,
    /// One secret a routine's card names, given its name and hosts.
    pub(crate) grant_line: fn(&str, &str) -> String,
    /// The title of a card that adds a connector, given its name.
    pub(crate) connector_title: fn(&str) -> String,
    pub(crate) connect: &'static str,
    /// What the card says once the connector was added, given its name.
    pub(crate) connector_kept: fn(&str) -> String,
    pub(crate) connector_failed: &'static str,
    /// The note when the server signs in only an app registered with it beforehand.
    pub(crate) connector_needs_client_id: &'static str,
    /// One step of a job handed to a sub-session, as the owner reads it.
    pub(crate) job_step: fn(&Step) -> String,
    /// The first line of a job's steps, naming the assistant that handed it out.
    pub(crate) job_handed: fn(&str) -> String,
    /// How a job reads before the PC that runs it starts it, once it started and took no step
    /// yet, and once it ended.
    pub(crate) job_waiting: &'static str,
    pub(crate) job_started: &'static str,
    pub(crate) job_finished: &'static str,
    pub(crate) job_failed: &'static str,
    /// The heads of all a job's steps, with how many there were, and of what was asked.
    pub(crate) job_steps: &'static str,
    pub(crate) job_count: fn(u32) -> String,
    pub(crate) job_asked: &'static str,
}

pub(crate) const KOREAN: Chat = Chat {
    back: "대화",
    declined: "거절했어요",
    expired: "이제 할 수 없어요. 다시 부탁해 보세요.",
    decline: "거절",
    allow: "허락",
    allow_app: "이 앱은 묻지 않기",
    asking: |subject| format!("{subject} 이 일을 해도 될지 물어요"),
    asking_to_erase: |subject| format!("{subject} 이 기억을 지워도 될지 물어요"),
    asking_to_add_skill: |subject| format!("{subject} 이 스킬을 만들어도 될지 물어요"),
    asking_to_edit_skill: |subject| format!("{subject} 이 스킬을 고쳐도 될지 물어요"),
    asking_to_remove_skill: |subject| format!("{subject} 이 스킬을 지워도 될지 물어요"),
    asking_to_fetch_skill: |subject| format!("{subject} 인터넷의 스킬을 가져와도 될지 물어요"),
    asking_to_upload: |subject| format!("{subject} 이 파일을 올려도 될지 물어요"),
    asking_to_act: |subject| format!("{subject} 이 창을 다뤄도 될지 물어요"),
    asking_to_remember: |subject| format!("{subject} 이 내용을 기억해도 될지 물어요"),
    asking_to_change_instructions: |subject| format!("{subject} 지침을 바꿔도 될지 물어요"),
    asking_to_add_routine: |subject| format!("{subject} 이 루틴을 만들어도 될지 물어요"),
    asking_to_change_routine: |subject| format!("{subject} 루틴을 이렇게 바꿔도 될지 물어요"),
    routine_name_field: "루틴",
    routine_schedule_field: "언제",
    routine_description_field: "설명",
    routine_deliver_field: "결과 보낼 곳",
    routine_secrets_field: "금고",
    routine_tools_field: "도구",
    routine_hosts_field: "요청하는 곳",
    asking_in_sub_session: |subject| format!("{subject} 맡긴 일을 하다가 이걸 해도 될지 물어요"),
    job_field: "맡긴 일",
    details_field: "내용",
    paths_field: "위치",
    fact_field: "기억할 내용",
    fact_about_field: "관련 대상",
    action_field: "할 일",
    text_field: "넣을 글",
    act_in: |pc, app| match pc {
        Some(pc) => format!("{pc}의 {app}에서"),
        None => format!("{app}에서"),
    },
    act_press: |place, called| format!("{place} '{called}' 누르기"),
    act_double_click: |place, called| format!("{place} '{called}' 두 번 누르기"),
    act_set_text: |place, called| format!("{place} '{called}'에 글 넣기"),
    act_focus: |place, called| format!("{place} '{called}'에 커서 옮기기"),
    act_key: |place, called, key| format!("{place} '{called}'에서 {key} 키 누르기"),
    act_spot: |place| format!("{place} 사진에 표시한 곳 누르기"),
    act_spot_double: |place| format!("{place} 사진에 표시한 곳 두 번 누르기"),
    skill_name_field: "이름",
    skill_description_field: "설명",
    skill_source_field: "가져올 곳",
    skill_files_field: "다른 파일",
    skill_skipped_field: "가져오지 않는 파일",
    skill_origin_note: |origin| format!("{origin}에 묶인 스킬이에요"),
    skill_added: "새 파일",
    skill_changed: "바뀐 파일",
    skill_removed: "없어진 파일",
    show_whole: "전체 보기",
    related_records: |count| format!("함께 지울 기록 {count}개"),
    more_records: |count| format!("{count}개 더 보기"),
    in_browser: "브라우저 창에서 하는 중이에요",
    in_browser_hint: || {
        format!(
            "다 하면 \"다 했어요\"를 누르거나 브라우저 창을 닫아 주세요. {} 이어서 할게요.",
            called(Particle::Subject)
        )
    },
    show_browser: "창 다시 보기",
    browser_done: "다 했어요",
    log_in_to: |site| format!("{site}에 로그인해 주세요"),
    login_name: "아이디",
    login_secret: "비밀번호",
    login_wrong: "아이디나 비밀번호가 맞지 않았어요. 다시 넣어 주세요.",
    login_kept: "이 페이지에만 넘기고 대화 기록에는 남기지 않아요",
    login_in_browser: "브라우저 창에서 할게요",
    cancel: "취소",
    log_in: "로그인",
    finish_in_browser: "브라우저에서 마저 해 주세요",
    later: "나중에",
    open_browser: "브라우저 열기",
    could_not_start: "켜지 못했어요",
    open_again: "앱을 다시 열어 보세요",
    closed: || {
        format!(
            "{} 연결을 끊었어요. 다시 연결하고 있어요.",
            called(Particle::Subject)
        )
    },
    unreachable: || {
        format!(
            "{} 닿지 않아요. 다시 연결하고 있어요.",
            called(Particle::To)
        )
    },
    not_connected: || {
        format!(
            "{} 연결하지 못했어요. 다시 해 보고 있어요.",
            called(Particle::With)
        )
    },
    other_build: || {
        format!(
            "창과 다른 버전의 {} 떠 있어요. 끄고 다시 켜 보세요.",
            called(Particle::Subject)
        )
    },
    welcome: "무엇을 도와드릴까요?",
    attach: "파일 첨부",
    dictate: "말로 입력",
    microphone_failed: "마이크를 쓰지 못했어요. 시스템 설정에서 마이크 권한을 확인해 보세요.",
    dictation_failed: "말한 내용을 받아쓰지 못했어요. 다시 해 보세요.",
    find: "대화 검색",
    find_none: "찾는 대화가 없어요",
    find_failed: "지난 대화를 읽지 못했어요",
    to_latest: "맨 아래로 이동",
    take_off: "빼기",
    reply: "답글",
    reply_off: "답글 취소",
    me: "나",
    file_gone: "옮겼거나 지운 파일",
    succeeded: "성공했어요",
    failed: "실패했어요",
    declined_not_run: "거절해서 실행하지 않았어요",
    already_settled: "이미 끝난 요청이라 실행하지 않았어요",
    result: "결과",
    error: "오류",
    stdout: "결과",
    stderr: "오류",
    only_the_end: "(끝부분만 보여요)",
    left_running: "(명령이 남겨 둔 프로세스가 아직 쓰고 있어요)",
    purpose_field: "하는 일",
    command_field: "명령",
    folder_field: "폴더",
    path_field: "파일",
    title_field: "제목",
    url_field: "주소",
    code_field: "코드",
    files_field: "파일",
    site_field: "사이트",
    content_field: "내용",
    input_field: "보낼 값",
    empty_value: "(비어 있어요)",
    old_field: "바꿀 글",
    new_field: "새 글",
    all_field: "모두 바꾸기",
    facts_shown_field: "지울 기억",
    records_shown_field: "지울 기록",
    carriers_shown_field: "함께 지울 기록",
    counted_field: "지울 것",
    erase_count: |facts, records| {
        let counts: Vec<String> = [("기억", facts), ("기록", records)]
            .into_iter()
            .filter(|(_, count)| *count > 0)
            .map(|(what, count)| format!("{what} {count}개"))
            .collect();
        counts.join(", ")
    },
    cut_note: |total| format!("(전체 {total}자 중 앞부분만 보여요)"),
    routine_channel: "루틴",
    also_sent: |name| format!("{name}에도 보냈어요"),
    sent_to: |name| format!("{name}에 보낸 메시지"),
    sent_from: |name| format!("{name}에서 보낸 메시지"),
    direct: |app| format!("{app} DM"),
    thread: |room| format!("{room} 스레드"),
    decision_channel: "허락한 일",
    tool_row: "도구",
    decided_by: |owner, allowed| {
        if allowed {
            format!("{owner} 님이 허락했어요")
        } else {
            format!("{owner} 님이 거절했어요")
        }
    },
    sent_by_dm: "확인할 일을 DM으로 보냈어요",
    spot_in_window: "누를 곳은 대화창에서 사진으로 보고 허락해 주세요",
    no_answer: "답하지 못했어요",
    retry: "다시 해 보기",
    open_settings: "설정 열기",
    details: "자세히",
    retried_by: |owner| format!("{owner} 님이 다시 해 봤어요"),
    sealed_notice: "새 소식이 있어요",
    failure_reason: |failure| match failure {
        Failure::Key => "모델 서버가 키를 받지 않았어요. 설정에서 키를 다시 넣어 주세요.",
        Failure::Missing => {
            "모델 서버가 이 모델이나 주소를 찾지 못했어요. 설정에서 주소와 모델 이름을 확인해 보세요."
        }
        Failure::Busy => "모델 서버가 지금 붐벼요. 잠시 뒤에 다시 시도해 보세요.",
        Failure::Unreachable => "모델 서버에 닿지 못했어요. 인터넷 연결을 확인해 보세요.",
        Failure::Unfinished => "모델이 쓸 수 있는 답을 주지 않았어요",
        Failure::Other => "모델 서버가 요청을 받지 않았어요",
        Failure::NoAgent => {
            "대화를 맡은 코딩 에이전트를 어느 PC에서도 찾지 못했어요. 에이전트를 설치하거나 설정에서 대화 담당을 바꿔 주세요."
        }
    },
    failure_reason_away: |failure| match failure {
        Failure::Key => {
            Some("모델 서버가 키를 받지 않았어요. PC의 설정 창에서 키를 다시 넣어 주세요.")
        }
        Failure::Missing => Some(
            "모델 서버가 이 모델이나 주소를 찾지 못했어요. PC의 설정 창에서 주소와 모델 이름을 확인해 보세요.",
        ),
        Failure::Other => {
            Some("모델 서버가 요청을 받지 않았어요. 이유는 PC의 채팅창에서 확인해 보세요.")
        }
        Failure::NoAgent => Some(
            "대화를 맡은 코딩 에이전트를 어느 PC에서도 찾지 못했어요. PC에 에이전트를 설치하거나 PC의 설정 창에서 대화 담당을 바꿔 주세요.",
        ),
        Failure::Busy | Failure::Unreachable | Failure::Unfinished => None,
    },
    card_on_pc: |host, log_in| {
        let kind = if log_in { "로그인" } else { "입력" };
        format!(
            "PC의 {} 창에 {host} {kind} 카드를 띄웠어요",
            identity::name()
        )
    },
    input_card_on_pc: || format!("PC의 {} 창에 입력 카드를 띄웠어요", identity::name()),
    log_in_with_kept: |host, site| format!("금고의 {host} ({site}) 계정으로 로그인해도 될까요?"),
    log_in_note: |subject, host, path| {
        format!(
            "{subject} {host}{path} 로그인 칸에 직접 채워 넣어요. 대화하는 AI는 비밀번호를 보지 못해요."
        )
    },
    choose_account: "계정 고르기",
    account: "계정",
    stop_asking: "이 계정은 다음부터 묻지 않기",
    log_in_and_stop_asking: "로그인, 다음부터 묻지 않기",
    log_in_as: |id| format!("{id} 계정으로 로그인"),
    log_in_without_id: "아이디 없는 계정으로 로그인",
    without_id: "아이디 없이",
    rest_on_pc: || format!("나머지는 PC의 {} 창에서 골라 주세요", identity::name()),
    keep_account: |host| format!("{host}에 이 계정 저장"),
    keep_id: "저장할 아이디",
    menu: "메뉴",
    side_routines: "다음 루틴",
    side_remembered: "최근 기억",
    side_skills: "최근 스킬",
    pressed: |label| format!("{} 눌렀어요", followed(label, Particle::Object)),
    code_entered: "인증번호를 넣었어요",
    filled: |title| format!("{title} 정보를 넣었어요"),
    linked: |site| format!("{site} 계정을 연동했어요"),
    unlink_in_vault: "연동은 설정의 금고에서 언제든 끊을 수 있어요",
    chose_later: "나중에 하기로 했어요",
    lapsed: |title| format!("{title} 카드는 답이 없어서 닫았어요"),
    logged_in_with_kept: |site| format!("금고의 {site} 계정으로 로그인했어요"),
    login_declined: |site| format!("{site} 로그인을 거절했어요"),
    form_title: |name, login| {
        if login {
            format!("{name} 아이디와 비밀번호를 맡겨 주세요")
        } else {
            format!("{name} 토큰을 맡겨 주세요")
        }
    },
    form_hosts: |hosts| format!("{hosts}에 보낼 때만 써요"),
    form_replaces_same: "같은 이름의 값은 이 값으로 바뀌어요",
    form_replaces: |hosts| format!("{hosts}에 보내던 같은 이름의 값은 이 값으로 바뀌어요"),
    form_value: "토큰이나 키",
    form_keep: "맡기기",
    form_kept: |name, login| {
        if login {
            format!("{name} 계정을 금고에 맡겼어요")
        } else {
            format!("{name} 토큰을 금고에 맡겼어요")
        }
    },
    form_failed: "금고에 맡기지 못했어요. 다시 부탁해 보세요.",
    grant_line: |name, hosts| format!("{name}: {hosts}에만 보내요"),
    connector_title: |name| format!("{name} 커넥터를 연결할까요?"),
    connect: "연결",
    connector_kept: |name| format!("{name} 커넥터를 연결했어요"),
    connector_failed: "커넥터를 추가하지 못했어요. 다시 부탁해 보세요.",
    connector_needs_client_id: "이 서버는 미리 등록한 앱으로만 로그인할 수 있어요. 설정의 커넥터에서 클라이언트 ID를 넣고 추가해 주세요.",
    job_step: |step| match step {
        Step::Search(words) => format!(
            "{} 검색했어요",
            followed(&format!("'{words}'"), Particle::Object)
        ),
        Step::Open(site) => format!("{site}에서 페이지를 열었어요"),
        Step::Read(file) => format!("{} 읽었어요", followed(file, Particle::Object)),
        Step::Write(file) => format!("{} 썼어요", followed(file, Particle::Object)),
        Step::Change(file) => format!("{} 고쳤어요", followed(file, Particle::Object)),
        Step::Look => String::from("파일을 찾아봤어요"),
        Step::Run => String::from("명령을 실행했어요"),
        Step::Browse => String::from("브라우저로 페이지를 봤어요"),
        Step::Recall => String::from("지난 대화를 찾아봤어요"),
        Step::Other => String::from("도구를 썼어요"),
    },
    job_handed: |name| format!("{} 일을 맡겼어요", followed(name, Particle::Subject)),
    job_waiting: "맡기는 중이에요",
    job_started: "일을 시작했어요",
    job_finished: "다 했어요",
    job_failed: "끝내지 못했어요",
    job_steps: "과정",
    job_count: |count| format!("{count}단계"),
    job_asked: "맡긴 내용",
};

pub(crate) const ENGLISH: Chat = Chat {
    back: "Chat",
    declined: "Declined",
    expired: "I can't do this anymore. Ask me again.",
    decline: "Decline",
    allow: "Allow",
    allow_app: "Don't ask for this app",
    asking: |_| String::from("Can I do this?"),
    asking_to_erase: |_| String::from("Can I erase this memory?"),
    asking_to_add_skill: |_| String::from("Can I save this skill?"),
    asking_to_edit_skill: |_| String::from("Can I change this skill?"),
    asking_to_remove_skill: |_| String::from("Can I remove this skill?"),
    asking_to_fetch_skill: |_| String::from("Can I add this skill from the internet?"),
    asking_to_upload: |_| String::from("Can I upload these files?"),
    asking_to_act: |_| String::from("Can I use this window?"),
    asking_to_remember: |_| String::from("Can I remember this?"),
    asking_to_change_instructions: |_| String::from("Can I change my instructions?"),
    asking_to_add_routine: |_| String::from("Can I set up this routine?"),
    asking_to_change_routine: |_| String::from("Can I change the routine to this?"),
    routine_name_field: "Routine",
    routine_schedule_field: "When",
    routine_description_field: "Description",
    routine_deliver_field: "Results also go to",
    routine_secrets_field: "Vault",
    routine_tools_field: "Tools",
    routine_hosts_field: "Fetches from",
    asking_in_sub_session: |_| String::from("Can the job I handed out do this?"),
    job_field: "Job",
    details_field: "Details",
    paths_field: "Where",
    fact_field: "To remember",
    fact_about_field: "About",
    action_field: "Action",
    text_field: "Text",
    act_in: |pc, app| match pc {
        Some(pc) => format!("in {app} on {pc}"),
        None => format!("in {app}"),
    },
    act_press: |place, called| format!("Press \"{called}\" {place}"),
    act_double_click: |place, called| format!("Double-click \"{called}\" {place}"),
    act_set_text: |place, called| format!("Type in \"{called}\" {place}"),
    act_focus: |place, called| format!("Move the cursor to \"{called}\" {place}"),
    act_key: |place, called, key| format!("Press {key} in \"{called}\" {place}"),
    act_spot: |place| format!("Click the marked spot {place}"),
    act_spot_double: |place| format!("Double-click the marked spot {place}"),
    skill_name_field: "Name",
    skill_description_field: "Description",
    skill_source_field: "From",
    skill_files_field: "Other files",
    skill_skipped_field: "Not imported",
    skill_origin_note: |origin| format!("Bound to {origin}"),
    skill_added: "New",
    skill_changed: "Changed",
    skill_removed: "Removed",
    show_whole: "Show all",
    related_records: |count| {
        if count == 1 {
            String::from("1 record erased with it")
        } else {
            format!("{count} records erased with it")
        }
    },
    more_records: |count| format!("Show {count} more"),
    in_browser: "Working in the browser window",
    in_browser_hint: || {
        String::from(
            "When you're done, select \"I'm done\" or close the browser window. I'll take it from there.",
        )
    },
    show_browser: "Show window",
    browser_done: "I'm done",
    log_in_to: |site| format!("Log in to {site}"),
    login_name: "Username",
    login_secret: "Password",
    login_wrong: "That username or password didn't work. Try again.",
    login_kept: "I pass this only to the page and keep it out of the chat history.",
    login_in_browser: "Use the browser window",
    cancel: "Cancel",
    log_in: "Log in",
    finish_in_browser: "Finish this in the browser",
    later: "Later",
    open_browser: "Open browser",
    could_not_start: "It couldn't start.",
    open_again: "Open the app again.",
    closed: || format!("{} closed the connection. Reconnecting.", identity::name()),
    unreachable: || format!("Can't reach {}. Reconnecting.", identity::name()),
    not_connected: || format!("Couldn't connect to {}. Trying again.", identity::name()),
    other_build: || {
        format!(
            "A different version of {} is running. Quit it and start it again.",
            identity::name()
        )
    },
    welcome: "What can I help with?",
    attach: "Attach files",
    dictate: "Dictate",
    microphone_failed: "Couldn't use the microphone. Check the microphone permission in your system settings.",
    dictation_failed: "Couldn't write down what you said. Try again.",
    find: "Search messages",
    find_none: "No message matches.",
    find_failed: "Past messages could not be read.",
    to_latest: "Scroll to bottom",
    take_off: "Remove",
    reply: "Reply",
    reply_off: "Cancel reply",
    me: "You",
    file_gone: "Moved or deleted",
    succeeded: "Succeeded",
    failed: "Failed",
    declined_not_run: "Declined, so I didn't run it",
    already_settled: "Already settled, so I didn't run it",
    result: "Result",
    error: "Error",
    stdout: "Result",
    stderr: "Errors",
    only_the_end: "(showing only the end)",
    left_running: "(a process the command left behind still writes here)",
    purpose_field: "What it does",
    command_field: "Command",
    folder_field: "Folder",
    path_field: "File",
    title_field: "Title",
    url_field: "Address",
    code_field: "Code",
    files_field: "Files",
    site_field: "Site",
    content_field: "Content",
    input_field: "Input",
    empty_value: "(empty)",
    old_field: "Old text",
    new_field: "New text",
    all_field: "Replace all",
    facts_shown_field: "Memories to erase",
    records_shown_field: "Records to erase",
    carriers_shown_field: "Also erased",
    counted_field: "To erase",
    erase_count: |facts, records| {
        let counted = |count: usize, one: &str, many: &str| match count {
            0 => None,
            1 => Some(format!("1 {one}")),
            _ => Some(format!("{count} {many}")),
        };
        [
            counted(facts, "memory", "memories"),
            counted(records, "record", "records"),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
    },
    cut_note: |total| format!("(first part of {total} characters)"),
    routine_channel: "Routine",
    also_sent: |name| format!("Also sent to {name}"),
    sent_to: |name| format!("Sent to {name}"),
    sent_from: |name| format!("Sent from {name}"),
    direct: |app| format!("{app} DM"),
    thread: |room| format!("{room} thread"),
    decision_channel: "Approvals",
    tool_row: "Tool",
    decided_by: |owner, allowed| {
        if allowed {
            format!("{owner} allowed it")
        } else {
            format!("{owner} declined it")
        }
    },
    sent_by_dm: "I sent you a DM to check.",
    spot_in_window: "See where it clicks in the chat window, and allow it there.",
    no_answer: "I couldn't answer",
    retry: "Try again",
    open_settings: "Open settings",
    details: "Details",
    retried_by: |owner| format!("{owner} tried again"),
    sealed_notice: "Something new",
    failure_reason: |failure| match failure {
        Failure::Key => "The model server didn't accept the key. Enter the key again in settings.",
        Failure::Missing => {
            "The model server couldn't find this model or address. Check the address and model name in settings."
        }
        Failure::Busy => "The model server is busy right now. Try again in a moment.",
        Failure::Unreachable => {
            "I couldn't reach the model server. Check your internet connection."
        }
        Failure::Unfinished => "The model didn't give an answer I could use.",
        Failure::Other => "The model server didn't accept the request.",
        Failure::NoAgent => {
            "No PC has the coding agent chosen to carry the conversation. Install it, or choose another in settings."
        }
    },
    failure_reason_away: |failure| match failure {
        Failure::Key => Some(
            "The model server didn't accept the key. Enter the key again in the settings window on your PC.",
        ),
        Failure::Missing => Some(
            "The model server couldn't find this model or address. Check the address and model name in the settings window on your PC.",
        ),
        Failure::Other => Some(
            "The model server didn't accept the request. See why in the chat window on your PC.",
        ),
        Failure::NoAgent => Some(
            "No PC has the coding agent chosen to carry the conversation. Install it on a PC, or choose another in the settings window on your PC.",
        ),
        Failure::Busy | Failure::Unreachable | Failure::Unfinished => None,
    },
    card_on_pc: |host, log_in| {
        let kind = if log_in { "login" } else { "input" };
        format!(
            "I opened a {kind} card for {host} in the {} window on your PC.",
            identity::name()
        )
    },
    input_card_on_pc: || {
        format!(
            "I opened an input card in the {} window on your PC.",
            identity::name()
        )
    },
    log_in_with_kept: |host, site| {
        format!("Can I log in with the {host} ({site}) account from your vault?")
    },
    log_in_note: |_, host, path| {
        format!("I fill in the login on {host}{path} myself. The AI model never sees the password.")
    },
    choose_account: "Choose an account",
    account: "Account",
    stop_asking: "Don't ask again for this account",
    log_in_and_stop_asking: "Log in and don't ask again",
    log_in_as: |id| format!("Log in as {id}"),
    log_in_without_id: "Log in with the account without a username",
    without_id: "no username",
    rest_on_pc: || {
        format!(
            "Pick from the rest in the {} window on your PC.",
            identity::name()
        )
    },
    keep_account: |host| format!("Save this account for {host}"),
    keep_id: "ID to save",
    menu: "Menu",
    side_routines: "Next routines",
    side_remembered: "Remembered lately",
    side_skills: "Recent skills",
    pressed: |label| format!("You selected {label}"),
    code_entered: "You entered the code",
    filled: |title| format!("You filled in {title}"),
    linked: |site| format!("I linked your {site} account"),
    unlink_in_vault: "It stays linked until you unlink it in Settings, under Vault",
    chose_later: "You chose to do this later",
    lapsed: |title| format!("I closed the {title} card because it got no answer"),
    logged_in_with_kept: |site| format!("I logged in with your {site} account from the vault"),
    login_declined: |site| format!("You declined the {site} login"),
    form_title: |name, login| {
        if login {
            format!("Give me the ID and password for {name}")
        } else {
            format!("Give me the {name} token")
        }
    },
    form_hosts: |hosts| format!("Only sent to {hosts}"),
    form_replaces_same: "This replaces the one saved under the same name.",
    form_replaces: |hosts| {
        format!("This replaces the one saved under the same name, sent to {hosts}.")
    },
    form_value: "Token or key",
    form_keep: "Save",
    form_kept: |name, login| {
        if login {
            format!("Saved the {name} account in the vault")
        } else {
            format!("Saved the {name} token in the vault")
        }
    },
    form_failed: "Couldn't save it in the vault. Try asking again.",
    grant_line: |name, hosts| format!("{name}: sent only to {hosts}"),
    connector_title: |name| format!("Connect the {name} connector?"),
    connect: "Connect",
    connector_kept: |name| format!("Connected the {name} connector"),
    connector_failed: "Couldn't add the connector. Try asking again.",
    connector_needs_client_id: "This server signs in only apps registered with it beforehand. Enter that app's client ID under Connectors in the settings and add it there.",
    job_step: |step| match step {
        Step::Search(words) => format!("Searched for '{words}'"),
        Step::Open(site) => format!("Opened a page on {site}"),
        Step::Read(file) => format!("Read {file}"),
        Step::Write(file) => format!("Wrote {file}"),
        Step::Change(file) => format!("Changed {file}"),
        Step::Look => String::from("Looked through files"),
        Step::Run => String::from("Ran a command"),
        Step::Browse => String::from("Looked at a page in the browser"),
        Step::Recall => String::from("Looked through past conversations"),
        Step::Other => String::from("Used a tool"),
    },
    job_handed: |name| format!("{name} handed it off"),
    job_waiting: "Handing it off",
    job_started: "Started",
    job_finished: "Done",
    job_failed: "Couldn't finish",
    job_steps: "Steps",
    job_count: |count| {
        if count == 1 {
            String::from("1 step")
        } else {
            format!("{count} steps")
        }
    },
    job_asked: "What was asked",
};
