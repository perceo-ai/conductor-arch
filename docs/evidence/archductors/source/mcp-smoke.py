import json, subprocess, sys
B = sys.argv[1]
env = dict(__import__("os").environ, ARCHDUCTOR_ARCHDUCTOR_ID="1")
p = subprocess.Popen([B + "/archductor", "mcp", "serve", "--profile", "session"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=env)
n = 0
def call(method, params=None):
    global n; n += 1
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": n, "method": method, "params": params or {}}) + "\n"); p.stdin.flush()
    return json.loads(p.stdout.readline())
call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "smoke", "version": "0"}})
tools = [t["name"] for t in call("tools/list")["result"]["tools"]]
print("tools:", len(tools), sorted(tools))
def tool(name, args):
    r = call("tools/call", {"name": name, "arguments": args})["result"]
    text = r["content"][0]["text"]
    print(f"{name}{json.dumps(args)} -> error={r.get('isError', False)} {text[:160]}")
    return r
tool("my_targets", {})
tool("create_chat", {"workspace": "ios-restyle", "provider": "claude", "title": "Spawned By Manager"})
tool("rename_chat", {"workspace": "ios-restyle", "thread_id": 9, "title": "Renamed By Manager"})
tool("archive_chat", {"thread_id": 9})
tool("reopen_chat", {"thread_id": 9})
tool("rename_workspace", {"workspace": "changes-count-2", "new_name": "changes-count"})
tool("archive_workspace", {"workspace": "changes-count"})
tool("restore_workspace", {"workspace": "changes-count"})
tool("create_workspace", {"repository": "demo", "name": "manager-made", "branch": "manager-made"})
tool("delete_workspace", {"workspace": "manager-made"})
tool("stop_session", {"thread_id": 1})
tool("rename_workspace", {"workspace": "@archductors", "new_name": "x"})
tool("archive_chat", {"thread_id": 8})
tool("rename_chat", {"workspace": "ios-restyle", "thread_id": 8, "title": "Hijack"})
tool("create_pull_request", {"workspace": "ios-restyle"})
p.stdin.close(); p.wait()
