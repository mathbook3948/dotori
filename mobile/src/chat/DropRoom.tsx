import {
  useState,
  type ClipboardEvent,
  type DragEvent,
  type ReactNode,
} from "react";
import { View } from "react-native";
import { filesOf, holdsFiles, holdsText } from "../attach/given";
import { given } from "../attach/pick";
import type { Sheet } from "./look";
import { chat } from ".";

const styles = {
  room: { display: "contents" },
  over: { position: "absolute", inset: 0 },
} as const;

async function take(holder: unknown) {
  chat.attach(await given(filesOf(holder)));
}

export function DropRoom({
  sheet,
  children,
}: {
  readonly sheet: Sheet;
  readonly children: ReactNode;
}) {
  const [over, setOver] = useState(false);

  function entered(event: DragEvent) {
    if (holdsFiles(event.dataTransfer)) {
      event.preventDefault();
      setOver(true);
    }
  }

  function dropped(event: DragEvent) {
    event.preventDefault();
    setOver(false);
    void take(event.dataTransfer);
  }

  function pasted(event: ClipboardEvent) {
    const { clipboardData } = event;
    if (holdsFiles(clipboardData) && !holdsText(clipboardData)) {
      event.preventDefault();
      void take(clipboardData);
    }
  }

  return (
    <div style={styles.room} onDragEnter={entered} onPaste={pasted}>
      {children}
      {over ? (
        <div
          data-testid="drop-room"
          style={styles.over}
          onDragOver={(event) => event.preventDefault()}
          onDragLeave={() => setOver(false)}
          onDrop={dropped}
        >
          <Ring sheet={sheet} />
        </div>
      ) : null}
    </div>
  );
}

function Ring({ sheet: styles }: { readonly sheet: Sheet }) {
  return <View pointerEvents="none" style={styles.dropRing} />;
}
