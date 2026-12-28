import { useEffect, useState } from "react";

import { call, useNotice } from "../../core/link";
import { Button, CopyButton, Group, Option, Select, Toggle, when } from "../../ui/kit";
import { OptionBones } from "../../ui/Skeleton";
import { Setting } from "../settings/Setting";
import { AI, type Choice, type Entry, type State } from "./types";
import "./ai.css";

const CHOICES: { value: Choice; label: string }[] = [
  { value: "ask", label: "Ask each time" },
  { value: "allow", label: "Allow" },
  { value: "never", label: "Never" },
];

const OUTCOMES: Record<Entry["outcome"], string> = { done: "Done", failed: "Failed", denied: "Denied", refused: "Turned off", withdrawn: "Withdrawn" };
const SHOWN = 12;

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

function Log() {
  const [entries, setEntries] = useState<Entry[]>();
  const [all, setAll] = useState(false);
  useEffect(() => void call<Entry[]>(AI, "log").then(setEntries, () => setEntries([])), []);
  useNotice<Entry>(AI, "logged", (entry) => setEntries((shown = []) => [entry, ...shown]), { everyPhone: true });
  if (!entries) return null;
  return (
    <Group title="Activity">
      <Setting id="ai-log" detail={entries.length ? undefined : "Nothing yet."}>
        {entries.length > 0 && <Button onClick={() => void call(AI, "forget").then(() => setEntries([]))}>Clear</Button>}
      </Setting>
      {(all ? entries : entries.slice(0, SHOWN)).map((entry) => (
        <Option
          key={`${entry.time}-${entry.tool}-${entry.phrase}`}
          title={capital(entry.phrase)}
          detail={[entry.client, entry.phone, entry.detail].filter(Boolean).join(" · ")}
        >
          <span data-outcome={entry.outcome}>{OUTCOMES[entry.outcome]}</span>
          <time className="num">{when(entry.time)}</time>
        </Option>
      ))}
      {!all && entries.length > SHOWN && (
        <Option title={`${entries.length - SHOWN} more`}>
          <Button onClick={() => setAll(true)}>Show all</Button>
        </Option>
      )}
    </Group>
  );
}

/** What AI tools on this computer may do through Orither: the switch, each tool's choice, and what they did. */
export function AiSettings() {
  const [state, setState] = useState<State>();
  useEffect(() => void call<State>(AI, "state").then(setState, () => {}), []);
  if (!state) return <OptionBones of={[[2, "switch"]]} />;
  const change = (method: string, body: object) => void call<State>(AI, method, body).then(setState, () => {});
  const areas = [...new Set(state.tools.map(({ area }) => area))];
  const add = `claude mcp add orither -- ${state.command}`;

  return (
    <>
      <Group>
        <Setting id="ai-enabled" detail="Claude Code and other AI tools on this computer can read what is on your phones. Orither asks you before anything that acts.">
          <Toggle on={state.enabled} label="Let AI tools use Orither" onChange={(on) => change("enable", { on })} />
        </Setting>
        {state.enabled && (
          <Option
            title="Add Orither to Claude Code"
            detail={
              <>
                Run this in a terminal. Other AI tools take the part after “--” as the command of an MCP server.
                <code className="ai-command selectable">{add}</code>
              </>
            }
          >
            <CopyButton text={add} />
          </Option>
        )}
      </Group>
      {state.enabled &&
        areas.map((area) => (
          <Group key={area} title={area}>
            {state.tools
              .filter((tool) => tool.area === area)
              .map((tool) => (
                <Option key={tool.name} title={tool.title}>
                  <Select label={tool.title} value={tool.choice} options={CHOICES} onChange={(choice) => change("choose", { tool: tool.name, choice })} />
                </Option>
              ))}
          </Group>
        ))}
      <Log />
    </>
  );
}
