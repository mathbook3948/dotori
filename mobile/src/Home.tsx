import { useSyncExternalStore } from "react";
import { Chat } from "./chat/Chat";
import { connection } from "./pc";
import { Welcome } from "./welcome/Welcome";

export function Home() {
  const { phase } = useSyncExternalStore(
    connection.subscribe,
    connection.snapshot,
  );
  return phase === "unpaired" || phase === "stuck" ? <Welcome /> : <Chat />;
}
