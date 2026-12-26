import assert from "node:assert/strict";
import { test } from "node:test";

import { faultOf } from "./fault.ts";

const failed = (name: string, message: string, stack: string) => Object.assign(new Error(message), { name, stack });

test("the log hears where it happened, in the browser of Windows and in that of Linux", () => {
  const windows = failed("TypeError", "x", "TypeError: x\n    at findCode (http://tauri.localhost/assets/index-Bq2.js:40:1234)\n    at http://tauri.localhost/assets/index-Bq2.js:9:8");
  assert.deepEqual(faultOf(windows, "\n    at Bubble (http://tauri.localhost/assets/index-Bq2.js:41:7)", "http://tauri.localhost"), { kind: "TypeError", at: ["findCode index-Bq2.js:40:1234", "index-Bq2.js:9:8", "Bubble index-Bq2.js:41:7"] });
  const linux = failed("TypeError", "x", "findCode@tauri://localhost/assets/index-Bq2.js:40:1234\n@tauri://localhost/assets/index-Bq2.js:9:8");
  assert.deepEqual(faultOf(linux, null, "tauri://localhost").at, ["findCode index-Bq2.js:40:1234", "index-Bq2.js:9:8"]);
});

test("nothing that somebody wrote gets into it", () => {
  const said = "Ci vediamo alle 10:12:30\nMarta (0212345678)";
  const error = failed("SyntaxError", said, `SyntaxError: ${said}\n    at parse (http://tauri.localhost/assets/index.js:1:2)`);
  assert.deepEqual(faultOf(error, null, "http://tauri.localhost"), { kind: "SyntaxError", at: ["parse index.js:1:2"] });
  assert.deepEqual(faultOf(said, null, "http://tauri.localhost"), { kind: "string", at: [] });
  assert.equal(faultOf(failed("Error", "Minified React error #31; visit https://react.dev/errors/31?args[]=Marta", ""), null, "x").kind, "React error #31");
});
