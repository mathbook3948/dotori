import { useState } from "react";
import { Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import type { Job, JobNow } from "../link/link";
import { Icon } from "../page/Icon";
import { Press } from "../page/Press";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { AgentMark } from "./AgentMark";
import { JOB_CHEVRON, JOB_MARK } from "./jobParts";
import { JobSaid } from "./JobSaid";
import {
  agentOf,
  ranOf,
  stepsHead,
  timeline,
  type Going,
  type Row,
} from "./jobs";
import { keptTogether } from "./keep";
import { ICON, type Sheet } from "./look";
import { moving } from "./motion";

export function JobFold({
  job,
  now,
  going,
  clock,
  styles,
  scheme,
  onStop,
}: {
  readonly job: Job;
  readonly now: JobNow | undefined;
  readonly going: Going;
  readonly clock: number;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onStop: () => void;
}) {
  const { muted } = palettes[scheme];
  const [open, setOpen] = useState(false);
  const ran = ranOf(job, now);
  return (
    <>
      <Pressable
        testID="job"
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        onPress={() => setOpen(!open)}
        style={styles.jobHead}
      >
        <View style={styles.jobHeadMark}>
          <AgentMark agent={ran?.agent ?? null} size={JOB_MARK} color={muted} />
        </View>
        <View style={styles.jobHeadWords}>
          <View style={styles.jobHeadTitle}>
            <Text style={styles.jobTitle}>{keptTogether(job.title)}</Text>
            {ran === null ? null : (
              <Text testID="job-pc" numberOfLines={1} style={styles.jobPc}>
                {ran.pc}
              </Text>
            )}
          </View>
          <JobSaid
            testID="job-said"
            said={going.said}
            took={going.took}
            failed={going.ink === "danger"}
            styles={styles}
          />
        </View>
        <View style={styles.jobStopPlace}>
          {going.stoppable ? (
            <Press
              testID="job-stop"
              label={words.jobStop}
              onPress={(event) => {
                event.stopPropagation();
                onStop();
              }}
              styles={styles}
              look="stripButton"
            >
              <Icon name="stop-circle-outline" size={ICON} color={muted} />
            </Press>
          ) : null}
        </View>
        <View style={styles.jobChevron}>
          <Icon
            name={open ? "chevron-up" : "chevron-down"}
            size={JOB_CHEVRON}
            wideSize={JOB_CHEVRON}
            color={muted}
          />
        </View>
      </Pressable>
      {open ? (
        <Details job={job} now={now} clock={clock} styles={styles} />
      ) : null}
    </>
  );
}

function Details({
  job,
  now,
  clock,
  styles,
}: {
  readonly job: Job;
  readonly now: JobNow | undefined;
  readonly clock: number;
  readonly styles: Sheet;
}) {
  const ran = ranOf(job, now);
  return (
    <Animated.View
      testID="job-details"
      style={[styles.jobDetails, moving.entering]}
    >
      {ran === null ? null : (
        <View testID="job-agent" style={styles.jobDetail}>
          <Text style={styles.jobSheetLabel}>{words.jobAgent}</Text>
          <Text style={styles.jobAgent}>{agentOf(ran)}</Text>
        </View>
      )}
      <View style={styles.jobDetail}>
        <Text style={styles.jobSheetLabel}>{stepsHead(now)}</Text>
        {timeline(job, now, clock).map((row) => (
          <Step key={row.id} row={row} styles={styles} />
        ))}
      </View>
      {job.brief === "" ? null : (
        <View testID="job-brief" style={styles.jobDetail}>
          <Text style={styles.jobSheetLabel}>{words.jobBrief}</Text>
          <Text style={styles.jobAgent}>{job.brief}</Text>
        </View>
      )}
    </Animated.View>
  );
}

const INKS = {
  danger: "jobRowFailed",
  muted: "jobRowMuted",
  text: "jobRowText",
} as const;

function Step({ row, styles }: { readonly row: Row; readonly styles: Sheet }) {
  return (
    <View testID={`job-step-${row.id}`} style={styles.jobStep}>
      <Text style={styles[INKS[row.ink]]}>{keptTogether(row.said)}</Text>
      {row.when === null ? null : (
        <Text style={styles.jobStepWhen}>{row.when}</Text>
      )}
    </View>
  );
}
