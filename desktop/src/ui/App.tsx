import { usePeers } from "../core/link";
import { AiQuestion } from "../features/ai";
import { Pair } from "./Pair";
import { Shell } from "./Shell";

export function App() {
  const peers = usePeers();
  if (peers === null) return null;
  // An AI tool's question shows whatever the window shows, a phone linked or not.
  return (
    <>
      {peers.length === 0 ? <Pair /> : <Shell />}
      <AiQuestion />
    </>
  );
}
