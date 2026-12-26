import { AppWindow, AudioLines, Bell, Bot, CircleArrowUp, Info, Keyboard, MessageCircle, Phone, Smartphone, SlidersHorizontal, type LucideIcon } from "lucide-react";

export interface Category {
  id: string;
  title: string;
  icon: LucideIcon;
  also?: readonly string[];
}

export const categories: readonly Category[] = [
  { id: "phones", title: "Phones", icon: Smartphone, also: ["devices", "connection", "battery", "linked"] },
  { id: "general", title: "General", icon: SlidersHorizontal },
  { id: "notifications", title: "Notifications", icon: Bell, also: ["alerts"] },
  { id: "apps", title: "Apps and screen", icon: AppWindow, also: ["mirror", "display", "scrcpy"] },
  { id: "sound", title: "Sound and camera", icon: AudioLines, also: ["audio", "hardware"] },
  { id: "input", title: "Keyboard and trackpad", icon: Keyboard, also: ["mouse", "remote control", "touchpad"] },
  { id: "calls", title: "Calls", icon: Phone, also: ["headset"] },
  { id: "whatsapp", title: "WhatsApp", icon: MessageCircle, also: ["chats"] },
  { id: "ai", title: "AI tools", icon: Bot, also: ["mcp", "claude", "agents"] },
  { id: "updates", title: "Updates", icon: CircleArrowUp, also: ["version", "upgrade", "release notes"] },
  { id: "about", title: "About", icon: Info, also: ["version", "licence", "license", "gpl", "shortcuts"] },
];

/** Every setting by name, for the page that has it and for both searches. */
export const settings = {
  "link-phone": { title: "Link a phone", category: "phones", also: ["pair", "add phone", "connect", "cable", "usb"] },
  autostart: { title: "Start with this computer", category: "general", also: ["autostart", "login", "boot", "startup", "tray"] },
  clipboard: { title: "Share the clipboard", category: "general", also: ["copy", "paste"] },
  "sidebar-names": { title: "Show names in the sidebar", category: "general", also: ["collapse", "icons", "rail"] },
  "phone-notifications": { title: "Show phone notifications on this computer", category: "notifications", also: ["pop up", "alerts", "banner"] },
  "window-apps": { title: "Open phone apps in windows here", category: "apps", also: ["integrated mode", "mirror", "window"] },
  "screen-off": { title: "Keep the phone's screen off", category: "apps", also: ["dark", "battery", "display"] },
  microphone: { title: "Phone as microphone", category: "sound", also: ["mic", "record"] },
  speaker: { title: "Phone as speaker", category: "sound", also: ["play sound", "audio"] },
  camera: { title: "Phone as camera", category: "sound", also: ["webcam", "video"] },
  trackpad: { title: "Trackpad and keyboard from the phone", category: "input", also: ["mouse", "remote control", "touchpad"] },
  "call-sound": { title: "Call sound", category: "calls", also: ["headphones", "speaker", "microphone", "audio"] },
  "call-bluetooth": { title: "Bluetooth for calls", category: "calls", also: ["hands-free", "headset", "pair"] },
  "whatsapp-client": { title: "WhatsApp on this computer", category: "whatsapp", also: ["whatsapp web", "client", "native", "link", "unlink", "read receipts", "banned"] },
  "ai-enabled": { title: "Let AI tools use Orither", category: "ai", also: ["mcp", "claude code", "agents"] },
  "ai-log": { title: "What AI tools did", category: "ai", also: ["log", "history"] },
  "update-check": { title: "Check for updates", category: "updates", also: ["upgrade", "new version"] },
  "update-auto": { title: "Download updates by itself", category: "updates", also: ["automatic", "auto update"] },
  log: { title: "Log file", category: "about", also: ["help", "problem", "report", "bug", "diagnostics"] },
  shortcuts: { title: "Keyboard shortcuts", category: "about", also: ["keys", "hotkeys"] },
} as const satisfies Record<string, { title: string; category: string; also: readonly string[] }>;

export type SettingId = keyof typeof settings;

/** Windows has no part for a phone's calls over Bluetooth. */
const missing = (id: SettingId) => id === "call-bluetooth" && navigator.userAgent.includes("Windows");

export const settingIds = (Object.keys(settings) as SettingId[]).filter((id) => !missing(id));
export const categoryOf = (id: SettingId) => categories.find((category) => category.id === settings[id].category)!;
/** Where a setting is, for `useNav().go`. */
export const settingPath = (id: SettingId) => `settings/${settings[id].category}/${id}`;
