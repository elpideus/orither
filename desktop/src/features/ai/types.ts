/** What the computer says about AI tools, under the feature `ai`. */
export const AI = "ai";

export type Kind = "read" | "act";
export type Choice = "ask" | "allow" | "never";

export interface Question {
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

export interface ToolChoice {
  name: string;
  area: string;
  title: string;
  kind: Kind;
  choice: Choice;
}

export interface State {
  enabled: boolean;
  tools: ToolChoice[];
  asking: Question[];
  /** What starts Orither's MCP server on this computer. */
  command: string;
}

export interface Entry {
  time: number;
  client: string;
  tool: string;
  phrase: string;
  kind: Kind;
  outcome: "done" | "failed" | "denied" | "refused" | "withdrawn";
  detail: string | null;
  phone: string | null;
}
