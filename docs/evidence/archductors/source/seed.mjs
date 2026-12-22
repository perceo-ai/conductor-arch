import net from "node:net"; import { randomUUID } from "node:crypto";
const sock = process.argv[2];
const rpc = (payload) => new Promise((res, rej) => { const s = net.createConnection(sock); let b = ""; s.setEncoding("utf8");
  s.on("data", (c) => { b += c; const i = b.indexOf("\n"); if (i >= 0) { s.end(); res(JSON.parse(b.slice(0, i)).payload); } }); s.on("error", rej);
  s.write(JSON.stringify({ id: randomUUID(), payload }) + "\n"); });
const t1 = await rpc({ type: "create_chat_thread", workspace: "remote-listener-fix", provider: "claude", title: "Fix Remote Listener Drop" });
const t2 = await rpc({ type: "create_chat_thread", workspace: "changes-count", provider: "codex", title: "Unify Change Counting" });
const t3 = await rpc({ type: "create_chat_thread", workspace: "ios-restyle", provider: "claude", title: "Restyle iOS Palette" });
console.log(JSON.stringify([t1, t2, t3]).slice(0, 600));
