import { useId, useState, type ReactNode } from "react";
import { Pressable, Text, TextInput, View } from "react-native";
import { tick } from "../feel";
import { Confirm } from "../page/Confirm";
import { Sheet as ModalSheet, SheetHead } from "../page/Sheet";
import { sheet as sheetStore } from "../page/store";
import { useWide } from "../room";
import { palettes, type Scheme } from "../theme";
import { filled, words } from "../words";
import type { Sheet } from "./look";
import type { Channel } from "./TopicMenu";
import { MAX_INSTRUCTIONS, MAX_TOPIC_NAME } from "./store";
import { chat } from ".";

export type Removed = { readonly id: string; readonly name: string };

export function TopicModals({
  active,
  adding,
  removing,
  styles,
  scheme,
  onAddSubmit,
  onAddClose,
  onRemoveConfirm,
  onRemoveClose,
}: {
  readonly active: boolean;
  readonly adding: boolean;
  readonly removing: Removed | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onAddSubmit: (name: string) => void;
  readonly onAddClose: () => void;
  readonly onRemoveConfirm: (target: Removed) => void;
  readonly onRemoveClose: () => void;
}) {
  if (!active) {
    return null;
  }
  return (
    <>
      {adding ? (
        <AddTopicSheet
          connected={active}
          styles={styles}
          scheme={scheme}
          onSubmit={onAddSubmit}
          onClose={onAddClose}
        />
      ) : null}
      {removing === null ? null : (
        <Confirm
          testID="topic-remove"
          ask={{
            name: removing.name,
            title: words.asks.removeTopic.title,
            yes: words.asks.removeTopic.yes,
          }}
          onYes={() => onRemoveConfirm(removing)}
          onClose={onRemoveClose}
        />
      )}
    </>
  );
}

function TopicForm({
  id,
  name,
  title,
  submitLabel,
  ready,
  holds = false,
  styles,
  onSubmit,
  onClose,
  children,
}: {
  readonly id: string;
  readonly name: string;
  readonly title: string;
  readonly submitLabel: string;
  readonly ready: boolean;
  readonly holds?: boolean;
  readonly styles: Sheet;
  readonly onSubmit: () => void;
  readonly onClose: () => void;
  readonly children: ReactNode;
}) {
  const wide = useWide();
  return (
    <ModalSheet
      id={id}
      testID={`${name}-sheet`}
      holds={holds}
      onClose={onClose}
    >
      <SheetHead id={id}>
        <View style={styles.topicModalHead}>
          <Text
            accessibilityRole="header"
            numberOfLines={1}
            style={styles.topicModalTitle}
          >
            {title}
          </Text>
        </View>
      </SheetHead>
      <View style={styles.topicModalField}>{children}</View>
      <View
        style={wide ? styles.topicModalButtonsWide : styles.topicModalButtons}
      >
        <Pressable
          testID={`${name}-cancel`}
          accessibilityRole="button"
          onPress={() => sheetStore.leave(id, onClose)}
          style={styles.topicModalCancel}
        >
          <Text
            style={
              wide
                ? styles.topicModalCancelTextWide
                : styles.topicModalCancelText
            }
          >
            {words.cancel}
          </Text>
        </Pressable>
        <Pressable
          testID={`${name}-submit`}
          accessibilityRole="button"
          disabled={!ready}
          onPress={onSubmit}
          style={ready ? styles.topicModalSubmit : styles.topicAddButtonOff}
        >
          <Text
            style={
              ready ? styles.topicModalSubmitText : styles.topicAddButtonOffText
            }
          >
            {submitLabel}
          </Text>
        </Pressable>
      </View>
    </ModalSheet>
  );
}

function AddTopicSheet({
  connected,
  styles,
  scheme,
  onSubmit,
  onClose,
}: {
  readonly connected: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onSubmit: (name: string) => void;
  readonly onClose: () => void;
}) {
  const id = useId();
  const [draft, setDraft] = useState("");
  const trimmed = draft.trim();
  const ready =
    connected && trimmed !== "" && Array.from(trimmed).length <= MAX_TOPIC_NAME;

  function submit() {
    if (!ready) {
      return;
    }
    tick();
    sheetStore.leave(id, () => {
      onClose();
      onSubmit(trimmed);
    });
  }

  return (
    <TopicForm
      id={id}
      name="topic-add"
      title={words.newTopic}
      submitLabel={words.createTopic}
      ready={ready}
      styles={styles}
      onSubmit={submit}
      onClose={onClose}
    >
      <TextInput
        testID="topic-add-input"
        value={draft}
        onChangeText={setDraft}
        placeholder={words.newTopicName}
        placeholderTextColor={palettes[scheme].muted}
        maxLength={MAX_TOPIC_NAME}
        autoFocus
        returnKeyType="done"
        onSubmitEditing={submit}
        style={styles.topicAddInput}
      />
    </TopicForm>
  );
}

export function InstructionsSheet({
  target,
  kept,
  connected,
  styles,
  onClose,
}: {
  readonly target: Channel;
  readonly kept: string;
  readonly connected: boolean;
  readonly styles: Sheet;
  readonly onClose: () => void;
}) {
  const id = useId();
  const [typed, setTyped] = useState<{
    readonly over: string;
    readonly text: string;
  } | null>(null);
  const before = typed?.over ?? kept;
  const draft = typed?.text ?? kept;
  const written = draft.trim();
  const tooLong = Array.from(written).length > MAX_INSTRUCTIONS;
  const ready = connected && !tooLong;

  function submit() {
    if (written === before || chat.instructTopic(target.id, before, written)) {
      tick();
      sheetStore.leave(id, onClose);
    }
  }

  return (
    <TopicForm
      id={id}
      name="topic-instructions"
      title={filled(words.topicInstructionsOf, { name: target.name })}
      submitLabel={words.topicInstructionsSave}
      ready={ready}
      holds={draft !== before}
      styles={styles}
      onSubmit={submit}
      onClose={onClose}
    >
      <TextInput
        testID="topic-instructions-input"
        accessibilityLabel={words.topicInstructions}
        value={draft}
        onChangeText={(text) =>
          setTyped(text === before ? null : { over: before, text })
        }
        multiline
        autoFocus
        style={[styles.topicAddInput, styles.topicInstructionsInput]}
      />
      {tooLong ? (
        <Text
          testID="topic-instructions-refused"
          style={styles.topicModalRefused}
        >
          {filled(words.topicInstructionsTooLong, {
            n: String(MAX_INSTRUCTIONS),
          })}
        </Text>
      ) : null}
    </TopicForm>
  );
}
