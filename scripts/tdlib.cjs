const fs = require("node:fs");
const { getTdjson } = require("prebuilt-tdlib");
fs.mkdirSync("src-tauri/native", { recursive: true });
fs.copyFileSync("android/src/main/assets/TG-WS-Proxy-LICENSE.txt", "src-tauri/native/TG-WS-Proxy-LICENSE.txt");
fs.copyFileSync(
  getTdjson(),
  "src-tauri/native/" +
    (process.platform === "win32" ? "tdjson.dll" : "libtdjson.so"),
);
