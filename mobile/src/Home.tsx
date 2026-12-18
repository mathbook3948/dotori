import { useSyncExternalStore } from "react";
import { Chat } from "./chat/Chat";
import { Connect } from "./pc/Connect";
import { connection } from "./pc";

export function Home() {
  const { phase } = useSyncExternalStore(
    connection.subscribe,
    connection.snapshot,
  );
  return phase === "unpaired" || phase === "joining" ? <Connect /> : <Chat />;
}
