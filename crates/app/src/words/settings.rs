use crate::identity;
use crate::identity::Particle;
use dotori_connectors::channel::link::Block;
use dotori_connectors::channel::link::Link;
use dotori_mcp::oauth::Snag;
use dotori_mcp::relay::Trouble;

use crate::words::Bit;
use crate::words::Bit::Address;
use crate::words::Bit::Said;
use crate::words::Linked;

const BOT_FATHER: Bit = Bit::Named {
    shown: "@BotFather",
    page: "https://t.me/BotFather",
};

const USER_INFO_BOT: Bit = Bit::Named {
    shown: "@userinfobot",
    page: "https://t.me/userinfobot",
};

#[derive(Debug)]
pub(crate) struct EffortWords {
    pub(crate) none: &'static str,
    pub(crate) minimal: &'static str,
    pub(crate) low: &'static str,
    pub(crate) medium: &'static str,
    pub(crate) high: &'static str,
    pub(crate) xhigh: &'static str,
    pub(crate) max: &'static str,
}

/// Strings of the settings window and the checks it makes before saving.
#[derive(Debug)]
pub(crate) struct Settings {
    pub(crate) key_needed: &'static str,
    /// The group of sections about the assistant itself, named after it.
    pub(crate) group_assistant: fn() -> String,
    /// The group of the model and sub-session sections.
    pub(crate) group_ai: &'static str,
    /// The group of the messenger, connector, vault and device sections.
    pub(crate) group_connections: &'static str,
    /// The section of the name, the picture and the instructions.
    pub(crate) profile: &'static str,
    /// The section of the theme, the language, the time zone and the browser.
    pub(crate) general: &'static str,
    /// The section of Slack, Telegram and Discord.
    pub(crate) messengers: &'static str,
    /// The section of the chat model and the embedding model.
    pub(crate) models: &'static str,
    pub(crate) model_title: &'static str,
    /// The model that replies in the conversation.
    pub(crate) chat_model: &'static str,
    pub(crate) chat_by: &'static str,
    pub(crate) chat_by_model: &'static str,
    pub(crate) chat_by_gone: &'static str,
    /// The model that does the background work: summaries, memory and site skills.
    pub(crate) summary_model: &'static str,
    /// The summary model's pick that follows the chat model, for a provider with no model of its
    /// own for it.
    pub(crate) same_as_chat: &'static str,
    /// The section of the runner that takes sub-sessions.
    pub(crate) sub_sessions: &'static str,
    pub(crate) sub_sessions_title: &'static str,
    pub(crate) sub_sessions_about: &'static str,
    pub(crate) claude_code: &'static str,
    pub(crate) codex: &'static str,
    pub(crate) opencode: &'static str,
    pub(crate) pi: &'static str,
    pub(crate) gemini: &'static str,
    pub(crate) antigravity: &'static str,
    pub(crate) runner_about_claude: &'static str,
    pub(crate) runner_about_codex: &'static str,
    pub(crate) runner_about_opencode: &'static str,
    pub(crate) runner_about_pi: &'static str,
    pub(crate) runner_about_gemini: &'static str,
    pub(crate) runner_about_antigravity: &'static str,
    pub(crate) provider_name: &'static str,
    pub(crate) provider_name_example: &'static str,
    pub(crate) provider_label_problem: &'static str,
    pub(crate) provider_new: &'static str,
    pub(crate) provider_cancel: &'static str,
    pub(crate) provider_add: &'static str,
    pub(crate) provider_save: &'static str,
    pub(crate) provider_default_model: &'static str,
    pub(crate) provider_skip_permissions: &'static str,
    pub(crate) provider_skip_permissions_about: &'static str,
    pub(crate) account: &'static str,
    pub(crate) account_default: &'static str,
    pub(crate) account_default_detail: &'static str,
    /// The account a sign-in made before the agent told its name, or one that never finished.
    pub(crate) account_unnamed: &'static str,
    pub(crate) account_add: &'static str,
    pub(crate) account_active: &'static str,
    pub(crate) account_waiting: &'static str,
    pub(crate) account_starting: &'static str,
    pub(crate) account_code_hint: &'static str,
    pub(crate) account_code_enter: &'static str,
    pub(crate) account_code_help: &'static str,
    pub(crate) account_continue: &'static str,
    pub(crate) account_cancel: &'static str,
    pub(crate) account_login_failed: &'static str,
    /// Why a sign-in could not start: the agent is not installed.
    pub(crate) account_login_missing: &'static str,
    pub(crate) account_login_unstarted: &'static str,
    pub(crate) account_code_failed: &'static str,
    pub(crate) account_signed_in: &'static str,
    /// The state of an agent that is installed, whose sign-in dotori does not check.
    pub(crate) account_present: &'static str,
    /// The state of a provider signed in to a named plan, such as ChatGPT.
    pub(crate) account_signed_in_with: fn(&str) -> String,
    pub(crate) account_needs_login: &'static str,
    pub(crate) account_missing: &'static str,
    pub(crate) account_failed: &'static str,
    pub(crate) openai_compatible: &'static str,
    pub(crate) model: &'static str,
    /// What the model picker shows before a model is chosen.
    pub(crate) choose_model: &'static str,
    /// The mark next to the choice a setting left unset takes.
    pub(crate) default_pick: &'static str,
    /// The line in a searched list when nothing matches.
    pub(crate) no_match: &'static str,
    /// What the search field in a long list shows before anything is typed.
    pub(crate) search: &'static str,
    pub(crate) zone_title: &'static str,
    pub(crate) zone_about: &'static str,
    pub(crate) models_need_address: &'static str,
    pub(crate) models_need_key: &'static str,
    pub(crate) models_asking: &'static str,
    pub(crate) models_none: &'static str,
    pub(crate) models_failed: &'static str,
    pub(crate) base_url: &'static str,
    pub(crate) api_key: &'static str,
    pub(crate) effort: &'static str,
    pub(crate) efforts: EffortWords,
    pub(crate) context_window: &'static str,
    pub(crate) summary_context_window: &'static str,
    pub(crate) max_tokens: &'static str,
    /// The placeholder of an empty reply limit for an OpenAI compatible server.
    pub(crate) server_chooses: &'static str,
    /// The refusal of a capacity that is not a whole number from 1 to the given most.
    pub(crate) capacity_range: fn(u32) -> String,
    /// The refusal of a reply limit larger than the context window.
    pub(crate) reply_exceeds_window: &'static str,
    pub(crate) key_kept: &'static str,
    pub(crate) vault_mismatch_keep: &'static str,
    pub(crate) vault_failed_keep: &'static str,
    pub(crate) vault_mismatch_remove: &'static str,
    pub(crate) vault_failed_remove: &'static str,
    pub(crate) identity_about: &'static str,
    pub(crate) back: &'static str,
    pub(crate) look: &'static str,
    pub(crate) provider: &'static str,
    pub(crate) search_by: &'static str,
    pub(crate) character: &'static str,
    /// The rows of the wardrobe: the finished characters, then the kind, the texture, the body's
    /// paint and the top's paint.
    pub(crate) presets: &'static str,
    pub(crate) kind: &'static str,
    pub(crate) texture: &'static str,
    pub(crate) body_paint: &'static str,
    pub(crate) top_paint: &'static str,
    pub(crate) name: &'static str,
    /// The refusal of a name longer than the given number of characters.
    pub(crate) name_too_long: fn(usize) -> String,
    pub(crate) name_control: &'static str,
    pub(crate) theme: &'static str,
    pub(crate) theme_overridden: &'static str,
    /// The section of the browser the agent drives.
    pub(crate) checks_in: &'static str,
    pub(crate) browser_title: &'static str,
    pub(crate) choose_path: &'static str,
    pub(crate) browser_not_a_file: &'static str,
    /// The switch that starts dotori when the owner logs in to this PC.
    pub(crate) start_at_login: &'static str,
    pub(crate) start_at_login_failed: &'static str,
    /// The switch that lets the main session run commands and change files without asking, apart
    /// from those that could do harm.
    pub(crate) commands_alone: &'static str,
    pub(crate) commands_alone_failed: &'static str,
    /// The row that saves everything the PCs share to one file.
    pub(crate) backup: &'static str,
    pub(crate) backup_export: &'static str,
    /// The title of the card that asks for the backup's password.
    pub(crate) backup_password: &'static str,
    /// What the empty password field says.
    pub(crate) backup_password_why: &'static str,
    pub(crate) backup_password_again: &'static str,
    pub(crate) backup_making: &'static str,
    /// Where the backup is, by its path.
    pub(crate) backup_made: fn(&str) -> String,
    pub(crate) backup_failed: &'static str,
    pub(crate) restore: &'static str,
    /// Asks whether to restore the backup made on a day.
    pub(crate) restore_ask: fn(&str) -> String,
    pub(crate) restore_undo: &'static str,
    pub(crate) restore_undo_ask: &'static str,
    /// The PCs whose data is replaced, by their names.
    pub(crate) restore_replaces: fn(&str) -> String,
    pub(crate) restore_password: &'static str,
    pub(crate) restore_wrong_password: &'static str,
    pub(crate) restoring: &'static str,
    pub(crate) restore_newer: &'static str,
    pub(crate) restore_failed: &'static str,
    /// The section that says which dotori this is.
    pub(crate) about: &'static str,
    pub(crate) license: &'static str,
    /// The notices of the open source dotori is built from.
    pub(crate) notices: &'static str,
    /// The tooltip of the button that opens the notices.
    pub(crate) notices_open: &'static str,
    pub(crate) source: &'static str,
    /// Where to tell dotori's makers about a problem.
    pub(crate) issues: &'static str,
    /// The tooltip of the button that opens the issues.
    pub(crate) issues_open: &'static str,
    /// The folder that holds every dotori file on this PC.
    pub(crate) home_folder: &'static str,
    /// The tooltip of the button that opens the data folder.
    pub(crate) home_folder_open: &'static str,
    /// The line that says a newer dotori is out, before its version.
    pub(crate) update_out: &'static str,
    /// The link to the page that says what changed in the newer dotori.
    pub(crate) update_changes: &'static str,
    /// The button that fetches and opens the newer dotori's installer.
    pub(crate) update: &'static str,
    pub(crate) update_failed: &'static str,
    /// The caption at the top of the connections section, which calls the assistant by its name.
    pub(crate) elsewhere_about: fn() -> String,
    /// The caption of the Slack card, which calls the assistant by its name.
    pub(crate) slack_about: fn() -> String,
    pub(crate) slack_steps: &'static [Linked],
    pub(crate) app_token: &'static str,
    pub(crate) bot_token: &'static str,
    pub(crate) slack_owner: &'static str,
    pub(crate) slack_owner_hint: Linked,
    pub(crate) slack_owner_shape: &'static str,
    pub(crate) telegram_about: fn() -> String,
    pub(crate) telegram_steps: &'static [Linked],
    pub(crate) telegram_owner: &'static str,
    pub(crate) telegram_owner_hint: Linked,
    pub(crate) telegram_owner_shape: &'static str,
    pub(crate) discord_about: fn() -> String,
    pub(crate) discord_steps: &'static [Linked],
    pub(crate) discord_owner: &'static str,
    pub(crate) discord_owner_hint: Linked,
    pub(crate) discord_owner_shape: &'static str,
    pub(crate) openai_needs_address: &'static str,
    pub(crate) key_address_not_https: &'static str,
    pub(crate) openai_needs_model: &'static str,
    pub(crate) search_title: &'static str,
    /// The caption under the search card's title, which calls the assistant by its name.
    pub(crate) search_about: fn() -> String,
    pub(crate) search_local: &'static str,
    pub(crate) search_on_pc: &'static str,
    /// Under the name of the model on this PC, for each language.
    pub(crate) search_for_korean: &'static str,
    pub(crate) search_for_english: &'static str,
    /// What sending the recorded conversations to an API costs the owner.
    pub(crate) search_api_about: &'static str,
    pub(crate) dimensions: &'static str,
    /// The refusal of a vector size that is not a whole number of at least 1.
    pub(crate) whole_number: &'static str,
    pub(crate) instructions_title: &'static str,
    /// The caption under the instructions card's title, which calls the assistant by its name.
    pub(crate) instructions_about: fn() -> String,
    /// The placeholder of the field that holds the instructions.
    pub(crate) instruction_example: &'static str,
    /// The refusal of instructions longer than the most characters they may take.
    pub(crate) instruction_too_long: fn(usize) -> String,
    /// The refusal of a change a window on another device cannot make there.
    pub(crate) not_on_phone: &'static str,
    /// What a channel turned on still needs, given the channel and the missing fields in order.
    pub(crate) channel_missing: fn(&str, &[&str]) -> String,
    pub(crate) missing_app_token: &'static str,
    pub(crate) missing_bot_token: &'static str,
    pub(crate) missing_member_id: &'static str,
    pub(crate) missing_user_id: &'static str,
    /// The section of the connectors made elsewhere.
    pub(crate) connectors_title: &'static str,
    pub(crate) connectors_about: &'static str,
    /// The column of the ready-made connectors the owner picks from.
    pub(crate) connectors_known: &'static str,
    pub(crate) add_connector: &'static str,
    /// What the search field over the ready-made connectors shows before anything is typed.
    pub(crate) connector_search: &'static str,
    /// The last row of the ready-made connectors, which opens an empty form, and its caption.
    pub(crate) connector_own: &'static str,
    pub(crate) connector_own_about: &'static str,
    /// The title of the form that adds the connector `name`.
    pub(crate) connector_add_named: fn(&str) -> String,
    pub(crate) connector_kind: &'static str,
    pub(crate) connector_address: &'static str,
    pub(crate) connector_program: &'static str,
    pub(crate) connector_args: &'static str,
    pub(crate) connector_token: &'static str,
    pub(crate) connector_name_hint: &'static str,
    pub(crate) connector_ask: &'static str,
    pub(crate) connector_ask_auto: &'static str,
    pub(crate) connector_ask_never: &'static str,
    pub(crate) connector_ask_changes: &'static str,
    pub(crate) connector_ask_every: &'static str,
    pub(crate) connector_needs_name: &'static str,
    pub(crate) connector_name_shape: &'static str,
    pub(crate) connector_needs_where: &'static str,
    pub(crate) connector_needs_token: &'static str,
    pub(crate) connector_bad_address: &'static str,
    pub(crate) connector_add: &'static str,
    /// The button that saves a change to a kept connector or what the vault keeps.
    pub(crate) save: &'static str,
    /// The label of the hosts a named secret is sent to.
    pub(crate) vault_hosts: &'static str,
    /// Why the hosts a named secret is sent to were refused.
    pub(crate) vault_hosts_shape: &'static str,
    /// Why a named secret's new hosts were held: its value has to be given again for them.
    pub(crate) vault_value_again: &'static str,
    /// Why an account's new id was refused: the site has another account with it.
    pub(crate) vault_id_taken: fn(&str) -> String,
    /// That a linked site needs a name.
    pub(crate) vault_needs_name: &'static str,
    /// The refusal of a name another connector already has.
    pub(crate) connector_name_taken: fn(&str) -> String,
    /// What a connector that wants its owner to sign in says under its address.
    pub(crate) connector_needs_login: &'static str,
    /// What a script connector whose file changed without owner approval says.
    pub(crate) connector_needs_approval: &'static str,
    /// What a script connector whose name collides with an MCP connector says.
    pub(crate) connector_conflict: &'static str,
    /// What a broken script connector row says instead of exposing raw parser diagnostics.
    pub(crate) connector_broken: &'static str,
    /// The names of the connectors table's columns: the connector, and the address or program
    /// it runs at.
    pub(crate) connector_column: &'static str,
    /// The names of the sub-session runners table's columns.
    pub(crate) provider_column: &'static str,
    pub(crate) provider_account_column: &'static str,
    pub(crate) connector_where_column: &'static str,
    /// What a chat channel that is not connected says under its name, if anything.
    pub(crate) channel_link: fn(Link) -> Option<&'static str>,
    /// What a connector that could not connect says under its address, with why.
    pub(crate) connector_failed: fn(Trouble) -> String,
    pub(crate) connector_login: &'static str,
    /// What a connector says while the owner signs in in the browser.
    pub(crate) connector_logging_in: &'static str,
    pub(crate) connector_back_unfound: &'static str,
    pub(crate) connector_cancel: &'static str,
    pub(crate) connector_client_id: &'static str,
    pub(crate) connector_client_secret: &'static str,
    /// What an empty field that may stay empty says.
    pub(crate) optional: &'static str,
    /// The note when a server signs in only an app registered with it beforehand.
    pub(crate) connector_needs_client_id: &'static str,
    /// The note when the server asked to sign in to needs no sign-in.
    pub(crate) connector_no_login: &'static str,
    /// The note when signing in failed, with why.
    pub(crate) connector_login_failed: fn(Snag) -> String,
    /// What the add form says while it asks the server whether it takes a sign-in.
    pub(crate) connector_checking: &'static str,
    /// The refusal of a new connector whose sign-in failed or was not finished, with why.
    pub(crate) connector_not_added: fn(Snag) -> String,
    /// The add form's note when the server signs in only an app registered with it.
    pub(crate) connector_add_needs_client_id: &'static str,
    /// The title of the page the browser shows when a sign-in came back.
    pub(crate) sign_in_page_done: &'static str,
    pub(crate) sign_in_page_done_more: &'static str,
    /// The title of the page the browser shows when a sign-in came back without finishing.
    pub(crate) sign_in_page_failed: &'static str,
    pub(crate) sign_in_page_failed_more: &'static str,
    /// The section of the site accounts dotori keeps in its vault.
    pub(crate) vault_title: &'static str,
    /// The caption under that section's title.
    pub(crate) vault_about: &'static str,
    pub(crate) vault_empty: &'static str,
    /// What the connectors page says while no connector is set up.
    pub(crate) connectors_empty: &'static str,
    /// What a phone says when a connector sign-in requires the PC's browser.
    pub(crate) connector_login_on_pc: &'static str,
    /// What the connections part on a phone says while no messenger or connector is set up.
    pub(crate) connections_empty: &'static str,
    pub(crate) vault_search: &'static str,
    pub(crate) no_id: &'static str,
    /// The names of the vault table's columns: the site, and the account kept for it.
    pub(crate) vault_site: &'static str,
    pub(crate) vault_account: &'static str,
    /// The switch that lets dotori log in to a site without asking.
    pub(crate) trusted: &'static str,
    /// How dotori logs in to a site the owner let it log in to without asking, under its id.
    pub(crate) logs_in_alone: &'static str,
    /// How dotori logs in to any other site.
    pub(crate) login_asks: &'static str,
    /// The group of the apps on this PC that dotori acts on without asking.
    pub(crate) apps_title: &'static str,
    pub(crate) apps_empty: &'static str,
    /// The names of that table's columns: the app, and the switch that lets sends go too.
    pub(crate) app_column: &'static str,
    pub(crate) sends_column: &'static str,
    pub(crate) apps_failed: &'static str,
    /// What a token the owner gave by name is, and the fact under it: it goes only to the
    /// hosts its row names.
    pub(crate) token: &'static str,
    pub(crate) token_sent: &'static str,
    pub(crate) token_for_commands: &'static str,
}

pub(crate) const KOREAN: Settings = Settings {
    key_needed: "계속하려면 키를 붙여 넣어 주세요",
    group_assistant: identity::name,
    group_ai: "AI",
    group_connections: "연결",
    profile: "프로필",
    general: "일반",
    messengers: "메신저",
    models: "모델",
    model_title: "언어 모델",
    chat_model: "대화 모델",
    chat_by: "대화에 사용할 AI",
    chat_by_model: "API 모델",
    chat_by_gone: "이 PC에서 지금 사용할 수 없는 AI예요. 다시 선택해 주세요.",
    summary_model: "보조 모델",
    same_as_chat: "대화 모델과 동일",
    openai_compatible: "OpenAI 호환",
    sub_sessions: "서브 세션",
    sub_sessions_title: "서브 세션 실행기",
    sub_sessions_about: "오래 걸리는 작업을 맡길 실행기를 등록해요",
    claude_code: "Claude Code",
    codex: "Codex",
    opencode: "OpenCode",
    pi: "Pi",
    gemini: "Gemini CLI",
    antigravity: "Antigravity",
    runner_about_claude: "이 PC에 설치한 Claude Code를 사용해요",
    runner_about_codex: "이 PC에 설치한 Codex를 사용해요",
    runner_about_opencode: "이 PC에 설치한 OpenCode를 사용해요",
    runner_about_pi: "이 PC에 설치한 Pi를 사용해요",
    runner_about_gemini: "이 PC에 설치한 Gemini CLI를 사용해요",
    runner_about_antigravity: "이 PC에 설치한 Antigravity를 사용해요",
    provider_name: "이름",
    provider_name_example: "예: 내 Claude",
    provider_label_problem: "실행기마다 서로 다른 이름을 입력해 주세요",
    provider_new: "새 실행기",
    provider_cancel: "취소",
    provider_add: "실행기 추가",
    provider_save: "저장",
    provider_default_model: "기본 모델",
    provider_skip_permissions: "권한 확인 건너뛰기",
    provider_skip_permissions_about: "작업 중 확인 카드 없이 바로 실행해요",
    account: "계정",
    account_default: "기본 계정",
    account_default_detail: "CLI에 로그인한 계정이에요",
    account_unnamed: "새 계정",
    account_add: "계정 추가",
    account_active: "사용하고 있어요",
    account_waiting: "브라우저에서 로그인을 마쳐 주세요",
    account_starting: "로그인을 시작하고 있어요",
    account_code_hint: "브라우저에 표시된 코드",
    account_code_enter: "이 코드를 페이지에 입력해 주세요",
    account_code_help: "로그인하면 표시되는 코드를 여기에 붙여 넣어 주세요",
    account_continue: "계속",
    account_cancel: "취소",
    account_login_failed: "로그인을 마치지 못했어요",
    account_login_missing: "설치돼 있지 않아서 로그인할 수 없어요",
    account_login_unstarted: "로그인을 시작하지 못했어요",
    account_code_failed: "코드를 전달하지 못했어요",
    account_signed_in: "로그인했어요",
    account_present: "설치돼 있어요",
    account_signed_in_with: |plan| format!("{plan}에 로그인했어요"),
    account_needs_login: "로그인이 필요해요",
    account_missing: "설치돼 있지 않아요",
    account_failed: "확인하지 못했어요",
    model: "모델",
    choose_model: "모델을 선택하거나 입력해 주세요",
    default_pick: "기본",
    no_match: "일치하는 항목이 없어요",
    search: "검색",
    zone_title: "시간대",
    zone_about: "루틴이 이 시간대에 맞춰 실행돼요",
    checks_in: "챙길 일 먼저 알려주기",
    models_need_address: "주소를 입력하면 서버의 모델을 불러와요",
    models_need_key: "키를 입력하면 모델을 불러와요",
    models_asking: "서버에서 모델을 불러오고 있어요",
    models_none: "서버에 사용할 수 있는 모델이 없어요",
    models_failed: "서버에서 모델을 불러오지 못했어요. 주소와 서버가 켜져 있는지 확인해 보세요.",
    base_url: "API 주소",
    api_key: "API 키",
    effort: "추론 강도",
    efforts: EffortWords {
        none: "없음",
        minimal: "최소",
        low: "낮음",
        medium: "보통",
        high: "높음",
        xhigh: "매우 높음",
        max: "최대",
    },
    context_window: "컨텍스트 크기",
    summary_context_window: "보조 컨텍스트 크기",
    max_tokens: "최대 답변 길이",
    server_chooses: "서버 기본값",
    capacity_range: |most| format!("1부터 {most}까지의 정수를 입력해 주세요"),
    reply_exceeds_window: "최대 답변 길이는 컨텍스트 크기보다 클 수 없어요",
    key_kept: "암호화해 보관하고 있어요",
    vault_mismatch_keep: "이 PC의 금고 키가 금고와 맞지 않아 키를 저장하지 못했어요",
    vault_failed_keep: "키를 금고에 저장하지 못했어요. 잠시 뒤에 다시 시도해 보세요.",
    vault_mismatch_remove: "이 PC의 금고 키가 금고와 맞지 않아 키를 삭제하지 못했어요",
    vault_failed_remove: "키를 금고에서 삭제하지 못했어요. 잠시 뒤에 다시 시도해 보세요.",
    identity_about: "대화창과 답변에 이 이름과 캐릭터가 표시돼요",
    back: "뒤로",
    look: "화면 모드",
    provider: "공급자",
    search_by: "실행 위치",
    character: "캐릭터",
    presets: "프리셋",
    kind: "종류",
    texture: "무늬",
    body_paint: "몸 색",
    top_paint: "머리 색",
    name: "이름",
    name_too_long: |longest| format!("이름은 {longest}자까지 입력할 수 있어요"),
    name_control: "이름에는 줄바꿈이나 탭을 넣을 수 없어요",
    theme: "테마",
    theme_overridden: "DOTORI_THEME 환경 변수로 정한 테마가 적용돼 있어요. 선택한 테마는 저장돼요.",
    browser_title: "브라우저",
    choose_path: "찾아보기",
    browser_not_a_file: "이 경로에 브라우저가 없어요. 실행 파일의 전체 경로를 입력해 주세요.",
    start_at_login: "로그인 시 자동 실행",
    start_at_login_failed: "자동 실행 설정을 변경하지 못했어요",
    commands_alone: "안전한 명령 자동 실행",
    commands_alone_failed: "안전한 명령 자동 실행 설정을 변경하지 못했어요",
    backup: "백업",
    backup_export: "내보내기",
    backup_password: "백업 비밀번호",
    backup_password_why: "금고도 담으려면 필요해요",
    backup_password_again: "비밀번호 다시 입력",
    backup_making: "백업을 만들고 있어요",
    backup_made: |path| format!("{path}에 저장했어요"),
    backup_failed: "백업을 만들지 못했어요",
    restore: "불러오기",
    restore_ask: |day| format!("{day} 백업을 불러올까요?"),
    restore_undo: "되돌리기",
    restore_undo_ask: "백업을 불러오기 전으로 되돌릴까요?",
    restore_replaces: |pcs| format!("지금 내용을 덮어쓸 PC: {pcs}"),
    restore_password: "백업 비밀번호",
    restore_wrong_password: "비밀번호가 맞지 않아요",
    restoring: "백업을 불러오고 있어요",
    restore_newer: "더 새로운 버전에서 만든 백업이에요. 업데이트한 뒤에 불러와 주세요.",
    restore_failed: "백업을 불러오지 못했어요",
    about: "정보",
    license: "라이선스",
    notices: "오픈소스 라이선스",
    notices_open: "열기",
    source: "소스 코드",
    issues: "문제 신고",
    issues_open: "열기",
    home_folder: "데이터 폴더",
    home_folder_open: "열기",
    update_out: "새 버전이 나왔어요",
    update_changes: "변경 사항",
    update: "업데이트",
    update_failed: "새 버전을 내려받지 못했어요",
    elsewhere_about: || {
        format!(
            "연결한 메신저에서도 {} 답해요",
            identity::called(Particle::Subject)
        )
    },
    slack_about: || channel_about_ko("채널"),
    slack_steps: &[
        &[
            Address("api.slack.com/apps"),
            Said(
                "에서 앱을 만들고 Socket Mode와 Interactivity를 켜 주세요. connections:write 권한으로 앱 토큰(xapp-)을 만들어 주세요.",
            ),
        ],
        &[Said(
            "봇 권한 app_mentions:read, chat:write, users:read, im:write, channels:read, channels:history, groups:read, groups:history, im:read, im:history, mpim:read, mpim:history, files:read, files:write를 주고, app_mention과 message.im 이벤트를 구독한 뒤 설치해서 봇 토큰(xoxb-)을 받아 주세요",
        )],
        &[Said("두 토큰을 아래에 붙여 넣어 주세요")],
    ],
    app_token: "앱 토큰",
    bot_token: "봇 토큰",
    slack_owner: "내 Slack 멤버 ID",
    slack_owner_hint: &[Said(
        "Slack에서 내 프로필을 열고 더보기 메뉴에서 \"멤버 ID 복사\"를 눌러 보세요. 내 메시지에만 답해요.",
    )],
    slack_owner_shape: "Slack 멤버 ID는 U012AB3CD처럼 U나 W로 시작하는 대문자와 숫자예요",
    telegram_about: || channel_about_ko("그룹"),
    telegram_steps: &[
        &[
            Said("Telegram에서 "),
            BOT_FATHER,
            Said("에게 /newbot을 보내 봇을 만들고 토큰을 받아 주세요"),
        ],
        &[Said("토큰을 아래에 붙여 넣어 주세요")],
        &[Said(
            "그룹에서도 쓰려면 봇을 그룹에 넣고 @봇이름으로 불러 보세요",
        )],
    ],
    telegram_owner: "내 Telegram 사용자 ID",
    telegram_owner_hint: &[
        USER_INFO_BOT,
        Said("에게 아무 메시지나 보내면 알려 줘요. 내 메시지에만 답해요."),
    ],
    telegram_owner_shape: "Telegram 사용자 ID는 123456789처럼 숫자예요",
    discord_about: || channel_about_ko("서버"),
    discord_steps: &[
        &[
            Address("discord.com/developers/applications"),
            Said("에서 앱을 만들고 Bot 메뉴에서 토큰을 받아 주세요"),
        ],
        &[Said("같은 Bot 메뉴에서 Message Content Intent를 켜 주세요")],
        &[Said(
            "같은 앱의 OAuth2 메뉴에 있는 URL Generator에서 bot 범위와 View Channels, Send Messages, Read Message History, Attach Files 권한을 선택해 내 서버에 봇을 초대해 주세요",
        )],
        &[Said("토큰을 아래에 붙여 넣어 주세요")],
    ],
    discord_owner: "내 Discord 사용자 ID",
    discord_owner_hint: &[Said(
        "설정의 고급에서 개발자 모드를 켜고, 내 프로필에서 \"사용자 ID 복사\"를 눌러 보세요. 내 메시지에만 답해요.",
    )],
    discord_owner_shape: "Discord 사용자 ID는 123456789012345678처럼 긴 숫자예요",
    openai_needs_address: "주소를 입력하고 모델을 선택해 주세요",
    key_address_not_https: "이 PC가 아닌 주소는 https://로 시작해야 해요",
    openai_needs_model: "모델을 선택하거나 입력해 주세요",
    search_title: "임베딩 모델",
    search_about: || {
        format!(
            "{} 지난 대화를 의미로 검색할 때 사용하는 모델이에요",
            identity::called(Particle::Subject)
        )
    },
    search_local: "이 PC에서",
    search_on_pc: "PC에서",
    search_for_korean: "한국어에 맞춘 모델이에요",
    search_for_english: "영어에 맞춘 모델이에요",
    search_api_about: "대화 내용이 이 서버로 전송돼요",
    dimensions: "벡터 차원",
    whole_number: "1 이상의 정수를 입력해 주세요",
    instructions_title: "지침",
    instructions_about: || {
        format!(
            "{} 항상 지키는 규칙이에요. 대화창에서 바꿔 달라고 부탁해 보세요.",
            identity::called(Particle::Subject)
        )
    },
    instruction_example: "예: 답변은 짧게 해 줘",
    instruction_too_long: |most| format!("지침은 {most}자까지 입력할 수 있어요"),
    channel_missing: |channel, missing| {
        let last = missing.last().copied().unwrap_or_default();
        format!(
            "{channel}{} 사용하려면 {}{} 입력해 주세요",
            object(channel),
            missing.join(", "),
            object(last)
        )
    },
    missing_app_token: "앱 토큰",
    missing_bot_token: "봇 토큰",
    missing_member_id: "내 멤버 ID",
    missing_user_id: "내 사용자 ID",
    connectors_title: "커넥터",
    connectors_about: "다른 앱과 서비스를 연결해요",
    connectors_known: "추천",
    add_connector: "커넥터 추가",
    connector_search: "커넥터 검색",
    connector_own: "직접 추가",
    connector_own_about: "주소나 프로그램으로 연결해요",
    connector_add_named: |name| format!("{name} 추가"),
    connector_kind: "연결 방식",
    connector_address: "주소",
    connector_program: "프로그램",
    connector_args: "인자",
    connector_token: "토큰",
    connector_name_hint: "영문 소문자, 숫자, -와 _를 사용할 수 있어요",
    connector_ask: "승인이 필요한 작업",
    connector_ask_auto: "자동 판단",
    connector_ask_never: "없음",
    connector_ask_changes: "데이터 변경",
    connector_ask_every: "모든 작업",
    connector_needs_name: "이름을 입력해 주세요",
    connector_name_shape: "이름은 영문 소문자, 숫자, -와 _로 32자까지 입력할 수 있어요",
    connector_needs_where: "주소나 프로그램을 입력해 주세요",
    connector_needs_token: "이 커넥터를 연결하려면 토큰이 필요해요",
    connector_bad_address: "주소는 http://나 https://로 시작해야 해요",
    connector_add: "추가",
    save: "저장",
    vault_hosts: "전송할 주소",
    vault_hosts_shape: "api.example.com이나 192.0.2.10처럼 주소만 쉼표로 구분해 입력해 주세요",
    vault_value_again: "새 주소로 전송하려면 값을 다시 입력해 주세요",
    vault_id_taken: |id| format!("이 사이트에 {id} 계정이 이미 있어요"),
    vault_needs_name: "이름을 입력해 주세요",
    connector_name_taken: |name| format!("`{name}` 이름은 이미 사용하고 있어요"),
    connector_needs_login: "도구를 사용하려면 로그인이 필요해요",
    connector_needs_approval: "내용이 바뀌어 대화창에서 다시 승인이 필요해요",
    connector_conflict: "같은 이름의 외부 커넥터가 있어 멈춰 있어요",
    connector_broken: "커넥터를 읽지 못했어요. 대화창에서 수정해 달라고 부탁해 보세요.",
    connector_column: "커넥터",
    provider_column: "실행기",
    provider_account_column: "계정",
    connector_where_column: "연결",
    channel_link: |link| match link {
        Link::Starting | Link::Up => None,
        Link::Retrying => Some("연결이 끊겨 다시 연결하고 있어요"),
        Link::Blocked(Block::Token) => Some("토큰이 올바르지 않아요. 토큰을 확인해 보세요."),
        Link::Blocked(Block::Permission) => {
            Some("토큰에 필요한 권한이 없어요. 앱의 권한을 확인해 보세요.")
        }
        Link::Blocked(Block::ContentIntent) => {
            Some("Message Content Intent가 꺼져 있어요. 켜면 바로 다시 연결해요.")
        }
        Link::Blocked(Block::Elsewhere) => Some("다른 곳에서 이 봇의 메시지를 받고 있어요"),
        Link::Blocked(Block::Refused) => Some("연결이 거절됐어요. 봇 설정을 확인해 보세요."),
    },
    connector_failed: |trouble| match trouble {
        Trouble::Unreached => {
            String::from("서버에 연결하지 못했어요. 주소나 프로그램을 확인해 보세요.")
        }
        Trouble::Refused(status) => format!("서버가 연결을 거절했어요 (HTTP {status})"),
        Trouble::Late => String::from("서버가 제시간에 응답하지 않았어요"),
        Trouble::Unspoken => String::from("이 서버는 지원하지 않는 MCP 버전을 사용해요"),
        Trouble::Other => String::from("서버와 연결하지 못했어요"),
    },
    connector_login: "로그인",
    connector_logging_in: "브라우저에서 로그인을 마쳐 주세요",
    connector_back_unfound: "이 로그인에서 열린 주소가 아니에요. 마지막에 열린 주소를 그대로 붙여 넣어 주세요.",
    connector_cancel: "취소",
    connector_client_id: "클라이언트 ID",
    connector_client_secret: "클라이언트 보안 비밀",
    optional: "선택 사항",
    connector_needs_client_id: "이 서버는 미리 등록한 앱으로만 로그인할 수 있어요. 그 앱의 클라이언트 ID를 입력하고 다시 로그인해 주세요.",
    connector_no_login: "이 서버는 로그인 없이 연결돼요",
    connector_login_failed: |snag| format!("로그인하지 못했어요. {}", snag_ko(snag)),
    connector_checking: "서버가 로그인을 요구하는지 확인하고 있어요",
    connector_not_added: |snag| format!("로그인하지 못해서 추가하지 않았어요. {}", snag_ko(snag)),
    connector_add_needs_client_id: "이 서버는 미리 등록한 앱으로만 로그인할 수 있어요. 그 앱의 클라이언트 ID를 입력하고 다시 추가해 주세요.",
    sign_in_page_done: "로그인했어요",
    sign_in_page_done_more: "이 탭을 닫고 앱으로 돌아가 보세요",
    sign_in_page_failed: "로그인을 마치지 못했어요",
    sign_in_page_failed_more: "앱으로 돌아가 다시 시도해 보세요",
    vault_title: "금고",
    not_on_phone: "이 설정은 PC에서 바꿔 주세요",
    vault_about: "저장한 값은 암호화해 보관하고, AI에게는 보여 주지 않아요",
    vault_empty: "아직 금고에 저장한 항목이 없어요",
    connectors_empty: "아직 연결한 커넥터가 없어요",
    connector_login_on_pc: "브라우저 로그인은 PC의 설정 창에서 진행해 주세요",
    connections_empty: "아직 연결한 메신저나 커넥터가 없어요",
    vault_search: "금고 검색",
    no_id: "아이디 없는 계정",
    vault_site: "사이트",
    vault_account: "계정",
    trusted: "자동 로그인",
    logs_in_alone: "자동으로 로그인해요",
    login_asks: "로그인할 때마다 승인을 요청해요",
    apps_title: "자동 승인하는 앱",
    apps_empty: "자동 승인하는 앱이 없어요",
    app_column: "앱",
    sends_column: "전송도 자동 승인",
    apps_failed: "자동 승인하는 앱을 변경하지 못했어요",
    token: "토큰",
    token_sent: "입력한 주소에만 전송해요",
    token_for_commands: "명령을 실행할 때 사용해요",
};

pub(crate) const ENGLISH: Settings = Settings {
    key_needed: "Paste a key to continue.",
    group_assistant: identity::name,
    group_ai: "AI",
    group_connections: "Connections",
    profile: "Profile",
    general: "General",
    messengers: "Messengers",
    models: "Models",
    model_title: "Language model",
    chat_model: "Chat model",
    chat_by: "Chat powered by",
    chat_by_model: "API model",
    chat_by_gone: "This PC can't use that AI right now. Choose another one.",
    summary_model: "Background model",
    same_as_chat: "Same as chat model",
    openai_compatible: "OpenAI compatible",
    sub_sessions: "Sub-sessions",
    sub_sessions_title: "Sub-session runner",
    sub_sessions_about: "Add the runners that take on long jobs.",
    claude_code: "Claude Code",
    codex: "Codex",
    opencode: "OpenCode",
    pi: "Pi",
    gemini: "Gemini CLI",
    antigravity: "Antigravity",
    runner_about_claude: "Runs Claude Code here.",
    runner_about_codex: "Runs Codex here.",
    runner_about_opencode: "Runs OpenCode here.",
    runner_about_pi: "Runs Pi here.",
    runner_about_gemini: "Runs Gemini CLI here.",
    runner_about_antigravity: "Runs Antigravity here.",
    provider_name: "Name",
    provider_name_example: "For example, My Claude",
    provider_label_problem: "Give every runner a name, and make each one different.",
    provider_new: "New runner",
    provider_cancel: "Cancel",
    provider_add: "Add runner",
    provider_save: "Save",
    provider_default_model: "Default model",
    provider_skip_permissions: "Skip permission prompts",
    provider_skip_permissions_about: "Runs commands and edits automatically.",
    account: "Account",
    account_default: "Default account",
    account_default_detail: "The account your CLI is signed in to",
    account_unnamed: "New account",
    account_add: "Add account",
    account_active: "Active",
    account_waiting: "Finish signing in in your browser",
    account_starting: "Starting sign-in",
    account_code_hint: "The code shown in the browser",
    account_code_enter: "Enter this code on the page",
    account_code_help: "After you sign in, the page shows a code. Paste it here.",
    account_continue: "Continue",
    account_cancel: "Cancel",
    account_login_failed: "The sign-in didn't finish",
    account_login_missing: "It isn't installed, so it can't sign in",
    account_login_unstarted: "Couldn't start signing in",
    account_code_failed: "Couldn't send the code",
    account_signed_in: "Signed in",
    account_present: "Installed",
    account_signed_in_with: |plan| format!("Signed in to {plan}"),
    account_needs_login: "Sign in needed",
    account_missing: "Not installed",
    account_failed: "Couldn't check the sign-in",
    model: "Model",
    choose_model: "Choose or type a model",
    default_pick: "Default",
    no_match: "No matches",
    search: "Search",
    zone_title: "Time zone",
    zone_about: "Routines run in this time zone.",
    checks_in: "Bring up what needs attention",
    models_need_address: "Enter the address and I'll load the server's models.",
    models_need_key: "Enter the key and I'll load the models.",
    models_asking: "Loading the server's models.",
    models_none: "The server has no models to use.",
    models_failed: "I couldn't load the server's models. Check the address and that it's running.",
    base_url: "API URL",
    api_key: "API key",
    effort: "Reasoning effort",
    efforts: EffortWords {
        none: "None",
        minimal: "Minimal",
        low: "Low",
        medium: "Medium",
        high: "High",
        xhigh: "Extra high",
        max: "Max",
    },
    context_window: "Context window",
    summary_context_window: "Background context",
    max_tokens: "Longest reply",
    server_chooses: "Server default",
    capacity_range: |most| format!("Enter a whole number from 1 to {most}."),
    reply_exceeds_window: "The longest reply can't be larger than the context window.",
    key_kept: "Stored encrypted.",
    vault_mismatch_keep: "This PC's vault key doesn't match the vault, so I couldn't save the key.",
    vault_failed_keep: "I couldn't save the key in the vault. Try again in a moment.",
    vault_mismatch_remove: "This PC's vault key doesn't match the vault, so I couldn't remove the key.",
    vault_failed_remove: "I couldn't remove the key from the vault. Try again in a moment.",
    identity_about: "The chat and my replies show this name and character.",
    back: "Back",
    look: "Appearance",
    provider: "Provider",
    search_by: "Runs on",
    character: "Character",
    presets: "Presets",
    kind: "Kind",
    texture: "Pattern",
    body_paint: "Body",
    top_paint: "Top",
    name: "Name",
    name_too_long: |longest| format!("A name can be up to {longest} characters."),
    name_control: "Remove line breaks and tabs from the name.",
    theme: "Theme",
    theme_overridden: "The DOTORI_THEME environment variable sets the theme now. Your choice is still saved.",
    browser_title: "Browser",
    choose_path: "Choose",
    browser_not_a_file: "There is no browser file at that path. Enter the full path of its executable.",
    start_at_login: "Open at login",
    start_at_login_failed: "I couldn't change whether I start at login.",
    commands_alone: "Auto-run safe commands",
    commands_alone_failed: "I couldn't change whether safe commands run right away.",
    backup: "Backup",
    backup_export: "Export",
    backup_password: "Backup password",
    backup_password_why: "Needed to include the vault.",
    backup_password_again: "Type it again",
    backup_making: "Making the backup.",
    backup_made: |path| format!("Saved to {path}"),
    backup_failed: "I couldn't make the backup.",
    restore: "Restore",
    restore_ask: |day| format!("Restore the backup from {day}?"),
    restore_undo: "Undo",
    restore_undo_ask: "Go back to before the restore?",
    restore_replaces: |pcs| format!("Replaces what is on: {pcs}"),
    restore_password: "Backup password",
    restore_wrong_password: "That password doesn't open it.",
    restoring: "Restoring the backup.",
    restore_newer: "A newer version made this backup. Update first, then restore it.",
    restore_failed: "I couldn't restore the backup.",
    about: "About",
    license: "License",
    notices: "Open source licenses",
    notices_open: "Open",
    source: "Source code",
    issues: "Report a problem",
    issues_open: "Open",
    home_folder: "Data folder",
    home_folder_open: "Open",
    update_out: "A new version is out",
    update_changes: "What's new",
    update: "Update",
    update_failed: "Couldn't download the new version",
    elsewhere_about: || {
        format!(
            "{} answers in each messenger you turn on.",
            identity::name()
        )
    },
    slack_about: || channel_about_en("channel"),
    slack_steps: &[
        &[
            Said("Create an app at "),
            Address("api.slack.com/apps"),
            Said(
                " and turn on Socket Mode and Interactivity. Make an app token (xapp-) with the connections:write scope.",
            ),
        ],
        &[Said(
            "Give the bot the app_mentions:read, chat:write, users:read, im:write, channels:read, channels:history, groups:read, groups:history, im:read, im:history, mpim:read, mpim:history, files:read and files:write scopes, subscribe to the app_mention and message.im events, then install it to get a bot token (xoxb-).",
        )],
        &[Said("Paste both tokens below.")],
    ],
    app_token: "App token",
    bot_token: "Bot token",
    slack_owner: "Your Slack member ID",
    slack_owner_hint: &[Said(
        "Open your profile in Slack and choose \"Copy member ID\" from the more menu. Only your messages get an answer.",
    )],
    slack_owner_shape: "A Slack member ID starts with U or W and has only capital letters and digits, like U012AB3CD.",
    telegram_about: || channel_about_en("group"),
    telegram_steps: &[
        &[
            Said("Send /newbot to "),
            BOT_FATHER,
            Said(" in Telegram to make a bot and get its token."),
        ],
        &[Said("Paste the token below.")],
        &[Said(
            "To use it in a group, add the bot to the group and mention it by its @name.",
        )],
    ],
    telegram_owner: "Your Telegram user ID",
    telegram_owner_hint: &[
        Said("Send anything to "),
        USER_INFO_BOT,
        Said(" and it replies with your ID. Only your messages get an answer."),
    ],
    telegram_owner_shape: "A Telegram user ID is a number, like 123456789.",
    discord_about: || channel_about_en("server"),
    discord_steps: &[
        &[
            Said("Create an app at "),
            Address("discord.com/developers/applications"),
            Said(" and get a token from the Bot menu."),
        ],
        &[Said("Turn on Message Content Intent in the same Bot menu.")],
        &[Said(
            "In URL Generator under the same app's OAuth2 menu, pick the bot scope and the View Channels, Send Messages, Read Message History and Attach Files permissions, then invite the bot to your server.",
        )],
        &[Said("Paste the token below.")],
    ],
    discord_owner: "Your Discord user ID",
    discord_owner_hint: &[Said(
        "Turn on Developer Mode under Advanced in Discord's settings, then click your profile and choose \"Copy User ID\". Only your messages get an answer.",
    )],
    discord_owner_shape: "A Discord user ID is a long number, like 123456789012345678.",
    openai_needs_address: "Enter the address and choose a model.",
    key_address_not_https: "An address off this PC starts with https://.",
    openai_needs_model: "Choose or type a model.",
    search_title: "Embedding model",
    search_about: || {
        format!(
            "The model {} uses to find past conversations by meaning.",
            identity::name()
        )
    },
    search_local: "On this PC",
    search_on_pc: "On the PC",
    search_for_korean: "Made for Korean",
    search_for_english: "Made for English",
    search_api_about: "Your conversations are sent to this server.",
    dimensions: "Vector size",
    whole_number: "Enter a whole number of at least 1.",
    instructions_title: "Instructions",
    instructions_about: || {
        format!(
            "Rules {} always follows. Ask me in the chat to change them.",
            identity::name()
        )
    },
    instruction_example: "e.g. Keep your answers short",
    instruction_too_long: |most| format!("Your instructions fit in {most} characters."),
    channel_missing: |channel, missing| {
        let listed = match missing {
            [] => String::new(),
            [one] => (*one).to_owned(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        };
        format!("To use {channel}, enter {listed}.")
    },
    missing_app_token: "the app token",
    missing_bot_token: "the bot token",
    missing_member_id: "your member ID",
    missing_user_id: "your user ID",
    connectors_title: "Connectors",
    connectors_about: "Connect your other apps and services.",
    connectors_known: "Suggested",
    add_connector: "Add connector",
    connector_search: "Search connectors",
    connector_own: "Add your own",
    connector_own_about: "Connect one by its address or program.",
    connector_add_named: |name| format!("Add {name}"),
    connector_kind: "Connection",
    connector_address: "Address",
    connector_program: "Program",
    connector_args: "Arguments",
    connector_token: "Token",
    connector_name_hint: "Use lowercase letters, digits, - and _.",
    connector_ask: "Needs approval",
    connector_ask_auto: "Automatic",
    connector_ask_never: "Nothing",
    connector_ask_changes: "Data changes",
    connector_ask_every: "Everything",
    connector_needs_name: "Enter a name.",
    connector_name_shape: "Use lowercase letters, digits, - and _ in up to 32 characters.",
    connector_needs_where: "Enter an address or a program.",
    connector_needs_token: "This connector needs a token.",
    connector_bad_address: "The address starts with http:// or https://.",
    connector_add: "Add",
    save: "Save",
    vault_hosts: "Send to",
    vault_hosts_shape: "Write addresses only, split by commas, such as api.example.com or 192.0.2.10.",
    vault_value_again: "Enter the value again to send it to a new host.",
    vault_id_taken: |id| format!("This site already has an account for {id}."),
    vault_needs_name: "Enter a name.",
    connector_name_taken: |name| format!("`{name}` is already used."),
    connector_needs_login: "Sign in to use its tools.",
    connector_needs_approval: "This connector changed. Re-approve it in the chat to use its tools.",
    connector_conflict: "Paused because an external connector has the same name.",
    connector_broken: "Couldn't read this connector. Ask me in the chat to fix it.",
    connector_column: "Connector",
    provider_column: "Runner",
    provider_account_column: "Account",
    connector_where_column: "Runs at",
    channel_link: |link| match link {
        Link::Starting | Link::Up => None,
        Link::Retrying => Some("Lost the connection. Reconnecting."),
        Link::Blocked(Block::Token) => Some("The token doesn't work. Check the token."),
        Link::Blocked(Block::Permission) => {
            Some("The token lacks a permission it needs. Check the app's permissions.")
        }
        Link::Blocked(Block::ContentIntent) => {
            Some("Message Content Intent is off. Turn it on and it reconnects right away.")
        }
        Link::Blocked(Block::Elsewhere) => Some("Something else is reading this bot's messages."),
        Link::Blocked(Block::Refused) => {
            Some("The connection was turned away. Check the bot's settings.")
        }
    },
    connector_failed: |trouble| match trouble {
        Trouble::Unreached => {
            String::from("Couldn't reach the server. Check its address or program.")
        }
        Trouble::Refused(status) => {
            format!("The server turned the connection away (HTTP {status}).")
        }
        Trouble::Late => String::from("The server didn't answer in time."),
        Trouble::Unspoken => {
            String::from("This server speaks a version of MCP that isn't supported.")
        }
        Trouble::Other => String::from("Couldn't connect to the server."),
    },
    connector_login: "Sign in",
    connector_logging_in: "Finish signing in in your browser.",
    connector_back_unfound: "That isn't the address this sign-in ended at. Paste the last address the browser opened as it is.",
    connector_cancel: "Cancel",
    connector_client_id: "Client ID",
    connector_client_secret: "Client secret",
    optional: "Optional",
    connector_needs_client_id: "This server signs in only apps registered with it beforehand. Enter that app's client ID and sign in again.",
    connector_no_login: "This server connects without signing in.",
    connector_login_failed: |snag| format!("Couldn't sign in. {}", snag_en(snag)),
    connector_checking: "Checking whether the server asks for a sign-in.",
    connector_not_added: |snag| format!("Not added, because signing in failed. {}", snag_en(snag)),
    connector_add_needs_client_id: "This server signs in only apps registered with it beforehand. Enter that app's client ID and add it again.",
    sign_in_page_done: "You're signed in",
    sign_in_page_done_more: "Close this tab and head back to the app.",
    sign_in_page_failed: "Signing in didn't finish",
    sign_in_page_failed_more: "Go back to the app and try again.",
    vault_title: "Vault",
    not_on_phone: "Change this setting on the PC.",
    vault_about: "Everything here is stored encrypted, and the AI never sees a value.",
    vault_empty: "Nothing in the vault yet.",
    connectors_empty: "No connectors yet.",
    connector_login_on_pc: "Sign in to this connector from Settings on your PC.",
    connections_empty: "No messenger or connector is set up yet.",
    vault_search: "Search the vault",
    no_id: "No username",
    vault_site: "Site",
    vault_account: "Account",
    trusted: "Log in automatically",
    logs_in_alone: "Logs in automatically",
    login_asks: "Asks for approval each time",
    apps_title: "Auto-approved apps",
    apps_empty: "No app is approved automatically.",
    app_column: "App",
    sends_column: "Auto-approve sending too",
    apps_failed: "Couldn't change the auto-approved apps.",
    token: "Token",
    token_sent: "Sent only to these hosts",
    token_for_commands: "Used when running commands",
};

fn object(word: &str) -> &'static str {
    if identity::ends_closed(word) {
        "을"
    } else {
        "를"
    }
}

fn channel_about_ko(place: &str) -> String {
    format!("DM을 보내거나 {place}에서 멘션하면 같은 대화로 이어져요")
}

fn channel_about_en(place: &str) -> String {
    format!("Send a DM or mention the bot in a {place} to pick up the same conversation.")
}

fn snag_ko(snag: Snag) -> &'static str {
    match snag {
        Snag::Unreached => "서버에 연결하지 못했어요.",
        Snag::Unusable => "이 서버의 로그인 방식은 지원하지 않아요.",
        Snag::Ended => "브라우저에서 로그인이 취소됐거나 거절됐어요.",
        Snag::Late => "브라우저에서 제시간에 로그인을 마치지 않았어요.",
        Snag::Refused => "서버가 로그인을 거절했어요.",
        Snag::Other => "이 PC에서 문제가 생겼어요.",
    }
}

fn snag_en(snag: Snag) -> &'static str {
    match snag {
        Snag::Unreached => "The server couldn't be reached.",
        Snag::Unusable => "This server signs in in a way that isn't supported.",
        Snag::Ended => "The sign-in was cancelled or refused in the browser.",
        Snag::Late => "The sign-in wasn't finished in time.",
        Snag::Refused => "The server didn't accept the sign-in.",
        Snag::Other => "Something went wrong on this PC.",
    }
}
