import { useState, useSyncExternalStore } from "react";
import { Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { useSheet } from "../chat/desk";
import { keptTogether } from "../chat/keep";
import { ICON_SMALL } from "../chat/look";
import { moving } from "../chat/motion";
import type { Around, FactPage, FactRow, Heard } from "../link/link";
import { Confirm } from "../page/Confirm";
import { useHover } from "../page/hover";
import { Icon } from "../page/Icon";
import { PaneButton } from "../page/Pane";
import { Press } from "../page/Press";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { memory } from ".";

export function FactPlace({
  row,
  open,
  onChoose,
  onFollow,
}: {
  readonly row: FactRow;
  readonly open: boolean;
  readonly onChoose: () => void;
  readonly onFollow: (row: FactRow) => void;
}) {
  const styles = useSheet();
  const { muted } = palettes[useScheme()];
  const { hovered, enter, leave } = useHover();
  const [asking, setAsking] = useState(false);
  return (
    <View
      style={open ? styles.factPlaceOpen : styles.factPlace}
      onPointerEnter={enter}
      onPointerLeave={leave}
    >
      <Pressable
        testID={`fact-${row.id}`}
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        onPress={onChoose}
        style={[styles.factRow, hovered && !open ? styles.over : null]}
      >
        <Text style={styles.factWords}>{keptTogether(row.text)}</Text>
        {row.subject === "" ? null : (
          <Text numberOfLines={1} style={styles.factSubject}>
            {row.subject}
          </Text>
        )}
        <Press
          testID={`fact-forget-${row.id}`}
          label={words.forgetFact}
          onPress={() => setAsking(true)}
          styles={styles}
          look={hovered || open ? "factButton" : "factButtonAway"}
          over="overDanger"
        >
          <Icon name="trash-outline" size={ICON_SMALL} color={muted} />
        </Press>
      </Pressable>
      {open ? <More id={row.id} onFollow={onFollow} /> : null}
      {asking ? (
        <Confirm
          testID="fact-forget"
          ask={{ name: row.text, ...words.asks.forgetFact }}
          onYes={() => memory.forget(row.id)}
          onClose={() => setAsking(false)}
        />
      ) : null}
    </View>
  );
}

function More({
  id,
  onFollow,
}: {
  readonly id: string;
  readonly onFollow: (row: FactRow) => void;
}) {
  const styles = useSheet();
  const { facts } = useSyncExternalStore(memory.subscribe, memory.snapshot);
  const shown = facts[id];
  const page = shown?.page ?? null;
  if (page === null) {
    return shown?.gone === true ? (
      <View testID="fact-gone" style={styles.factMore}>
        <Text style={styles.factAroundWhen}>{words.factGone}</Text>
      </View>
    ) : null;
  }
  return (
    <Animated.View
      testID="fact-page"
      style={[styles.factMore, moving.entering]}
    >
      <Rests page={page} onFollow={onFollow} />
    </Animated.View>
  );
}

function Rests({
  page,
  onFollow,
}: {
  readonly page: FactPage;
  readonly onFollow: (row: FactRow) => void;
}) {
  return (
    <>
      {page.heard.map((heard) => (
        <HeardRow key={heard.id} heard={heard} />
      ))}
      {page.around.map((around) => (
        <AroundRow
          key={around.id}
          page={page.id}
          around={around}
          onFollow={onFollow}
        />
      ))}
    </>
  );
}

function HeardRow({ heard }: { readonly heard: Heard }) {
  const styles = useSheet();
  return (
    <View testID="fact-heard" style={styles.factHeard}>
      <Text style={styles.factQuote}>{words.openQuote}</Text>
      <View style={styles.factHeardMain}>
        <Text selectable style={styles.factHeardText}>
          {heard.text}
        </Text>
        <View style={styles.factHeardMeta}>
          {heard.channel === null ? null : (
            <Text style={styles.factHeardWhen}>{heard.channel}</Text>
          )}
          <Text style={styles.factHeardWhen}>{heard.at}</Text>
        </View>
      </View>
    </View>
  );
}

function AroundRow({
  page,
  around,
  onFollow,
}: {
  readonly page: string;
  readonly around: Around;
  readonly onFollow: (row: FactRow) => void;
}) {
  const styles = useSheet();
  const { opens } = around;
  return opens === null ? (
    <View testID="fact-around" style={styles.factAround}>
      <AroundSaid page={page} around={around} />
    </View>
  ) : (
    <Press
      testID={`fact-around-${opens}`}
      onPress={() =>
        onFollow({ id: opens, text: around.text, learned: "", subject: "" })
      }
      styles={styles}
      look="factAround"
    >
      <AroundSaid page={page} around={around} />
    </Press>
  );
}

function AroundSaid({
  page,
  around,
}: {
  readonly page: string;
  readonly around: Around;
}) {
  const styles = useSheet();
  const { undo } = around;
  return (
    <>
      <View style={styles.factAroundMain}>
        <Text style={styles.factAroundLabel}>{around.label}</Text>
        <Text style={styles.factAroundText}>{keptTogether(around.text)}</Text>
        {around.when === "" ? null : (
          <Text style={styles.factAroundWhen}>{around.when}</Text>
        )}
      </View>
      {undo === null ? null : (
        <PaneButton
          testID={`fact-undo-${undo.fact}`}
          label={undo.label}
          icon="arrow-undo"
          onPress={() => memory.split(page, undo.fact)}
        />
      )}
    </>
  );
}
