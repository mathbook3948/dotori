use dotori_core::llm::Failure;
use dotori_core::sub_session::Step;

use crate::identity;
use crate::identity::Particle;
use crate::identity::called;
use crate::identity::followed;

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
    pub(crate) asking: &'static str,
    /// The titles of the cards that wait for the owner's OK to save or edit a file.
    pub(crate) asking_to_write_file: &'static str,
    pub(crate) asking_to_edit_file: &'static str,
    /// The title of a card that waits for the owner's OK to erase memories.
    pub(crate) asking_to_erase: &'static str,
    /// The titles of the cards that wait for the owner's OK to save, change, remove or add a
    /// skill, naming the assistant where the language needs it.
    pub(crate) asking_to_add_skill: &'static str,
    pub(crate) asking_to_edit_skill: &'static str,
    pub(crate) asking_to_remove_skill: &'static str,
    pub(crate) asking_to_fetch_skill: &'static str,
    pub(crate) asking_to_upload: &'static str,
    /// The title of a card that waits for the owner's OK to act on another app's window.
    pub(crate) asking_to_act: &'static str,
    /// The title of a card that waits for the owner's OK to remember what they asked for.
    pub(crate) asking_to_remember: &'static str,
    /// The title of a card that waits for the owner's OK to change their instructions.
    pub(crate) asking_to_change_instructions: &'static str,
    /// The titles of the cards that wait for the owner's OK to set up or change a routine.
    pub(crate) asking_to_add_routine: &'static str,
    pub(crate) asking_to_change_routine: &'static str,
    /// The titles of the same cards once they no longer ask: what was asked for, by name.
    pub(crate) asked_to_run: &'static str,
    pub(crate) asked_to_write_file: &'static str,
    pub(crate) asked_to_edit_file: &'static str,
    pub(crate) asked_to_erase: &'static str,
    pub(crate) asked_to_add_skill: &'static str,
    pub(crate) asked_to_edit_skill: &'static str,
    pub(crate) asked_to_remove_skill: &'static str,
    pub(crate) asked_to_fetch_skill: &'static str,
    pub(crate) asked_to_upload: &'static str,
    pub(crate) asked_to_act: &'static str,
    pub(crate) asked_to_remember: &'static str,
    pub(crate) asked_to_change_instructions: &'static str,
    pub(crate) asked_to_add_routine: &'static str,
    pub(crate) asked_to_change_routine: &'static str,
    pub(crate) asked_to_add_connector: &'static str,
    pub(crate) asked_to_edit_connector: &'static str,
    pub(crate) asked_to_remove_connector: &'static str,
    pub(crate) asked_in_sub_session: &'static str,
    pub(crate) asked: &'static str,
    /// The labels of the rows of such a card.
    pub(crate) routine_name_field: &'static str,
    pub(crate) routine_schedule_field: &'static str,
    pub(crate) routine_description_field: &'static str,
    pub(crate) routine_deliver_field: &'static str,
    pub(crate) routine_secrets_field: &'static str,
    pub(crate) routine_tools_field: &'static str,
    pub(crate) routine_hosts_field: &'static str,
    /// Human-readable label for a built-in tool a routine check may call.
    pub(crate) routine_tool_label: fn(&str) -> Option<&'static str>,
    /// The titles and labels of cards that add, edit, or remove a connector.
    pub(crate) asking_to_add_connector: &'static str,
    pub(crate) asking_to_edit_connector: &'static str,
    pub(crate) asking_to_remove_connector: &'static str,
    pub(crate) connector_name_field: &'static str,
    pub(crate) connector_description_field: &'static str,
    pub(crate) connector_access_field: &'static str,
    pub(crate) connector_hosts_field: &'static str,
    pub(crate) connector_secrets_field: &'static str,
    pub(crate) connector_note_field: &'static str,
    pub(crate) connector_access_read_only: &'static str,
    pub(crate) connector_access_write: &'static str,
    pub(crate) connector_access_read_write: &'static str,
    pub(crate) connector_remove_mcp_note: &'static str,
    pub(crate) connector_remove_custom_note: &'static str,
    /// The title of a card where a coding agent doing a job dotori handed out asks leave.
    pub(crate) asking_in_sub_session: &'static str,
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
    pub(crate) act_in: fn(&str) -> String,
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
    /// Under a skill that is bound to the given origin.
    pub(crate) skill_origin_note: fn(&str) -> String,
    /// How a file of a skill that is replaced changes.
    pub(crate) skill_added: &'static str,
    pub(crate) skill_changed: &'static str,
    pub(crate) skill_removed: &'static str,
    /// The button under the first rows of a long text, which shows all of it, and the one that
    /// folds it back.
    pub(crate) show_whole: &'static str,
    pub(crate) show_less: &'static str,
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
    /// The composer's microphone button, which starts writing down what the owner says.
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
    pub(crate) waiting_cards: fn(usize) -> String,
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
    /// A sent file's second line while it comes from the PC that has it.
    pub(crate) file_coming: &'static str,
    /// The buttons over a picture the owner looks at large: the one before it and the one after
    /// it among the pictures it came with, and opening it in the app the system opens it with.
    pub(crate) picture_before: &'static str,
    pub(crate) picture_after: &'static str,
    pub(crate) picture_elsewhere: &'static str,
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
    pub(crate) vault_field: &'static str,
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
    pub(crate) yes_value: &'static str,
    pub(crate) no_value: &'static str,
    pub(crate) to_field: &'static str,
    pub(crate) cc_field: &'static str,
    pub(crate) bcc_field: &'static str,
    pub(crate) subject_field: &'static str,
    pub(crate) message_field: &'static str,
    pub(crate) channel_field: &'static str,
    pub(crate) query_field: &'static str,
    pub(crate) date_field: &'static str,
    pub(crate) time_field: &'static str,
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
    /// Who a record on a forget card comes from, when it has no sender: the assistant, a tool or
    /// a sub-session.
    pub(crate) record_assistant: &'static str,
    pub(crate) record_tool: &'static str,
    pub(crate) record_sub_session: &'static str,
    /// What a forget card shows for a record whose text is only in the original record.
    pub(crate) record_elsewhere: &'static str,
    /// What a chat room's card says when a value on it was shortened, since only the window shows
    /// it whole.
    pub(crate) whole_on_pc: &'static str,
    /// What someone else in a chat room is told when they press the owner's button, given the
    /// owner's name.
    pub(crate) only_owner: fn(&str) -> String,
    /// Where a chat room's owner picks from the accounts left, naming the assistant's window.
    pub(crate) rest_on_pc: fn() -> String,
    /// The checkbox that keeps a login card's account in the vault, given the host.
    pub(crate) keep_account: fn(&str) -> String,
    /// The field for the id a login card with no id field keeps its account under.
    pub(crate) keep_id: &'static str,
    /// The button that opens the drawer of routines, memory, skills and the settings.
    pub(crate) menu: &'static str,
    /// The heading of the drawer's topics list.
    pub(crate) side_topics: &'static str,
    /// The action that creates a new topic inside the drawer.
    pub(crate) new_topic: &'static str,
    /// The placeholder of the inline field for a new topic's name.
    pub(crate) new_topic_name: &'static str,
    /// The confirm button label when creating a new topic.
    pub(crate) create_topic: &'static str,
    /// The button on a topic's row that opens its menu.
    pub(crate) topic_more: &'static str,
    /// The title of the card for a topic's own instructions, given its name.
    pub(crate) topic_instructions: fn(&str) -> String,
    /// What stands where a channel's answer would be, when its work ended without one.
    pub(crate) ended_without_words: &'static str,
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
    /// What a secret the owner gives for commands is used for, without and with its hosts.
    pub(crate) form_commands: &'static str,
    pub(crate) form_commands_at: fn(&str) -> String,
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
    pub(crate) job_stopped: &'static str,
    pub(crate) job_stopping: &'static str,
    /// The PC that runs it is out of reach.
    pub(crate) job_away: &'static str,
    pub(crate) job_failed: &'static str,
    /// The coding agent's plan had no usage left, and no time to come is known when it has some.
    pub(crate) job_no_model: &'static str,
    pub(crate) job_limited: &'static str,
    pub(crate) job_limited_today: fn(&str) -> String,
    pub(crate) job_limited_tomorrow: fn(&str) -> String,
    /// From the day and the time.
    pub(crate) job_limited_on: fn(&str, &str) -> String,
    pub(crate) job_stop: &'static str,
    /// The heads of all a job's steps, with how many there were, and of the brief it was handed.
    pub(crate) job_steps: &'static str,
    pub(crate) job_count: fn(u32) -> String,
    pub(crate) job_agent: &'static str,
    pub(crate) job_brief: &'static str,
}

pub(crate) const KOREAN: Chat = Chat {
    back: "대화",
    declined: "거절했어요",
    expired: "요청이 만료됐어요. 다시 부탁해 보세요.",
    decline: "거절",
    allow: "승인",
    allow_app: "이 앱은 자동 승인",
    asking: "이 작업을 실행할까요?",
    asking_to_write_file: "이 파일을 저장할까요?",
    asking_to_edit_file: "이 파일을 수정할까요?",
    asking_to_erase: "이 기억을 삭제할까요?",
    asking_to_add_skill: "이 스킬을 만들까요?",
    asking_to_edit_skill: "이 스킬을 수정할까요?",
    asking_to_remove_skill: "이 스킬을 삭제할까요?",
    asking_to_fetch_skill: "인터넷에서 이 스킬을 가져올까요?",
    asking_to_upload: "이 파일을 업로드할까요?",
    asking_to_act: "이 창을 조작할까요?",
    asking_to_remember: "이 내용을 기억할까요?",
    asking_to_change_instructions: "지침을 변경할까요?",
    asking_to_add_routine: "이 루틴을 만들까요?",
    asking_to_change_routine: "루틴을 이렇게 변경할까요?",
    asked_to_run: "명령 실행",
    asked_to_write_file: "파일 저장",
    asked_to_edit_file: "파일 수정",
    asked_to_erase: "기억 삭제",
    asked_to_add_skill: "스킬 만들기",
    asked_to_edit_skill: "스킬 수정",
    asked_to_remove_skill: "스킬 삭제",
    asked_to_fetch_skill: "스킬 가져오기",
    asked_to_upload: "파일 업로드",
    asked_to_act: "창 조작",
    asked_to_remember: "새 기억",
    asked_to_change_instructions: "지침 변경",
    asked_to_add_routine: "루틴 만들기",
    asked_to_change_routine: "루틴 변경",
    asked_to_add_connector: "커넥터 추가",
    asked_to_edit_connector: "커넥터 변경",
    asked_to_remove_connector: "커넥터 삭제",
    asked_in_sub_session: "맡긴 작업의 요청",
    asked: "작업 실행",
    routine_name_field: "루틴",
    routine_schedule_field: "실행 시간",
    routine_description_field: "설명",
    routine_deliver_field: "결과를 보낼 곳",
    routine_secrets_field: "금고",
    routine_tools_field: "도구",
    routine_hosts_field: "접속하는 곳",
    routine_tool_label: |tool| match tool {
        "read_file" => Some("파일 읽기"),
        "read_document" => Some("문서 읽기"),
        "read_desktop" => Some("열린 창 읽기"),
        "screenshot_desktop" => Some("화면 캡처"),
        "act_on_desktop" => Some("창 조작"),
        "read_page" => Some("웹 페이지 읽기"),
        "run_in_browser" => Some("브라우저 조작"),
        "fill_login" => Some("자동 로그인"),
        "fetch_url" => Some("웹 요청"),
        "search_memory" => Some("기억 검색"),
        "search_web" => Some("웹 검색"),
        "read_skill" => Some("스킬 읽기"),
        _ => None,
    },
    asking_to_add_connector: "이 커넥터를 추가할까요?",
    asking_to_edit_connector: "커넥터를 이렇게 바꿀까요?",
    asking_to_remove_connector: "이 커넥터를 삭제할까요?",
    connector_name_field: "커넥터",
    connector_description_field: "설명",
    connector_access_field: "권한",
    connector_hosts_field: "접속하는 곳",
    connector_secrets_field: "금고",
    connector_note_field: "참고",
    connector_access_read_only: "읽기 전용",
    connector_access_write: "쓰기 (실행 전 승인)",
    connector_access_read_write: "읽기, 쓰기 (쓰기는 실행 전 승인)",
    connector_remove_mcp_note: "저장된 로그인과 토큰도 함께 삭제돼요",
    connector_remove_custom_note: "금고에 저장한 비밀값은 그대로 남아요",
    asking_in_sub_session: "맡긴 작업에서 이 작업을 실행할까요?",
    job_field: "맡긴 작업",
    details_field: "내용",
    paths_field: "위치",
    fact_field: "기억할 내용",
    fact_about_field: "관련 대상",
    action_field: "작업",
    text_field: "입력할 내용",
    act_in: |app| format!("{app}에서"),
    act_press: |place, called| format!("{place} '{called}' 클릭"),
    act_double_click: |place, called| format!("{place} '{called}' 더블클릭"),
    act_set_text: |place, called| format!("{place} '{called}'에 텍스트 입력"),
    act_focus: |place, called| format!("{place} '{called}'로 커서 이동"),
    act_key: |place, called, key| format!("{place} '{called}'에서 {key} 키 입력"),
    act_spot: |place| format!("{place} 사진에 표시한 위치 클릭"),
    act_spot_double: |place| format!("{place} 사진에 표시한 위치 더블클릭"),
    skill_name_field: "이름",
    skill_description_field: "설명",
    skill_source_field: "출처",
    skill_files_field: "다른 파일",
    skill_origin_note: |origin| format!("{origin}에서만 사용하는 스킬이에요"),
    skill_added: "새 파일",
    skill_changed: "바뀐 파일",
    skill_removed: "삭제된 파일",
    show_whole: "전체 보기",
    show_less: "접기",
    related_records: |count| format!("함께 삭제할 기록 {count}개"),
    more_records: |count| format!("{count}개 더 보기"),
    in_browser: "브라우저 창에서 진행하고 있어요",
    in_browser_hint: || {
        format!(
            "마치면 \"완료\"를 누르거나 브라우저 창을 닫아 주세요. {} 이어서 할게요.",
            called(Particle::Subject)
        )
    },
    show_browser: "브라우저 창 보기",
    browser_done: "완료",
    log_in_to: |site| format!("{site}에 로그인해 주세요"),
    login_name: "아이디",
    login_secret: "비밀번호",
    login_wrong: "아이디나 비밀번호가 올바르지 않아요. 다시 입력해 주세요.",
    login_kept: "이 페이지에만 전달하고 대화 기록에는 남기지 않아요",
    login_in_browser: "브라우저에서 로그인",
    cancel: "취소",
    log_in: "로그인",
    finish_in_browser: "브라우저에서 마무리해 주세요",
    later: "나중에",
    open_browser: "브라우저 열기",
    could_not_start: "시작하지 못했어요",
    open_again: "앱을 다시 실행해 보세요",
    closed: || {
        format!(
            "{} 연결이 끊겼어요. 다시 연결하고 있어요.",
            called(Particle::With)
        )
    },
    unreachable: || {
        format!(
            "{} 연결할 수 없어요. 다시 연결하고 있어요.",
            called(Particle::With)
        )
    },
    not_connected: || {
        format!(
            "{} 연결하지 못했어요. 다시 시도하고 있어요.",
            called(Particle::With)
        )
    },
    other_build: || {
        format!(
            "창과 버전이 다른 {} 실행되고 있어요. 종료한 뒤 다시 실행해 보세요.",
            called(Particle::Subject)
        )
    },
    welcome: "무엇을 도와드릴까요?",
    attach: "파일 첨부",
    dictate: "음성 입력",
    microphone_failed: "마이크를 사용하지 못했어요. 시스템 설정에서 마이크 권한을 확인해 보세요.",
    dictation_failed: "음성을 글로 옮기지 못했어요. 다시 시도해 보세요.",
    find: "대화 검색",
    find_none: "일치하는 대화가 없어요",
    find_failed: "지난 대화를 불러오지 못했어요",
    to_latest: "맨 아래로 이동",
    waiting_cards: |count| format!("기다리는 카드 {count}"),
    take_off: "제거",
    reply: "답글",
    reply_off: "답글 취소",
    me: "나",
    file_gone: "이동했거나 삭제한 파일",
    file_coming: "가져오고 있어요",
    picture_before: "이전 사진",
    picture_after: "다음 사진",
    picture_elsewhere: "다른 앱으로 열기",
    succeeded: "성공했어요",
    failed: "실패했어요",
    declined_not_run: "거절해서 실행하지 않았어요",
    already_settled: "이미 처리한 요청이라 실행하지 않았어요",
    result: "결과",
    error: "오류",
    stdout: "결과",
    stderr: "오류",
    only_the_end: "(끝부분만 보여요)",
    left_running: "(명령이 남긴 프로세스가 아직 출력하고 있어요)",
    purpose_field: "목적",
    command_field: "명령",
    vault_field: "금고에서 쓰는 값",
    folder_field: "폴더",
    path_field: "파일",
    title_field: "제목",
    url_field: "주소",
    code_field: "코드",
    files_field: "파일",
    site_field: "사이트",
    content_field: "내용",
    input_field: "입력값",
    empty_value: "(비어 있어요)",
    yes_value: "예",
    no_value: "아니오",
    to_field: "받는 사람",
    cc_field: "참조",
    bcc_field: "숨은 참조",
    subject_field: "제목",
    message_field: "메시지",
    channel_field: "채널",
    query_field: "검색어",
    date_field: "날짜",
    time_field: "시간",
    old_field: "기존 내용",
    new_field: "새 내용",
    all_field: "모두 바꾸기",
    facts_shown_field: "삭제할 기억",
    records_shown_field: "삭제할 기록",
    carriers_shown_field: "함께 삭제할 기록",
    counted_field: "삭제할 항목",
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
    decision_channel: "승인 내역",
    tool_row: "도구",
    decided_by: |owner, allowed| {
        if allowed {
            format!("{owner} 님이 승인했어요")
        } else {
            format!("{owner} 님이 거절했어요")
        }
    },
    sent_by_dm: "승인 요청을 DM으로 보냈어요",
    spot_in_window: "클릭할 위치를 대화창의 사진에서 확인하고 승인해 주세요",
    no_answer: "답변하지 못했어요",
    retry: "다시 시도",
    open_settings: "설정 열기",
    details: "자세히",
    retried_by: |owner| format!("{owner} 님이 다시 시도했어요"),
    sealed_notice: "새 소식이 있어요",
    failure_reason: |failure| match failure {
        Failure::Key => "모델 서버가 API 키를 거절했어요. 설정에서 키를 다시 입력해 주세요.",
        Failure::Missing => {
            "모델 서버에서 이 모델이나 주소를 찾지 못했어요. 설정에서 주소와 모델 이름을 확인해 보세요."
        }
        Failure::Busy => "지금 모델 서버에 요청이 많아요. 잠시 뒤에 다시 시도해 보세요.",
        Failure::Unreachable => "모델 서버에 연결하지 못했어요. 인터넷 연결을 확인해 보세요.",
        Failure::Unfinished => "모델이 답변을 제대로 보내지 않았어요",
        Failure::Other => "모델 서버가 요청을 거절했어요",
        Failure::NoAgent => {
            "대화에 사용할 코딩 에이전트를 어느 PC에서도 찾지 못했어요. PC에 설치하거나 설정에서 다른 AI를 선택해 주세요."
        }
    },
    failure_reason_away: |failure| match failure {
        Failure::Key => {
            Some("모델 서버가 API 키를 거절했어요. PC의 설정 창에서 키를 다시 입력해 주세요.")
        }
        Failure::Missing => Some(
            "모델 서버에서 이 모델이나 주소를 찾지 못했어요. PC의 설정 창에서 주소와 모델 이름을 확인해 보세요.",
        ),
        Failure::Other => {
            Some("모델 서버가 요청을 거절했어요. 이유는 PC의 대화창에서 확인해 보세요.")
        }
        Failure::NoAgent => Some(
            "대화에 사용할 코딩 에이전트를 어느 PC에서도 찾지 못했어요. PC에 설치하거나 PC의 설정 창에서 다른 AI를 선택해 주세요.",
        ),
        Failure::Busy | Failure::Unreachable | Failure::Unfinished => None,
    },
    card_on_pc: |host, log_in| {
        let kind = if log_in { "로그인" } else { "입력" };
        format!(
            "PC의 {} 창에 {host} {kind} 카드를 표시했어요",
            identity::name()
        )
    },
    input_card_on_pc: || format!("PC의 {} 창에 입력 카드를 표시했어요", identity::name()),
    log_in_with_kept: |host, site| format!("금고의 {host} ({site}) 계정으로 로그인해도 될까요?"),
    log_in_note: |subject, host, path| {
        format!("{subject} {host}{path}에 직접 입력해요. AI에게는 비밀번호를 보여 주지 않아요.")
    },
    choose_account: "계정 선택",
    account: "계정",
    stop_asking: "이 계정으로 자동 로그인",
    log_in_and_stop_asking: "로그인 (다음부터 자동)",
    log_in_as: |id| format!("{id} 계정으로 로그인"),
    log_in_without_id: "아이디 없는 계정으로 로그인",
    without_id: "아이디 없이",
    record_assistant: "비서",
    record_tool: "도구 결과",
    record_sub_session: "서브 세션 결과",
    record_elsewhere: "(내용은 원본 기록에만 있어요)",
    whole_on_pc: "전체 내용은 PC의 대화창에서 확인해 보세요",
    only_owner: |owner| format!("이 버튼은 {owner} 님만 누를 수 있어요"),
    rest_on_pc: || format!("나머지는 PC의 {} 창에서 선택해 주세요", identity::name()),
    keep_account: |host| format!("{host} 계정을 금고에 저장"),
    keep_id: "저장할 아이디",
    menu: "메뉴",
    side_topics: "채널",
    new_topic: "새 채널",
    new_topic_name: "채널 이름",
    create_topic: "만들기",
    topic_more: "더보기",
    topic_instructions: |name| format!("{name} 채널 지침"),
    ended_without_words: "따로 남긴 말 없이 일이 끝났어요",
    side_routines: "다음 루틴",
    side_remembered: "최근 기억",
    side_skills: "최근 스킬",
    pressed: |label| format!("{} 눌렀어요", followed(label, Particle::Object)),
    code_entered: "인증번호를 입력했어요",
    filled: |title| format!("{title} 정보를 입력했어요"),
    linked: |site| format!("{site} 계정을 연동했어요"),
    unlink_in_vault: "연동은 설정의 금고에서 언제든 해제할 수 있어요",
    chose_later: "나중에 하기로 했어요",
    lapsed: |title| format!("{title} 카드는 응답이 없어 닫았어요"),
    logged_in_with_kept: |site| format!("금고의 {site} 계정으로 로그인했어요"),
    login_declined: |site| format!("{site} 로그인을 거절했어요"),
    form_title: |name, login| {
        if login {
            format!("{name} 아이디와 비밀번호를 입력해 주세요")
        } else {
            format!("{name} 토큰을 입력해 주세요")
        }
    },
    form_hosts: |hosts| format!("{hosts}에만 전송해요"),
    form_commands: "명령을 실행할 때 사용해요",
    form_commands_at: |hosts| format!("명령을 실행할 때 사용해요 ({hosts} 접속용)"),
    form_replaces_same: "같은 이름으로 저장한 값을 대체해요",
    form_replaces: |hosts| format!("{hosts}에 전송하던 같은 이름의 값을 대체해요"),
    form_value: "토큰이나 키",
    form_keep: "저장",
    form_kept: |name, login| {
        if login {
            format!("{name} 계정을 금고에 저장했어요")
        } else {
            format!("{name} 토큰을 금고에 저장했어요")
        }
    },
    form_failed: "금고에 저장하지 못했어요. 다시 부탁해 보세요.",
    grant_line: |name, hosts| format!("{name}: {hosts}에만 전송해요"),
    connector_title: |name| format!("{name} 커넥터를 연결할까요?"),
    connect: "연결",
    connector_kept: |name| format!("{name} 커넥터를 연결했어요"),
    connector_failed: "커넥터를 추가하지 못했어요. 다시 부탁해 보세요.",
    connector_needs_client_id: "이 서버는 미리 등록한 앱으로만 로그인할 수 있어요. 설정의 커넥터에서 클라이언트 ID를 입력하고 추가해 주세요.",
    job_step: |step| match step {
        Step::Search(words) => format!(
            "{} 검색했어요",
            followed(&format!("'{words}'"), Particle::Object)
        ),
        Step::Open(site) => format!("{site}에서 페이지를 열었어요"),
        Step::Read(file) => format!("{} 읽었어요", followed(file, Particle::Object)),
        Step::Write(file) => format!("{} 작성했어요", followed(file, Particle::Object)),
        Step::Change(file) => format!("{} 수정했어요", followed(file, Particle::Object)),
        Step::Look => String::from("파일을 찾아봤어요"),
        Step::Run => String::from("명령을 실행했어요"),
        Step::Browse => String::from("브라우저로 페이지를 봤어요"),
        Step::Recall => String::from("지난 대화를 찾아봤어요"),
        Step::Find(name, words) => format!(
            "{name}에서 {} 검색했어요",
            followed(&format!("'{words}'"), Particle::Object)
        ),
        Step::Use(name) => format!("{} 사용했어요", followed(name, Particle::Object)),
    },
    job_handed: |name| format!("{} 작업을 맡겼어요", followed(name, Particle::Subject)),
    job_waiting: "작업을 맡기고 있어요",
    job_started: "작업을 시작했어요",
    job_finished: "완료했어요",
    job_stopped: "중지했어요",
    job_stopping: "중지하고 있어요",
    job_away: "PC와 연결이 끊겼어요",
    job_failed: "완료하지 못했어요",
    job_no_model: "고른 모델을 쓸 수 없어요. 설정에서 바꿔 주세요.",
    job_limited: "사용 한도에 걸렸어요",
    job_limited_today: |clock| format!("사용 한도에 걸렸어요. {clock}에 풀려요."),
    job_limited_tomorrow: |clock| format!("사용 한도에 걸렸어요. 내일 {clock}에 풀려요."),
    job_limited_on: |day, clock| format!("사용 한도에 걸렸어요. {day} {clock}에 풀려요."),
    job_stop: "중지",
    job_steps: "과정",
    job_count: |count| format!("{count}단계"),
    job_agent: "에이전트",
    job_brief: "프롬프트",
};

pub(crate) const ENGLISH: Chat = Chat {
    back: "Chat",
    declined: "Declined",
    expired: "This request expired. Ask me again.",
    decline: "Decline",
    allow: "Approve",
    allow_app: "Auto-approve this app",
    asking: "Can I do this?",
    asking_to_write_file: "Can I save this file?",
    asking_to_edit_file: "Can I edit this file?",
    asking_to_erase: "Can I delete this memory?",
    asking_to_add_skill: "Can I save this skill?",
    asking_to_edit_skill: "Can I change this skill?",
    asking_to_remove_skill: "Can I delete this skill?",
    asking_to_fetch_skill: "Can I add this skill from the internet?",
    asking_to_upload: "Can I upload these files?",
    asking_to_act: "Can I use this window?",
    asking_to_remember: "Can I remember this?",
    asking_to_change_instructions: "Can I change my instructions?",
    asking_to_add_routine: "Can I set up this routine?",
    asking_to_change_routine: "Can I change the routine to this?",
    asked_to_run: "Command",
    asked_to_write_file: "Save a file",
    asked_to_edit_file: "Edit a file",
    asked_to_erase: "Delete a memory",
    asked_to_add_skill: "Save a skill",
    asked_to_edit_skill: "Change a skill",
    asked_to_remove_skill: "Delete a skill",
    asked_to_fetch_skill: "Add a skill",
    asked_to_upload: "Upload files",
    asked_to_act: "Use a window",
    asked_to_remember: "New memory",
    asked_to_change_instructions: "Change instructions",
    asked_to_add_routine: "Set up a routine",
    asked_to_change_routine: "Change a routine",
    asked_to_add_connector: "Add a connector",
    asked_to_edit_connector: "Update a connector",
    asked_to_remove_connector: "Remove a connector",
    asked_in_sub_session: "Request from a job",
    asked: "Action",
    routine_name_field: "Routine",
    routine_schedule_field: "When",
    routine_description_field: "Description",
    routine_deliver_field: "Also send results to",
    routine_secrets_field: "Vault",
    routine_tools_field: "Tools",
    routine_hosts_field: "Connects to",
    routine_tool_label: |tool| match tool {
        "read_file" => Some("Read files"),
        "read_document" => Some("Read documents"),
        "read_desktop" => Some("Read open windows"),
        "screenshot_desktop" => Some("Take screenshots"),
        "act_on_desktop" => Some("Use open windows"),
        "read_page" => Some("Read web pages"),
        "run_in_browser" => Some("Use browser"),
        "fill_login" => Some("Automatic login"),
        "fetch_url" => Some("Fetch web pages"),
        "search_memory" => Some("Search memories"),
        "search_web" => Some("Web search"),
        "read_skill" => Some("Read skills"),
        _ => None,
    },
    asking_to_add_connector: "Can I add this connector?",
    asking_to_edit_connector: "Can I update this connector?",
    asking_to_remove_connector: "Can I remove this connector?",
    connector_name_field: "Connector",
    connector_description_field: "Description",
    connector_access_field: "Access",
    connector_hosts_field: "Connects to",
    connector_secrets_field: "Vault",
    connector_note_field: "Note",
    connector_access_read_only: "Read-only",
    connector_access_write: "Write (asks for approval)",
    connector_access_read_write: "Read and write (asks for approval to write)",
    connector_remove_mcp_note: "Saved logins and tokens for this connector will also be removed.",
    connector_remove_custom_note: "Saved secrets in the vault stay.",
    asking_in_sub_session: "Can the job I handed out do this?",
    job_field: "Job",
    details_field: "Details",
    paths_field: "Where",
    fact_field: "What to remember",
    fact_about_field: "About",
    action_field: "Action",
    text_field: "Text",
    act_in: |app| format!("in {app}"),
    act_press: |place, called| format!("Press \"{called}\" {place}"),
    act_double_click: |place, called| format!("Double-click \"{called}\" {place}"),
    act_set_text: |place, called| format!("Type in \"{called}\" {place}"),
    act_focus: |place, called| format!("Move the cursor to \"{called}\" {place}"),
    act_key: |place, called, key| format!("Press {key} in \"{called}\" {place}"),
    act_spot: |place| format!("Click the marked spot {place}"),
    act_spot_double: |place| format!("Double-click the marked spot {place}"),
    skill_name_field: "Name",
    skill_description_field: "Description",
    skill_source_field: "Source",
    skill_files_field: "Other files",
    skill_origin_note: |origin| format!("Bound to {origin}"),
    skill_added: "New",
    skill_changed: "Changed",
    skill_removed: "Removed",
    show_whole: "Show all",
    show_less: "Show less",
    related_records: |count| {
        if count == 1 {
            String::from("1 record deleted with it")
        } else {
            format!("{count} records deleted with it")
        }
    },
    more_records: |count| format!("Show {count} more"),
    in_browser: "In progress in the browser window",
    in_browser_hint: || {
        String::from(
            "When you're done, select \"I'm done\" or close the browser window. I'll take it from there.",
        )
    },
    show_browser: "Show browser window",
    browser_done: "Done",
    log_in_to: |site| format!("Log in to {site}"),
    login_name: "Username",
    login_secret: "Password",
    login_wrong: "That username or password didn't work. Try again.",
    login_kept: "I pass this only to the page and keep it out of the chat history.",
    login_in_browser: "Log in in the browser",
    cancel: "Cancel",
    log_in: "Log in",
    finish_in_browser: "Finish this in the browser",
    later: "Later",
    open_browser: "Open browser",
    could_not_start: "Couldn't start.",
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
    dictation_failed: "Couldn't turn your speech into text. Try again.",
    find: "Search messages",
    find_none: "No matches",
    find_failed: "Couldn't load past messages.",
    to_latest: "Scroll to bottom",
    waiting_cards: |count| match count {
        1 => String::from("1 card waiting"),
        count => format!("{count} cards waiting"),
    },
    take_off: "Remove",
    reply: "Reply",
    reply_off: "Cancel reply",
    me: "You",
    file_gone: "Moved or deleted",
    file_coming: "Downloading",
    picture_before: "Previous picture",
    picture_after: "Next picture",
    picture_elsewhere: "Open in another app",
    succeeded: "Succeeded",
    failed: "Failed",
    declined_not_run: "Declined, so I didn't run it",
    already_settled: "Already handled, so I didn't run it",
    result: "Result",
    error: "Error",
    stdout: "Result",
    stderr: "Errors",
    only_the_end: "(showing only the end)",
    left_running: "(a process the command left behind is still writing here)",
    purpose_field: "Purpose",
    command_field: "Command",
    vault_field: "From the vault",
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
    yes_value: "Yes",
    no_value: "No",
    to_field: "To",
    cc_field: "Cc",
    bcc_field: "Bcc",
    subject_field: "Subject",
    message_field: "Message",
    channel_field: "Channel",
    query_field: "Query",
    date_field: "Date",
    time_field: "Time",
    old_field: "Old text",
    new_field: "New text",
    all_field: "Replace all",
    facts_shown_field: "Memories to delete",
    records_shown_field: "Records to delete",
    carriers_shown_field: "Also deleted",
    counted_field: "To delete",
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
            format!("{owner} approved it")
        } else {
            format!("{owner} declined it")
        }
    },
    sent_by_dm: "I sent you a DM to approve.",
    spot_in_window: "See where it clicks in the chat window, and approve it there.",
    no_answer: "I couldn't answer",
    retry: "Try again",
    open_settings: "Open settings",
    details: "Details",
    retried_by: |owner| format!("{owner} tried again"),
    sealed_notice: "New activity",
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
            "No PC has the coding agent you chose for the chat. Install it, or choose another in settings."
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
            "No PC has the coding agent you chose for the chat. Install it on a PC, or choose another in the settings window on your PC.",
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
        format!("I fill in the login on {host}{path} myself. The AI never sees the password.")
    },
    choose_account: "Choose an account",
    account: "Account",
    stop_asking: "Log in automatically with this account",
    log_in_and_stop_asking: "Log in (automatic next time)",
    log_in_as: |id| format!("Log in as {id}"),
    log_in_without_id: "Log in with the account without a username",
    without_id: "no username",
    record_assistant: "Assistant",
    record_tool: "Tool result",
    record_sub_session: "Sub-session result",
    record_elsewhere: "(Only the original record has the text.)",
    whole_on_pc: "The chat window on your PC shows all of it.",
    only_owner: |owner| format!("Only {owner} can press this button."),
    rest_on_pc: || {
        format!(
            "Pick from the rest in the {} window on your PC.",
            identity::name()
        )
    },
    keep_account: |host| format!("Save the {host} account in the vault"),
    keep_id: "Username to save",
    menu: "Menu",
    side_topics: "Channels",
    new_topic: "New channel",
    new_topic_name: "Channel name",
    create_topic: "Add",
    topic_more: "More",
    topic_instructions: |name| format!("Instructions for {name}"),
    ended_without_words: "The work ended without a message",
    side_routines: "Upcoming routines",
    side_remembered: "Recent memories",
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
            format!("Enter the username and password for {name}")
        } else {
            format!("Enter the {name} token")
        }
    },
    form_hosts: |hosts| format!("Only sent to {hosts}"),
    form_commands: "Used when running commands",
    form_commands_at: |hosts| format!("Used when running commands (to connect to {hosts})"),
    form_replaces_same: "Replaces the value saved under the same name.",
    form_replaces: |hosts| {
        format!("Replaces the value saved under the same name, sent to {hosts}.")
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
        Step::Find(name, words) => format!("Searched {name} for '{words}'"),
        Step::Use(name) => format!("Used {name}"),
    },
    job_handed: |name| format!("{name} handed off a job"),
    job_waiting: "Handing off the job",
    job_started: "Started",
    job_finished: "Done",
    job_stopped: "Stopped",
    job_stopping: "Stopping",
    job_away: "The PC is disconnected",
    job_failed: "Couldn't finish",
    job_no_model: "The chosen model isn't available. Change it in settings.",
    job_limited: "Hit the usage limit",
    job_limited_today: |clock| format!("Hit the usage limit. It resets at {clock}."),
    job_limited_tomorrow: |clock| format!("Hit the usage limit. It resets tomorrow at {clock}."),
    job_limited_on: |day, clock| format!("Hit the usage limit. It resets on {day} at {clock}."),
    job_stop: "Stop",
    job_steps: "Steps",
    job_count: |count| {
        if count == 1 {
            String::from("1 step")
        } else {
            format!("{count} steps")
        }
    },
    job_agent: "Agent",
    job_brief: "Prompt",
};
