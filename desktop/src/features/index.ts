import type { Feature } from "../core/feature";
import { apps } from "./apps";
import { calls } from "./calls";
import { useWhatsAppUnread } from "./chats";
import { clipboard } from "./clipboard";
import { devices } from "./devices";
import { drag } from "./drag";
import { files } from "./files";
import { gallery } from "./gallery";
import { helper } from "./helper";
import { input } from "./input";
import { messages } from "./messages";
import { search } from "./search";
import { settings } from "./settings";
import { setupFeature } from "./setup";
import { transfers } from "./transfers";
import { updatesFeature } from "./updates";
import { whatsapp } from "./whatsapp";

/** Every feature. Those with tabs appear in this order in the sidebar, after Home, ordered by use. */
export const features: Feature[] = [
  { ...whatsapp, useCount: useWhatsAppUnread },
  messages,
  calls,
  gallery,
  files,
  clipboard,
  apps,
  settings,
  search,
  transfers,
  drag,
  helper,
  input,
  updatesFeature,
  setupFeature,
  devices,
];
