import assert from "node:assert/strict";
import { test } from "node:test";

const disk = new Map<string, string>();
globalThis.localStorage = {
  getItem: (key: string) => disk.get(key) ?? null,
  setItem: (key: string, value: string) => void disk.set(key, value),
  removeItem: (key: string) => void disk.delete(key),
  key: (at: number) => [...disk.keys()][at] ?? null,
  clear: () => disk.clear(),
  get length() {
    return disk.size;
  },
};
const { handOver, remember, setting } = await import("./settings.ts");

test("what was chosen for a phone goes to its new link", () => {
  remember("calls.sim.old", "work");
  remember("used.apps.old", { maps: 3 });
  remember("used.apps.new", { clock: 1 });
  remember("calls.sim.other", "home");
  remember("photos.size", 200);
  handOver("old", "new");
  assert.equal(setting("calls.sim.new", null), "work");
  assert.deepEqual(setting("used.apps.new", {}), { maps: 3 });
  assert.equal(setting("calls.sim.other", null), "home");
  assert.equal(setting("photos.size", 128), 200);
  assert.deepEqual([...disk.keys()].filter((key) => key.endsWith(".old")), []);
});

test("handing over once more changes nothing", () => {
  remember("calls.sim.new", "home");
  handOver("old", "new");
  assert.equal(setting("calls.sim.new", null), "home");
});
