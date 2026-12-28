// What a phone looks like, from what it says of itself and what the person made of it here.

/** A hole in the screen, or a bay at its top edge, in the screen's own pixels, upright. */
export interface Cut {
  kind: "hole" | "pill" | "drop" | "notch";
  x: number;
  y: number;
  width: number;
  height: number;
}

/** The screen as the phone is held by itself, in pixels, and in millimetres where the phone knows. */
export interface Screen {
  width: number;
  height: number;
  mm: [number, number] | null;
  /** The radius of its corners. */
  corner: number;
  cut: Cut | null;
}

export type Form = "phone" | "flip" | "fold" | "tablet";

/** What the phone says. */
export interface Said {
  maker: string;
  brand: string;
  /** The name it is sold as, or its code where it has none. */
  model: string;
  /** Its maker's code for the model. Empty from an app older than 1.0.0. */
  code: string;
  form: Form;
  screen: Screen | null;
}

/** Forms to choose from, for a phone that says too little of itself or something wrong. */
export const DRAWN = ["hole", "drop", "notch", "plain", "bezels", "flip", "fold", "tablet"] as const;
export type Drawn = (typeof DRAWN)[number];

export const COLOURS = ["graphite", "silver", "sand", "rose", "violet", "blue", "teal", "green"] as const;
export type Colour = (typeof COLOURS)[number];

/** What the person chose here. Whatever is missing is as the phone says. */
export interface Chosen {
  name?: string;
  brand?: string;
  model?: string;
  drawn?: Drawn;
  colour?: Colour;
  /** A picture of their own: what it is asked for by, another one for each picture. */
  picture?: string;
}

/** What the computer keeps of a phone. */
export interface Looks {
  /** What the phone itself is called. */
  name: string;
  /** Null until the phone has said it once. */
  said: Said | null;
  chosen: Chosen;
}

/** A phone as it is shown: its brand and model in words, and what to draw. */
export interface Look {
  brand: string;
  /** Whose it is, where the brand is a name of theirs, as POCO is Xiaomi's. */
  maker: string;
  /** Its maker's code, wherever the phone says one. */
  model: string;
  /** The name people know that code by, and empty where there is none or it is the same. */
  soldAs: string;
  form: Form;
  screen: Screen;
  colour: Colour | null;
  picture: string | null;
}

/** 6.7 inches with a camera in the middle, as most phones since 2020. */
const USUAL: Screen = { width: 1080, height: 2400, mm: [70, 155.5], corner: 100, cut: { kind: "hole", x: 505, y: 40, width: 70, height: 70 } };

const FORMS: Record<Drawn, { form: Form; screen: Screen }> = {
  hole: { form: "phone", screen: USUAL },
  drop: { form: "phone", screen: { ...USUAL, corner: 80, cut: { kind: "drop", x: 450, y: 0, width: 180, height: 90 } } },
  notch: { form: "phone", screen: { ...USUAL, corner: 100, cut: { kind: "notch", x: 290, y: 0, width: 500, height: 80 } } },
  plain: { form: "phone", screen: { ...USUAL, corner: 60, cut: null } },
  bezels: { form: "phone", screen: { width: 1080, height: 1920, mm: [66, 117], corner: 0, cut: null } },
  flip: { form: "flip", screen: { width: 1080, height: 2640, mm: [70, 171], corner: 90, cut: { kind: "hole", x: 505, y: 40, width: 70, height: 70 } } },
  fold: { form: "fold", screen: { width: 1968, height: 2184, mm: [133, 147], corner: 80, cut: { kind: "hole", x: 1440, y: 40, width: 70, height: 70 } } },
  tablet: { form: "tablet", screen: { width: 2560, height: 1600, mm: [237, 148], corner: 50, cut: null } },
};

const drawnBy: Record<Form, Drawn> = { phone: "hole", flip: "flip", fold: "fold", tablet: "tablet" };

/** The form in the list that is closest to what the phone says. */
export function drawnOf(said: Said | null): Drawn {
  if (!said?.screen || said.form !== "phone") return drawnBy[said?.form ?? "phone"];
  const { cut, width, height } = said.screen;
  if (cut) return cut.kind === "pill" ? "hole" : cut.kind;
  return height / width < 1.9 ? "bezels" : "plain";
}

/** A screen worth drawing: no phone says one of no size, or one like a ribbon, unless something is wrong. */
const drawable = ({ width, height }: Screen) => width > 0 && height > 0 && Math.max(width, height) / Math.min(width, height) < 4;

/** What the phone says its model is: its code, or its name from an app that does not say the code yet. */
export const modelOf = (said: Said | null): string => said?.code || said?.model || "";

/** The name people know [model] by, where that is the code of this phone. */
export function soldAs(model: string, said: Said | null): string {
  const same = (one: string, other: string) => one.trim().toLowerCase() === other.trim().toLowerCase();
  return said?.code && same(model, said.code) && !same(said.model, said.code) ? said.model : "";
}

export function lookOf({ said, chosen }: Pick<Looks, "said" | "chosen">): Look {
  const picked = chosen.drawn && chosen.drawn !== drawnOf(said) ? FORMS[chosen.drawn] : null;
  const own = said?.screen && drawable(said.screen) ? { form: said.form, screen: said.screen } : null;
  const { form, screen } = picked ?? own ?? FORMS[drawnBy[said?.form ?? "phone"]];
  const model = chosen.model ?? modelOf(said);
  return {
    brand: chosen.brand ?? said?.brand ?? "",
    maker: chosen.brand === undefined ? (said?.maker ?? "") : "",
    model,
    soldAs: soldAs(model, said),
    form,
    screen,
    colour: chosen.colour ?? null,
    picture: chosen.picture ?? null,
  };
}

/**
 * What a phone is, beside the name it goes by: only what that name does not say already. A "Galaxy A55"
 * is a Samsung SM-A556B, and "Kitchen" is a 25053PC47G (POCO F7).
 */
export function besides(name: string, { brand, model, soldAs }: Pick<Look, "brand" | "model" | "soldAs">): string {
  const has = (whole: string, part: string) => whole.toLowerCase().includes(part.toLowerCase());
  const words = [!has(model, brand) && !has(soldAs, brand) && brand, model].filter((word) => word && !has(name, word));
  if (soldAs && !has(name, soldAs)) words.push(`(${soldAs})`);
  return words.join(" ");
}

/** What is worth keeping of a draft: only what is another thing than the phone says itself. */
export function kept(draft: Chosen, { name, said }: Pick<Looks, "name" | "said">): Chosen {
  const other = <T extends string>(value: T | undefined, own: string) => {
    const words = value?.trim().replace(/\s+/g, " ") as T | undefined;
    return words && words !== own ? words : undefined;
  };
  const all: Chosen = {
    name: other(draft.name, name),
    brand: other(draft.brand, said?.brand ?? ""),
    model: other(draft.model, modelOf(said)),
    drawn: other(draft.drawn, drawnOf(said)),
    colour: draft.colour,
    picture: draft.picture,
  };
  return Object.fromEntries(Object.entries(all).filter(([, value]) => value !== undefined));
}
