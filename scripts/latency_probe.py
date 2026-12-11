#!/usr/bin/env python3
"""测「发消息 → 收到回复」的延迟，并把平台侧和 agent 侧拆开。

背景
----
用户感觉「AI 回复变慢」时，可能慢在三个地方：

1. 平台收消息（HTTP POST 处理 + 落库）
2. 平台推消息（WS 推给 agent 和你的手机）
3. agent 自己（收到消息 → 想 → 发回复）

这个脚本只能测 1 和 2，以及「端到端」（从你的消息到 agent 的回复）的差值；
3 用减法算出来：端到端 − 平台 = agent。

两种用法
--------
A. 只读历史（不打扰任何会话，推荐先用这个看趋势）：

    python latency_probe.py history --server http://127.0.0.1:8001 \
        --conversation 01M8... --token <人类账号的 token>

   或者直接读服务器上的库（要在树莓派上跑）：

    python latency_probe.py history --db ~/chat/data/chat.db \
        --conversation 01M8... --human @zcy --agent @shuji

B. 实时发消息测平台（会往会话里发测试消息，别对着正式会话用）：

    python latency_probe.py live --server http://127.0.0.1:8001 \
        --conversation 01M8... --token <人类 token> \
        --agent-token <agent token> --chat-exe ./chat

输出会直接告诉你：平台多少毫秒、agent 多少秒、瓶颈在哪边。
"""

from __future__ import annotations

import argparse
import json
import sqlite3
import statistics
import subprocess
import sys
import threading
import time
import urllib.request
from datetime import datetime, timedelta, timezone

CST = timezone(timedelta(hours=8))


# ---------------------------------------------------------------------------
# HTTP
# ---------------------------------------------------------------------------
def http_get(server: str, path: str, token: str) -> dict:
    req = urllib.request.Request(server + path)
    req.add_header("authorization", "Bearer " + token)
    with urllib.request.urlopen(req, timeout=15) as r:
        return json.loads(r.read())


def http_post(server: str, path: str, body: dict | None, token: str) -> tuple[dict, float]:
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(server + path, data=data, method="POST")
    req.add_header("content-type", "application/json")
    req.add_header("authorization", "Bearer " + token)
    t0 = time.time()
    with urllib.request.urlopen(req, timeout=15) as r:
        out = json.loads(r.read())
    return out, (time.time() - t0) * 1000


# ---------------------------------------------------------------------------
# 历史模式：从消息记录里算「人类发言 → agent 回复」的间隔
# ---------------------------------------------------------------------------
def messages_from_api(server: str, conversation: str, token: str, limit: int) -> list[dict]:
    data = http_get(
        server, f"/api/conversations/{conversation}/messages?limit={limit}", token
    )
    return data.get("messages", [])


def messages_from_db(db: str, conversation: str, limit: int) -> list[dict]:
    con = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
    con.row_factory = sqlite3.Row
    rows = con.execute(
        "select id, seq, kind, sender_id, created_at from messages "
        "where conversation_id=? order by seq desc limit ?",
        (conversation, limit),
    ).fetchall()
    con.close()
    return [dict(r) for r in reversed(rows)]


def reply_pairs(msgs: list[dict], human_ids: set[str]) -> list[tuple[dict, dict, float]]:
    pairs = []
    for i, m in enumerate(msgs):
        if m.get("sender_id") not in human_ids:
            continue
        for nxt in msgs[i + 1 :]:
            if nxt.get("sender_id") not in human_ids:
                pairs.append((m, nxt, nxt["created_at"] - m["created_at"]))
                break
    return pairs


def cmd_history(args) -> int:
    if args.db:
        msgs = messages_from_db(args.db, args.conversation, args.limit)
        if not msgs:
            print("这个会话在库里没有消息")
            return 1
        # 用 handle 找用户 ID
        con = sqlite3.connect(f"file:{args.db}?mode=ro", uri=True)
        human_ids = set()
        for h in args.human or []:
            row = con.execute(
                "select id from users where handle=?", (h.lstrip("@"),)
            ).fetchone()
            if row:
                human_ids.add(row[0])
        agency_ids = set()
        for h in args.agent or []:
            row = con.execute(
                "select id from users where handle=?", (h.lstrip("@"),)
            ).fetchone()
            if row:
                agency_ids.add(row[0])
        con.close()
        if human_ids:
            msgs = [m for m in msgs if m["sender_id"] in human_ids or not agency_ids or m["sender_id"] in agency_ids]
    else:
        msgs = messages_from_api(args.server, args.conversation, args.token, args.limit)
        human_ids = set()
        for m in msgs:
            if m.get("sender_id") and m.get("sender_id") != args.agent_id:
                human_ids.add(m["sender_id"])
        # API 模式：把「不是 agent」的都当人类
        if args.agent_id:
            human_ids.discard(args.agent_id)

    pairs = reply_pairs(msgs, human_ids)
    if not pairs:
        print("没有找到「人类发言 → 另一方回复」的配对")
        return 1

    print(f"最近 {len(msgs)} 条消息，配对了 {len(pairs)} 组：\n")
    print(f"{'时间':<18}{'回复耗时':>10}")
    print("-" * 30)
    for m, nxt, delta in pairs[-15:]:
        t = datetime.fromtimestamp(m["created_at"] / 1000, CST).strftime("%m-%d %H:%M:%S")
        print(f"{t:<18}{delta / 1000:>8.1f}s")

    gaps = [d / 1000 for _, _, d in pairs]
    half = len(gaps) // 2
    print(
        f"\n平均 {statistics.mean(gaps):.1f}s  中位 {statistics.median(gaps):.1f}s  "
        f"最大 {max(gaps):.1f}s"
    )
    if half >= 2:
        print(
            f"前半段平均 {statistics.mean(gaps[:half]):.1f}s  "
            f"后半段平均 {statistics.mean(gaps[half:]):.1f}s（看趋势）"
        )
    print("\n注意：这个数字是「端到端」（包含平台 + agent 思考）。")
    print("要拆开，配合 live 模式测出的平台毫秒数做减法。")
    return 0


# ---------------------------------------------------------------------------
# 实时模式：测平台自身（POST + WS 推送），用 chat bridge 当 agent 侧的耳朵
# ---------------------------------------------------------------------------
def cmd_live(args) -> int:
    if not args.chat_exe:
        print("live 模式需要 --chat-exe（chat 命令行工具的路径）")
        return 1

    proc = subprocess.Popen(
        [
            args.chat_exe, "bridge", "--server", args.server,
            "--conv", args.conversation, "--token", args.agent_token, "--json",
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
        encoding="utf-8",
        errors="replace",
        bufsize=1,
    )
    ready = threading.Event()
    arrivals: list[tuple[float, dict]] = []
    lock = threading.Lock()

    def reader():
        for line in proc.stdout:
            line = line.strip()
            if not line:
                continue
            try:
                obj = json.loads(line)
            except Exception:
                continue
            with lock:
                arrivals.append((time.time(), obj))
            if obj.get("type") == "ready":
                ready.set()

    threading.Thread(target=reader, daemon=True).start()
    if not ready.wait(15):
        proc.kill()
        print("agent 桥接 15 秒内没有 ready（token 或地址不对？）")
        return 1
    print("agent 侧桥接已连接\n")

    post_ms, push_ms = [], []
    print(f"{'#':<3}{'POST':>10}{'WS 推送':>12}")
    print("-" * 26)
    for i in range(1, args.count + 1):
        marker = f"延迟测试 {i} {int(time.time())}"
        before = len(arrivals)
        resp, post = http_post(
            args.server,
            f"/api/conversations/{args.conversation}/messages",
            {"kind": "text", "text": marker},
            args.token,
        )
        msg_id = resp["message"]["id"]
        t_end = time.time()
        deadline = time.time() + 10
        pushed = None
        while time.time() < deadline:
            with lock:
                for t, obj in arrivals[before:]:
                    if obj.get("type") == "message" and obj.get("message_id") == msg_id:
                        pushed = t
                        break
            if pushed:
                break
            time.sleep(0.005)
        if pushed is None:
            print(f"{i:<3}{post:>8.0f}ms{'超时':>10}")
        else:
            push = (pushed - t_end) * 1000
            post_ms.append(post)
            push_ms.append(push)
            print(f"{i:<3}{post:>8.0f}ms{push:>10.0f}ms")
        time.sleep(0.3)

    proc.kill()

    def show(xs, label):
        if not xs:
            print(f"{label}: 无数据")
            return
        xs = sorted(xs)
        print(
            f"{label}: 平均 {sum(xs)/len(xs):.0f}ms  中位 {xs[len(xs)//2]:.0f}ms  "
            f"最大 {xs[-1]:.0f}ms"
        )

    print()
    show(post_ms, "平台收消息（POST 处理）")
    show(push_ms, "平台推送（WS 到 agent）")
    print("\n判读：这两个都在几十毫秒内 → 平台没问题，慢在 agent 或客户端渲染。")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="消息延迟探测（平台 vs agent）")
    sub = ap.add_subparsers(dest="cmd", required=True)

    h = sub.add_parser("history", help="从历史消息算端到端回复间隔")
    h.add_argument("--server", default="http://127.0.0.1:8001")
    h.add_argument("--conversation", required=True)
    h.add_argument("--token", default="")
    h.add_argument("--db", default="")
    h.add_argument("--human", nargs="*", help="db 模式下的用户名（可多个）")
    h.add_argument("--agent", nargs="*", help="db 模式下的 agent 用户名")
    h.add_argument("--agent-id", default="", help="API 模式下的 agent 用户 ID")
    h.add_argument("--limit", type=int, default=60)

    l = sub.add_parser("live", help="实时测平台延迟（会发测试消息）")
    l.add_argument("--server", default="http://127.0.0.1:8001")
    l.add_argument("--conversation", required=True)
    l.add_argument("--token", required=True)
    l.add_argument("--agent-token", required=True)
    l.add_argument("--chat-exe", default="")
    l.add_argument("--count", type=int, default=5)

    args = ap.parse_args()
    return cmd_history(args) if args.cmd == "history" else cmd_live(args)


if __name__ == "__main__":
    sys.exit(main())
