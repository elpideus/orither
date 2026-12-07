import { Bot, ChevronDown, ScrollText } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useCallback, useEffect, useRef, useState } from "react";

import { call, useNotice } from "../../core/link";
import { ease, spring } from "../../core/motion";
import { Button, CopyButton, Toggle, when } from "../../ui/kit";
import "./ai.css";

const ID = "ai";

type Kind = "read" | "act";
type Choice = "ask" | "allow" | "never";

interface Question {
  id: number;
  tool: string;
  title: string;
  kind: Kind;
  /** Finishes "An AI tool wants to …", written by Orither from what the tool would do. */
  phrase: string;
  /** The name the AI tool gave itself. */
  client: string;
  /** The phone it is for, when more than one is linked. */
  phone: string | null;
}

interface ToolChoice {
  name: string;
  area: string;
  title: string;
  kind: Kind;
  choice: Choice;
}

interface State {
  enabled: boolean;
  tools: ToolChoice[];
  asking: Question[];
  /** What starts Orither's MCP server on this computer. */
  command: string;
}

interface Entry {
  time: number;
  client: string;
  tool: string;
  phrase: string;
  kind: Kind;
  outcome: "done" | "failed" | "denied" | "refused" | "withdrawn";
  detail: string | null;
  phone: string | null;
}

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

/**
 * The question an AI tool's request waits on. It shows over whatever page is open,
 * one at a time, oldest first; Escape is Deny.
 */
export function AiQuestion() {
  const [asking, setAsking] = useState<Question[]>([]);
  useEffect(() => void call<State>(ID, "state").then((state) => setAsking(state.asking), () => {}), []);
  useNotice<Question>(ID, "asking", (question) => setAsking((shown) => (shown.some(({ id }) => id === question.id) ? shown : [...shown, question])), { everyPhone: true });
  useNotice<{ id: number }>(ID, "settled", ({ id }) => setAsking((shown) => shown.filter((question) => question.id !== id)), { everyPhone: true });

  const current = asking[0];
  const dialog = useRef<HTMLDivElement>(null);
  const answer = useCallback(
    (reply: "once" | "always" | "deny") => {
      if (!current) return;
      setAsking((shown) => shown.filter(({ id }) => id !== current.id));
      void call(ID, "answer", { id: current.id, answer: reply });
    },
    [current],
  );

  useEffect(() => {
    if (!current) return;
    dialog.current?.focus();
    const deny = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      answer("deny");
    };
    // Before the window's own Escape, which would also go back to Home.
    window.addEventListener("keydown", deny, true);
    return () => window.removeEventListener("keydown", deny, true);
  }, [current, answer]);

  return (
    <AnimatePresence>
      {current && (
        <motion.div className="ai-scrim" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0, transition: { duration: 0.15, ease: ease.out } }}>
          <motion.div
            key={current.id}
            ref={dialog}
            className="ai-question"
            role="alertdialog"
            aria-modal="true"
            aria-labelledby="ai-question-title"
            aria-describedby="ai-question-from"
            tabIndex={-1}
            initial={{ opacity: 0, y: 10, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1, transition: { duration: 0.24, ease: ease.out } }}
            exit={{ opacity: 0, scale: 0.98, transition: { duration: 0.15, ease: ease.out } }}
          >
            <span className="ai-glyph">
              <Bot size={20} />
            </span>
            <div className="ai-question-words">
              <h2 id="ai-question-title">An AI tool wants to {current.phrase}</h2>
              <p id="ai-question-from">
                {current.client}
                {current.phone && ` · ${current.phone}`}
                {asking.length > 1 && <span className="num"> · {asking.length - 1} more waiting</span>}
              </p>
            </div>
            <div className="ai-question-actions">
              <Button onClick={() => answer("deny")}>Deny</Button>
              <span className="spacer" />
              <Button onClick={() => answer("always")} title={`“${current.title}” goes ahead without asking from now on. Settings can change that.`}>
                Always allow
              </Button>
              <Button kind="primary" onClick={() => answer("once")}>
                Allow once
              </Button>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

const CHOICES: { id: Choice; label: string }[] = [
  { id: "ask", label: "Ask" },
  { id: "allow", label: "Allow" },
  { id: "never", label: "Never" },
];

function ChoiceSwitch({ tool, onChange }: { tool: ToolChoice; onChange: (choice: Choice) => void }) {
  return (
    <div className="ai-choice" role="radiogroup" aria-label={tool.title}>
      {CHOICES.map(({ id, label }) => {
        const on = tool.choice === id;
        return (
          <button key={id} role="radio" aria-checked={on} onClick={() => !on && onChange(id)}>
            {on && <motion.span className="ai-choice-mark" layoutId={`ai-choice-${tool.name}`} transition={spring.snappy} />}
            <span>{label}</span>
          </button>
        );
      })}
    </div>
  );
}

const OUTCOMES: Record<Entry["outcome"], string> = { done: "Done", failed: "Failed", denied: "Not allowed", refused: "Off", withdrawn: "Withdrawn" };

function Log({ entries, onForget }: { entries: Entry[]; onForget: () => void }) {
  const [all, setAll] = useState(false);
  const shown = all ? entries : entries.slice(0, 12);
  return (
    <div className="ai-log">
      <div className="ai-log-head">
        <h3>What AI tools did</h3>
        <span className="spacer" />
        <Button kind="quiet" onClick={onForget}>
          Clear
        </Button>
      </div>
      <ol>
        {shown.map((entry) => (
          <li key={`${entry.time}-${entry.tool}-${entry.phrase}`} data-outcome={entry.outcome}>
            <time className="num dim">{when(entry.time)}</time>
            <div>
              <p>{capital(entry.phrase)}</p>
              <p className="dim">
                {entry.client}
                {entry.phone && ` · ${entry.phone}`}
                {entry.detail && ` · ${entry.detail}`}
              </p>
            </div>
            <span className="ai-outcome">{OUTCOMES[entry.outcome]}</span>
          </li>
        ))}
      </ol>
      {entries.length > shown.length && (
        <Button kind="quiet" onClick={() => setAll(true)}>
          Show all {entries.length}
        </Button>
      )}
    </div>
  );
}

/** The AI tools part of Settings: the switch, how to add Orither, each tool's choice, and the log. */
export function AiSettings() {
  const [state, setState] = useState<State>();
  const [entries, setEntries] = useState<Entry[]>([]);
  const [choosing, setChoosing] = useState(false);
  useEffect(() => {
    void call<State>(ID, "state").then(setState, () => {});
    void call<Entry[]>(ID, "log").then(setEntries, () => {});
  }, []);
  useNotice<Entry>(ID, "logged", (entry) => setEntries((shown) => [entry, ...shown]), { everyPhone: true });

  if (!state) return null;
  const change = (method: string, body: object) => void call<State>(ID, method, body).then(setState, () => {});
  const areas = [...new Set(state.tools.map(({ area }) => area))];
  const add = `claude mcp add orither -- ${state.command}`;

  return (
    <section className="pane settings-group">
      <div className="pane-head">
        <h2>AI tools</h2>
      </div>
      <div className="settings-options">
        <div className="option">
          <Bot size={18} />
          <strong>Let AI tools control Orither</strong>
          <p>Claude Code, Demido Studio and other AI tools on this computer can read your phones' things, and act on them when you allow it. Orither asks before anything that acts.</p>
          <Toggle on={state.enabled} label="Let AI tools control Orither" onChange={(on) => change("enable", { on })} />
        </div>
      </div>
      {state.enabled && (
        <div className="ai-more">
          <div className="ai-command">
            <p className="dim">To add Orither to Claude Code, run this in a terminal. Other AI tools take the part after “--” as the command of an MCP server.</p>
            <div className="ai-command-line">
              <code className="selectable">{add}</code>
              <CopyButton text={add} />
            </div>
          </div>
          <button className="ai-disclosure" aria-expanded={choosing} onClick={() => setChoosing(!choosing)}>
            <ChevronDown size={16} />
            Choose for each tool
            <span className="dim">Reading is allowed and acting asks, unless you choose otherwise.</span>
          </button>
          <AnimatePresence initial={false}>
            {choosing && (
              <motion.div className="ai-tools" initial={{ opacity: 0, height: 0 }} animate={{ opacity: 1, height: "auto" }} exit={{ opacity: 0, height: 0 }} transition={spring.glide}>
                {areas.map((area) => (
                  <div key={area} className="ai-area">
                    <h3>{area}</h3>
                    {state.tools
                      .filter((tool) => tool.area === area)
                      .map((tool) => (
                        <div key={tool.name} className="ai-tool">
                          <span>{tool.title}</span>
                          <span className="dim">{tool.kind === "read" ? "Reads" : "Acts"}</span>
                          <ChoiceSwitch tool={tool} onChange={(choice) => change("choose", { tool: tool.name, choice })} />
                        </div>
                      ))}
                  </div>
                ))}
              </motion.div>
            )}
          </AnimatePresence>
        </div>
      )}
      {entries.length > 0 ? (
        <Log entries={entries} onForget={() => void call(ID, "forget").then(() => setEntries([]))} />
      ) : (
        state.enabled && (
          <p className="ai-log-empty dim">
            <ScrollText size={15} />
            What AI tools do through Orither shows here.
          </p>
        )
      )}
    </section>
  );
}
