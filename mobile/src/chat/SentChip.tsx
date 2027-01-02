import { useSyncExternalStore } from "react";
import { Image, Pressable, Text, View } from "react-native";
import type { Glyph } from "../page/glyphs";
import { Icon } from "../page/Icon";
import { isImage, kindOf } from "../attach/names";
import type { SentFile, Speaker } from "../link/link";
import { sent } from "../sent";
import type { Got } from "../sent/store";
import { SAVES, open, save, share } from "../sent/hand";
import { palettes, placed, size, type Scheme } from "../theme";
import { filled, words } from "../words";
import { useWide } from "../room";
import { SHARE_ICON } from "./acts";
import { FileCard } from "./FileCard";
import { ICON, type Sheet } from "./look";
import { shownWidth, seenAmong, sizeAmong, type Room } from "./pictures";
import { chat } from ".";

export function SentFiles({
  files,
  speaker,
  pictures,
  styles,
  scheme,
}: {
  readonly files: readonly SentFile[];
  readonly speaker: Speaker;
  readonly pictures: ReadonlyMap<string, string>;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const uris = useSyncExternalStore(sent.subscribe, () => sent.snapshot().uris);
  const unreadable = useSyncExternalStore(
    sent.subscribe,
    () => sent.snapshot().unreadable,
  );
  const all = new Map(
    [...uris, ...pictures].filter(([id]) => !unreadable.has(id)),
  );
  const mine = speaker === "owner";
  const room = mine ? "small" : sizeAmong(files);
  const row = (among: readonly SentFile[]) =>
    among.length === 0 ? null : (
      <View
        style={[
          styles.sentFiles,
          mine ? styles.sentFilesOwner : null,
          room === "tile" ? styles.sentTiles : null,
        ]}
      >
        {among.map((file) => (
          <SentChip
            key={file.id}
            file={file}
            picture={isImage(file.name) ? (all.get(file.id) ?? null) : null}
            room={room}
            onLook={() => chat.look(seenAmong(files, all), file.id)}
            styles={styles}
            scheme={scheme}
          />
        ))}
      </View>
    );
  if (mine) {
    return row(files);
  }
  return (
    <>
      {row(files.filter((file) => isImage(file.name)))}
      {row(files.filter((file) => !isImage(file.name)))}
    </>
  );
}

function SentChip({
  file,
  picture,
  room,
  styles,
  scheme,
  onLook,
}: {
  readonly file: SentFile;
  readonly picture: string | null;
  readonly room: Room;
  readonly onLook: () => void;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const coming = useSyncExternalStore(sent.subscribe, () =>
    sent.snapshot().coming.has(file.id),
  );
  const ratio = useSyncExternalStore(
    sent.subscribe,
    () => sent.snapshot().ratios.get(file.id) ?? 1,
  );
  if (picture !== null || (isImage(file.name) && coming)) {
    return (
      <SentPicture
        name={file.name}
        picture={picture}
        ratio={ratio}
        room={room}
        styles={styles}
        onLook={onLook}
      />
    );
  }
  if (isImage(file.name) && room !== "small") {
    return <SentTile file={file} room={room} styles={styles} scheme={scheme} />;
  }
  return <SentFileCard file={file} styles={styles} scheme={scheme} />;
}

function SentPicture({
  name,
  picture,
  ratio,
  room,
  styles,
  onLook,
}: {
  readonly name: string;
  readonly ratio: number;
  readonly picture: string | null;
  readonly room: Room;
  readonly styles: Sheet;
  readonly onLook: () => void;
}) {
  if (picture === null) {
    return (
      <View
        testID="sent-coming"
        accessibilityLabel={name}
        style={[
          room === "small" ? styles.sentPicture : styles.sentLarge,
          room === "large"
            ? placed({
                width: shownWidth(ratio),
                height: size["attachment-sent"],
              })
            : null,
          room === "tile" ? styles.sentTile : null,
          styles.sentComing,
        ]}
      />
    );
  }
  return (
    <Pressable
      testID="sent-picture"
      accessibilityRole="imagebutton"
      accessibilityLabel={name}
      onPress={onLook}
      style={room === "tile" ? styles.sentTile : styles.sentRoom}
    >
      <Image
        source={{ uri: picture }}
        style={[
          room === "small" ? styles.sentPicture : styles.sentLarge,
          room === "large"
            ? placed({
                width: shownWidth(ratio),
                height: size["attachment-sent"],
              })
            : null,
          room === "tile" ? styles.sentWhole : null,
        ]}
      />
    </Pressable>
  );
}

function SentTile({
  file,
  room,
  styles,
  scheme,
}: {
  readonly file: SentFile;
  readonly room: Room;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const got = useSyncExternalStore(sent.subscribe, sent.snapshot);
  return (
    <Pressable
      testID="sent-away"
      accessibilityRole="button"
      accessibilityLabel={file.name}
      style={[
        room === "tile" ? styles.sentTile : styles.sentAlone,
        styles.sentAway,
      ]}
      onPress={() => {
        sent.take(file, (uri) => {
          if (got.unreadable.has(file.id)) {
            void open(uri);
          }
        });
      }}
    >
      <Icon name="image-outline" size={ICON} color={palettes[scheme].muted} />
      <Text numberOfLines={1} style={styles.sentFileName}>
        {file.name}
      </Text>
      <Text style={[styles.sentFileKind, styles.sentAwaySaid]}>
        {stateOf(file, got)}
      </Text>
    </Pressable>
  );
}

function stateOf(file: SentFile, { coming, away }: Got): string {
  const part = coming.get(file.id);
  if (part !== undefined) {
    return filled(words.fileComing, {
      percent: String(Math.floor(part * 100)),
    });
  }
  return away.has(file.id) ? words.fileAway : kindOf(file.name);
}

function SentFileCard({
  file,
  styles,
  scheme,
}: {
  readonly file: SentFile;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const got = useSyncExternalStore(sent.subscribe, sent.snapshot);
  const image = isImage(file.name);
  const wide = useWide();

  function opens() {
    sent.take(file, (uri) => {
      if (!image) {
        void open(uri);
      }
    });
  }

  if (wide) {
    return (
      <Pressable
        testID="sent-file"
        accessibilityRole="button"
        accessibilityLabel={file.name}
        onPress={opens}
      >
        <FileCard
          name={file.name}
          kind={stateOf(file, got)}
          styles={styles}
          scheme={scheme}
        />
      </Pressable>
    );
  }
  return (
    <View style={styles.sentFile}>
      <Pressable
        testID="sent-file"
        accessibilityRole="button"
        accessibilityLabel={file.name}
        style={styles.sentFileOpen}
        onPress={opens}
      >
        <Icon
          name={image ? "image-outline" : "document-outline"}
          size={ICON}
          color={palettes[scheme].muted}
        />
        <View style={styles.sentFileSaid}>
          <Text numberOfLines={1} style={styles.sentFileName}>
            {file.name}
          </Text>
          <Text style={styles.sentFileKind}>{stateOf(file, got)}</Text>
        </View>
      </Pressable>
      {SAVES ? (
        <HandButton
          testID="sent-save"
          label={words.saveFile}
          icon="download-outline"
          styles={styles}
          scheme={scheme}
          onPress={() => sent.take(file, (uri) => void save(uri))}
        />
      ) : null}
      <HandButton
        testID="sent-share"
        label={words.share}
        icon={SHARE_ICON}
        styles={styles}
        scheme={scheme}
        onPress={() => sent.take(file, (uri) => void share(uri))}
      />
    </View>
  );
}

function HandButton({
  testID,
  label,
  icon,
  styles,
  scheme,
  onPress,
}: {
  readonly testID: string;
  readonly label: string;
  readonly icon: Glyph;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onPress: () => void;
}) {
  return (
    <Pressable
      testID={testID}
      accessibilityRole="button"
      accessibilityLabel={label}
      style={styles.sentHand}
      onPress={onPress}
    >
      <Icon name={icon} size={ICON} color={palettes[scheme].muted} />
    </Pressable>
  );
}
