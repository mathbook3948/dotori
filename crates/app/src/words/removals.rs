//! The words on every button that removes something the owner has, and of the modal that asks
//! before it is gone. They all live here, and a test holds them here, so such a button is never
//! worded, and so never made, without its question.

/// The words of one kind of removal.
#[derive(Debug)]
pub(crate) struct Removal {
    /// The button's label or tooltip.
    pub(crate) button: &'static str,
    /// The title of the modal, over the name of the thing.
    pub(crate) title: &'static str,
    /// The button of the modal that removes for good.
    pub(crate) yes: &'static str,
}

#[derive(Debug)]
pub(crate) struct Removals {
    pub(crate) account: Removal,
    /// An app dotori acts on without asking.
    pub(crate) app: Removal,
    pub(crate) connector: Removal,
    /// A linked PC, phone or browser.
    pub(crate) device: Removal,
    pub(crate) fact: Removal,
    pub(crate) routine: Removal,
    /// What runs sub-sessions.
    pub(crate) runner: Removal,
    /// A named token in the vault.
    pub(crate) secret: Removal,
    /// A site's account in the vault.
    pub(crate) site: Removal,
    pub(crate) skill: Removal,
    pub(crate) topic: Removal,
}

pub(super) const KOREAN: Removals = Removals {
    account: Removal {
        button: "계정 삭제",
        title: "이 계정을 삭제할까요?",
        yes: "삭제",
    },
    app: Removal {
        button: "자동 승인 해제",
        title: "이 앱의 자동 승인을 해제할까요?",
        yes: "해제",
    },
    connector: Removal {
        button: "커넥터 삭제",
        title: "이 커넥터를 삭제할까요?",
        yes: "삭제",
    },
    device: Removal {
        button: "연결 해제",
        title: "이 기기의 연결을 해제할까요?",
        yes: "연결 해제",
    },
    fact: Removal {
        button: "삭제",
        title: "이 기억을 삭제할까요?",
        yes: "삭제",
    },
    routine: Removal {
        button: "삭제",
        title: "이 루틴을 삭제할까요?",
        yes: "삭제",
    },
    runner: Removal {
        button: "실행기 삭제",
        title: "이 실행기를 삭제할까요?",
        yes: "삭제",
    },
    secret: Removal {
        button: "삭제",
        title: "이 토큰을 삭제할까요?",
        yes: "삭제",
    },
    site: Removal {
        button: "연동 해제",
        title: "이 계정 연동을 해제할까요?",
        yes: "연동 해제",
    },
    skill: Removal {
        button: "스킬 삭제",
        title: "이 스킬을 삭제할까요?",
        yes: "삭제",
    },
    topic: Removal {
        button: "삭제",
        title: "이 채널을 삭제할까요?",
        yes: "삭제",
    },
};

pub(super) const ENGLISH: Removals = Removals {
    account: Removal {
        button: "Remove account",
        title: "Remove this account?",
        yes: "Remove",
    },
    app: Removal {
        button: "Stop auto-approving",
        title: "Stop auto-approving this app?",
        yes: "Stop",
    },
    connector: Removal {
        button: "Remove connector",
        title: "Remove this connector?",
        yes: "Remove",
    },
    device: Removal {
        button: "Disconnect",
        title: "Disconnect this device?",
        yes: "Disconnect",
    },
    fact: Removal {
        button: "Delete",
        title: "Delete this memory?",
        yes: "Delete",
    },
    routine: Removal {
        button: "Delete",
        title: "Delete this routine?",
        yes: "Delete",
    },
    runner: Removal {
        button: "Remove runner",
        title: "Remove this runner?",
        yes: "Remove",
    },
    secret: Removal {
        button: "Remove",
        title: "Remove this token?",
        yes: "Remove",
    },
    site: Removal {
        button: "Unlink",
        title: "Unlink this account?",
        yes: "Unlink",
    },
    skill: Removal {
        button: "Delete skill",
        title: "Delete this skill?",
        yes: "Delete",
    },
    topic: Removal {
        button: "Delete",
        title: "Delete this channel?",
        yes: "Delete",
    },
};
