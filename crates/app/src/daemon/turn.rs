//! What each turn of the assistant is given: its channels, model and tools, wired fresh
//! whenever this PC starts running the assistant.

use std::sync::Arc;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::record::sqlite::SqliteStore;
use dotori_core::channel::AppWindow;
use dotori_core::channel::Channel;
use dotori_core::llm::Model;
use dotori_core::record::RecordStore;
use dotori_core::runtime::Ports;
use dotori_core::sub_session::SubSessionRunner;
use dotori_core::tool::Ends;
use dotori_core::tool::Toolbox;
use dotori_mcp::routine::Web;
use dotori_memory::Memory;

use crate::channel_slots::ChannelSlots;
use crate::check_in::CheckInChannel;
use crate::check_in::Talk;
use crate::check_tools::CheckToolbox;
use crate::confirm::Asking;
use crate::confirm::DecisionChannel;
use crate::desktop::Desktops;
use crate::desktop::WithDesktop;
use crate::fleet::Fleet;
use crate::fleet::Listing;
use crate::greeting;
use crate::greeting::Greeting;
use crate::handoff::HandedOff;
use crate::handoff::Handoff;
use crate::handoff::RunningJobs;
use crate::identity;
use crate::job_list::JobList;
use crate::language;
use crate::main_session::AgentApp;
use crate::main_session::Fenced;
use crate::main_session::FencedTools;
use crate::main_session::Linked;
use crate::main_session::Route;
use crate::on_demand::OnDemand;
use crate::outbound::Checked;
use crate::outbound::Outbound;
use crate::own_work::Counted;
use crate::own_work::OwnWork;
use crate::pc_tools::PcTools;
use crate::room_cards::RoomCards;
use crate::routines::KnownRuns;
use crate::routines::OtherPcs;
use crate::routines::RoutineChannel;
use crate::routines::Routines;
use crate::routines::RunRecord;
use crate::tool_place;
use crate::topics::TopicChannel;
use crate::vault::Vault;

/// The services a turn of the assistant is wired from.
pub(super) struct Turn {
    pub(super) app: Arc<AppChannel>,
    pub(super) route: Arc<Route>,
    pub(super) rooms: Arc<RoomCards>,
    pub(super) slots: Arc<ChannelSlots>,
    pub(super) routines: Arc<Routines>,
    pub(super) web: Arc<dyn Web>,
    pub(super) vault: Arc<Vault>,
    pub(super) checks: Arc<dyn CheckToolbox>,
    pub(super) runs: Arc<dyn RunRecord>,
    pub(super) returns: SqliteStore,
    pub(super) lives_since: i64,
    pub(super) decision: Arc<DecisionChannel>,
    pub(super) topic_channel: Arc<TopicChannel>,
    pub(super) records: Arc<dyn RecordStore>,
    pub(super) talk: Arc<Talk>,
    pub(super) desktops: Arc<Desktops>,
    pub(super) model: Arc<dyn Model>,
    pub(super) fleet: Arc<Fleet>,
    pub(super) memory: Arc<Memory>,
    pub(super) asking: Arc<Asking>,
    pub(super) toolbox: Arc<dyn Toolbox>,
    pub(super) topics: Arc<crate::topics::Topics>,
    pub(super) sub_sessions: Arc<HandedOff>,
    pub(super) handoff: Arc<Handoff>,
    pub(super) linked: Option<Linked>,
    pub(super) pc_tools: Arc<PcTools>,
    pub(super) outbound: Arc<Outbound>,
    pub(super) own_work: Arc<OwnWork>,
}

impl Turn {
    /// The ports for a new run of the agent.
    pub(super) async fn ports(&self) -> Ports {
        let mut channels: Vec<(Arc<dyn Channel>, bool)> = self
            .slots
            .all()
            .into_iter()
            .map(|chat| (chat as Arc<dyn Channel>, true))
            .collect();
        channels.push((
            Arc::new(
                RoutineChannel::new(
                    Arc::clone(&self.routines),
                    Arc::clone(&self.web),
                    Arc::clone(&self.vault),
                    Arc::clone(&self.checks),
                    self.slots.all(),
                    Arc::clone(&self.app) as Arc<dyn AppWindow>,
                    KnownRuns {
                        lives_since: self.lives_since,
                        record: Arc::clone(&self.runs),
                        elsewhere: Arc::new(OtherPcs {
                            linked: self.linked.clone(),
                            routines: Arc::clone(&self.routines),
                        }),
                    },
                )
                .with_topics(Arc::clone(&self.topics))
                .with_model(Arc::clone(&self.model)),
            ) as Arc<dyn Channel>,
            false,
        ));
        channels.push((
            Arc::new(CheckInChannel::new(
                Arc::clone(&self.routines),
                Arc::clone(&self.talk),
                Arc::clone(&self.topics),
                Arc::new(OtherPcs {
                    linked: self.linked.clone(),
                    routines: Arc::clone(&self.routines),
                }),
                self.lives_since,
            )) as Arc<dyn Channel>,
            false,
        ));
        channels.push((Arc::clone(&self.decision) as Arc<dyn Channel>, false));
        channels.push((Arc::clone(&self.topic_channel) as Arc<dyn Channel>, false));
        let joined = self
            .linked
            .as_ref()
            .is_some_and(|linked| !linked.hub.approved().is_empty());
        if greeting::is_new(self.records.as_ref(), joined).await {
            let language = language::current().english_name();
            channels.push((
                Arc::new(Greeting::new(&identity::name(), language)) as Arc<dyn Channel>,
                false,
            ));
        }
        let channels = channels
            .into_iter()
            .map(|(channel, owner_talks)| {
                Arc::new(Fenced {
                    channel,
                    linked: self.linked.clone(),
                    heed: owner_talks.then(|| self.desktops.heed()),
                    outbound: Arc::clone(&self.outbound),
                }) as Arc<dyn Channel>
            })
            .collect();
        let tools: Arc<dyn Toolbox> = Arc::new(FencedTools {
            tools: Arc::new(Counted {
                own_work: Arc::clone(&self.own_work),
                rest: Arc::new(Checked {
                    outbound: Arc::clone(&self.outbound),
                    rest: Arc::new(Listing {
                        fleet: Arc::clone(&self.fleet),
                        record: self.returns.clone(),
                        memory: Arc::clone(&self.memory),
                        rest: Arc::new(JobList {
                            handoff: Arc::clone(&self.handoff),
                            fleet: Arc::clone(&self.fleet),
                            topics: Arc::clone(&self.topics),
                            rest: Arc::new(RunningJobs {
                                handoff: Arc::clone(&self.handoff),
                                fleet: Arc::clone(&self.fleet),
                                rest: Arc::new(WithDesktop {
                                    desktops: Arc::clone(&self.desktops),
                                    asking: Arc::clone(&self.asking),
                                    rest: Arc::clone(&self.toolbox),
                                }),
                            }),
                        }),
                    }),
                }),
            }),
            linked: self.linked.clone(),
        });
        if cfg!(debug_assertions)
            && let Some(wrong) = tool_place::unplaced(&tools.specs())
        {
            panic!("{wrong}");
        }
        Ports {
            app: Arc::new(AgentApp {
                app: Arc::clone(&self.app),
                route: Arc::clone(&self.route),
                rooms: Arc::clone(&self.rooms),
                linked: self.linked.clone(),
            }),
            channels,
            model: Arc::clone(&self.model),
            toolbox: Arc::new(OnDemand { rest: tools }),
            ends: Arc::clone(&self.pc_tools) as Arc<dyn Ends>,
            sub_sessions: Arc::clone(&self.sub_sessions) as Arc<dyn SubSessionRunner>,
            records: Arc::clone(&self.records),
        }
    }
}
