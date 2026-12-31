import type { Link, LinkEvent } from "./link";

const no = () => false;

export function quietLink(answers: Partial<Link> = {}) {
  let receive: ((event: LinkEvent) => void) | null = null;
  const link: Link = {
    open(hear) {
      receive = hear;
      return () => {
        receive = null;
      };
    },
    say: no,
    decide: no,
    retry: no,
    stopJob: no,
    readFile: no,
    answerForm: no,
    watchScreen: no,
    nextFrame: no,
    toScreen: no,
    glance: no,
    find: no,
    past: no,
    routines: no,
    turnRoutine: no,
    removeRoutine: no,
    skills: no,
    skill: no,
    removeSkill: no,
    changeSkill: no,
    memory: no,
    fact: no,
    forgetFact: no,
    splitFact: no,
    splitAlias: no,
    splitGroupName: no,
    leaveGroup: no,
    settings: no,
    setSetting: no,
    vault: no,
    changeSecret: no,
    forgetSecret: no,
    changeSite: no,
    unlinkSite: no,
    connectors: no,
    addConnector: no,
    changeConnector: no,
    connectorLogin: no,
    removeConnector: no,
    setScriptConnectorAsk: no,
    removeScriptConnector: no,
    usage: no,
    watched: no,
    notices: no,
    recall: no,
    openTopic: no,
    addTopic: no,
    removeTopic: no,
    instructTopic: no,
    arrangeTopics: no,
    close() {},
    ...answers,
  };
  return {
    link,
    send: (event: LinkEvent) => receive?.(event),
    open: () => receive !== null,
  };
}
