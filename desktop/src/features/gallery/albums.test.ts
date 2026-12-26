import assert from "node:assert/strict";
import { test } from "node:test";

import { calledAmong } from "./albums.ts";

test("albums of one name are told apart by their folders, and the others keep to their name", () => {
  const albums = [
    { id: "1", name: "Camera", folder: "DCIM/Camera", count: 9 },
    { id: "2", name: "Camera", folder: "SD card/DCIM/Camera", count: 4 },
    { id: "3", name: "Screenshots", folder: "Pictures/Screenshots", count: 2 },
  ];
  assert.deepEqual(albums.map(calledAmong(albums)), ["Camera, in DCIM/Camera", "Camera, in SD card/DCIM/Camera", "Screenshots"]);
});
