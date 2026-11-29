// Раздаёт каталог релизов (latest.json + files/) на 127.0.0.1:<порт> —
// замена /v1/update/* до каркаса сервера S1. node serve.mjs <каталог> [8789]
import http from "node:http";
import fs from "node:fs";
import path from "node:path";

const [root, port = "8789"] = process.argv.slice(2);
if (!root) throw new Error("использование: node serve.mjs <каталог> [порт]");
const base = path.resolve(root);
http
  .createServer((req, res) => {
    const rel = decodeURIComponent(new URL(req.url, "http://x").pathname).replace(/^\/+/, "");
    const file = path.resolve(base, rel);
    if (!file.startsWith(base + path.sep) || !fs.existsSync(file) || !fs.statSync(file).isFile()) {
      res.writeHead(404).end();
      return;
    }
    res.writeHead(200, { "content-type": file.endsWith(".json") ? "application/json" : "application/octet-stream" });
    fs.createReadStream(file).pipe(res);
  })
  .listen(Number(port), "127.0.0.1", () => console.log(`serve ${base} на :${port}`));
