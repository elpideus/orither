#!/usr/bin/env python3
"""Drives an MCP server on stdio the way an AI tool does, and says what came back.

    mcp.py [--legacy] [--show] [--call NAME JSON]... [--cancel NAME JSON SECONDS] -- COMMAND...

It finds the server (2026-07-28's server/discover, or 2025-11-25's initialize with --legacy),
lists its tools, and makes each call in turn. Results are printed as their shape only, how
many blocks of which type and how long, since they are the person's data; --show prints text
results whole, for a test copy with nothing private in it. A tool's error is always printed.

    tools/testbed/mcp.py --call phones_list '{}' -- tools/testbed/desktop.sh mcp target/debug/orither
"""
import json
import subprocess
import sys
import threading
import time

MODERN = "2026-07-28"
META = {
    "io.modelcontextprotocol/protocolVersion": MODERN,
    "io.modelcontextprotocol/clientCapabilities": {},
    "io.modelcontextprotocol/clientInfo": {"name": "mcp.py", "version": "1"},
}


def main(argv):
    legacy, show, calls, cancels = False, False, [], []
    while argv and argv[0] != "--":
        flag = argv.pop(0)
        if flag == "--legacy":
            legacy = True
        elif flag == "--show":
            show = True
        elif flag == "--call":
            calls.append((argv.pop(0), json.loads(argv.pop(0))))
        elif flag == "--cancel":
            cancels.append((argv.pop(0), json.loads(argv.pop(0)), float(argv.pop(0))))
        else:
            sys.exit(__doc__)
    if not argv[1:]:
        sys.exit(__doc__)
    server = subprocess.Popen(argv[1:], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
    answers, arrived = {}, threading.Condition()

    def read():
        for line in server.stdout:
            message = json.loads(line)
            with arrived:
                answers[message.get("id")] = message
                arrived.notify_all()

    threading.Thread(target=read, daemon=True).start()
    counter = iter(range(1, 1_000_000))

    def send(message):
        server.stdin.write(json.dumps(message) + "\n")
        server.stdin.flush()

    def request(method, params, wait=300.0):
        if not legacy:
            params = {**params, "_meta": META}
        number = next(counter)
        send({"jsonrpc": "2.0", "id": number, "method": method, "params": params})
        with arrived:
            arrived.wait_for(lambda: number in answers, timeout=wait)
        return number, answers.get(number)

    began = time.monotonic()
    if legacy:
        _, started = request("initialize", {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "mcp.py", "version": "1"}})
        print("initialize:", started["result"]["protocolVersion"], started["result"]["serverInfo"])
        send({"jsonrpc": "2.0", "method": "notifications/initialized"})
    else:
        _, found = request("server/discover", {})
        print("server/discover:", found["result"]["supportedVersions"], found["result"]["_meta"])
    _, listed = request("tools/list", {})
    tools = listed["result"]["tools"]
    acting = [tool["name"] for tool in tools if not tool["annotations"]["readOnlyHint"]]
    print(f"tools/list: {len(tools)} tools, {len(acting)} that act, in {time.monotonic() - began:.2f} s")

    for name, arguments in calls:
        began = time.monotonic()
        _, answer = request("tools/call", {"name": name, "arguments": arguments})
        took = time.monotonic() - began
        if answer is None:
            print(f"{name}: no answer")
        elif "error" in answer:
            print(f"{name}: protocol error {answer['error']}")
        else:
            result = answer["result"]
            blocks = result["content"]
            if result.get("isError"):
                print(f"{name}: tool error after {took:.1f} s: {blocks[0]['text']}")
            elif show:
                print(f"{name}: after {took:.1f} s:", " | ".join(block.get("text", f"<{block['type']}>") for block in blocks))
            else:
                shape = ", ".join(f"{block['type']} of {len(block.get('text') or block.get('data') or '')} characters" for block in blocks)
                print(f"{name}: after {took:.1f} s: {shape}")

    for name, arguments, after in cancels:
        params = {"name": name, "arguments": arguments}
        if not legacy:
            params["_meta"] = META
        number = next(counter)
        send({"jsonrpc": "2.0", "id": number, "method": "tools/call", "params": params})
        time.sleep(after)
        send({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": number, "reason": "the test gave up"}})
        time.sleep(1.0)
        print(f"{name}: cancelled after {after} s, answered anyway: {number in answers}")

    server.stdin.close()
    server.wait(timeout=10)


if __name__ == "__main__":
    main(sys.argv[1:])
