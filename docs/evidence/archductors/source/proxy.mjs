import http from "node:http"; import net from "node:net"; import fs from "node:fs"; import path from "node:path"; import { randomUUID } from "node:crypto";
const [,, dist, sock, port] = process.argv;
export function rpc(payload) {
  return new Promise((res, rej) => {
    const s = net.createConnection(sock); let buf = "";
    s.setEncoding("utf8");
    s.on("data", (c) => { buf += c; const i = buf.indexOf("\n"); if (i >= 0) { s.end(); res(JSON.parse(buf.slice(0, i)).payload); } });
    s.on("error", rej);
    s.write(JSON.stringify({ id: randomUUID(), payload }) + "\n");
  });
}
const types = { ".js": "text/javascript", ".css": "text/css", ".html": "text/html", ".svg": "image/svg+xml", ".woff2": "font/woff2", ".png": "image/png" };
http.createServer(async (req, res) => {
  if (req.method === "POST" && req.url === "/rpc") {
    let body = ""; for await (const c of req) body += c;
    try { const out = await rpc(JSON.parse(body)); res.setHeader("content-type", "application/json"); res.end(JSON.stringify(out)); }
    catch (e) { res.statusCode = 500; res.end(String(e)); }
    return;
  }
  let p = path.join(dist, decodeURIComponent(req.url.split("?")[0])); if (!fs.existsSync(p) || fs.statSync(p).isDirectory()) p = path.join(dist, "index.html");
  res.setHeader("content-type", types[path.extname(p)] || "application/octet-stream"); fs.createReadStream(p).pipe(res);
}).listen(+port, "127.0.0.1", () => console.log("listening", port));
