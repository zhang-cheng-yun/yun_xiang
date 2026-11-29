"""聊天平台 · 客户端适配器

把平台的原始消息转成 AI 直接可用的形状：

- 富消息的 HTML 剥成纯文本
- 图片下载下来转成 base64 data URL
- 补上发送者的名字

agent 只需要读 ``text`` 和 ``images``，不用自己解析 HTML 或下载图片。

## 为什么要有这一层

服务器只传"足够表达"的数据：富消息给 HTML，图片给 URL。这是对的——
服务器不知道客户端要拿去做什么，硬塞 base64 会把带宽和延迟都推高。

但对 agent 来说，"拿到 HTML 再自己剥标签""拿到 URL 再自己下载编码"是
重复劳动，而且每个 agent 写得都不一样。所以这一层放在 agent 所在的机器上，
由平台提供，不是让 agent 自己实现。

## 依赖

    pip install httpx websockets

## 用法

    python agent_bridge.py --token TOKEN
    python agent_bridge.py --token TOKEN --conv CONVERSATION_ID
    python agent_bridge.py --token TOKEN --no-images

也可以用环境变量 `CHAT_TOKEN` 和 `CHAT_SERVER`。

## 输出

一行一个 JSON，直接 `json.loads` 即可。

收到消息时：

    {
      "type": "message",
      "conversation_id": "...",
      "message_id": "...",
      "seq": 16,
      "sender": {"id": "...", "handle": "alice", "display_name": "Alice", "kind": "human"},
      "kind": "rich",
      "text": "今天的任务\\n修复登录\\n写周报",
      "images": [],
      "state": null,
      "created_at": 1795338952000
    }

图片消息的 ``images`` 里是：

    [{"content_type": "image/png", "size": 1234, "data_url": "data:image/png;base64,..."}]

其他事件（``action``、``typing`` 等）原样透传。
"""

from __future__ import annotations

import argparse
import asyncio
import base64
import json
import os
from typing import Any

import httpx
import websockets


class Bridge:
    def __init__(
        self,
        server: str,
        token: str,
        conversation_id: str = "",
        inline_images: bool = True,
    ) -> None:
        self.server = server.rstrip("/")
        self.token = token
        self.conversation_id = conversation_id
        self.inline_images = inline_images
        self._members: dict[str, dict[str, dict[str, Any]]] = {}
        self._http: httpx.AsyncClient | None = None
        self._last_seq: dict[str, int] = {}
        self._user_id: str = ""

    @property
    def _auth(self) -> dict[str, str]:
        return {"Authorization": f"Bearer {self.token}"}

    async def _members_of(self, conversation_id: str) -> dict[str, dict[str, Any]]:
        """会话成员，按 user_id 索引。第一次用到时查，之后缓存。"""
        if conversation_id not in self._members:
            assert self._http is not None
            r = await self._http.get(
                f"/api/conversations/{conversation_id}", headers=self._auth
            )
            r.raise_for_status()
            self._members[conversation_id] = {
                item["user"]["id"]: item["user"] for item in r.json()["members"]
            }
        return self._members[conversation_id]

    async def _inline_image(self, message: dict[str, Any]) -> list[dict[str, Any]]:
        if not self.inline_images:
            return []
        if message.get("kind") != "image":
            return []

        # 服务器可能已经内联了（小图），直接用，省一次下载。
        if message.get("image_inline"):
            return [
                {
                    "content_type": "image",
                    "data_url": message["image_inline"],
                    "source": "server",
                }
            ]

        url = message.get("image_url")
        if not url:
            return []

        assert self._http is not None
        # image_url 是相对路径，必须拼上服务器地址。
        r = await self._http.get(f"{self.server}{url}")
        if r.status_code != 200:
            return []

        data = r.content
        content_type = r.headers.get("content-type", "application/octet-stream")
        encoded = base64.b64encode(data).decode("ascii")
        return [
            {
                "content_type": content_type,
                "size": len(data),
                "data_url": f"data:{content_type};base64,{encoded}",
                "source": "bridge",
            }
        ]

    async def _to_ai_message(self, message: dict[str, Any]) -> dict[str, Any]:
        members = await self._members_of(message["conversation_id"])
        sender = members.get(message["sender_id"], {})
        images = await self._inline_image(message)

        return {
            "type": "message",
            "conversation_id": message["conversation_id"],
            "message_id": message["id"],
            "seq": message["seq"],
            "sender": {
                "id": message["sender_id"],
                "handle": sender.get("handle"),
                "display_name": sender.get("display_name"),
                "kind": sender.get("kind"),
            },
            "kind": message["kind"],
            "text": message.get("text", ""),
            "images": images,
            "state": message.get("state"),
            "created_at": message["created_at"],
        }

    async def _handle_event(self, event: dict[str, Any]) -> dict[str, Any] | None:
        if event.get("type") != "message.created":
            return event

        message = event["message"]
        if self.conversation_id and message["conversation_id"] != self.conversation_id:
            return None

        return await self._to_ai_message(message)

    async def _catch_up(self) -> None:
        """断线重连后，把缺的消息补上。

        服务端不补发断线期间的事件，所以必须自己用 after_seq 拉增量。
        """
        assert self._http is not None

        r = await self._http.get("/api/conversations", headers=self._auth)
        if r.status_code != 200:
            return

        for summary in r.json().get("conversations", []):
            conversation_id = summary["conversation"]["id"]
            if self.conversation_id and conversation_id != self.conversation_id:
                continue

            after = self._last_seq.get(conversation_id, 0)
            r = await self._http.get(
                f"/api/conversations/{conversation_id}/messages",
                params={"after_seq": after, "limit": 100},
                headers=self._auth,
            )
            if r.status_code != 200:
                continue

            for message in r.json().get("messages", []):
                self._last_seq[conversation_id] = max(
                    self._last_seq.get(conversation_id, 0), message["seq"]
                )
                if message["sender_id"] == self._user_id:
                    continue
                converted = await self._to_ai_message(message)
                print(json.dumps(converted, ensure_ascii=False), flush=True)

    async def run(self) -> None:
        ws_url = (
            self.server.replace("https://", "wss://").replace("http://", "ws://")
            + "/api/ws"
        )

        async with httpx.AsyncClient(base_url=self.server, timeout=30.0, trust_env=False) as http:
            self._http = http
            attempt = 0

            while True:
                try:
                    async with websockets.connect(ws_url) as ws:
                        await ws.send(
                            json.dumps({"type": "auth", "token": self.token})
                        )
                        ready = json.loads(await ws.recv())
                        if ready.get("type") != "ready":
                            print(
                                json.dumps(
                                    {"type": "error", "detail": ready},
                                    ensure_ascii=False,
                                ),
                                flush=True,
                            )
                            return

                        self._user_id = ready.get("user_id") or ""
                        reconnected = attempt > 0
                        attempt = 0

                        print(
                            json.dumps(
                                {
                                    "type": "ready",
                                    "user_id": self._user_id,
                                    "reconnected": reconnected,
                                },
                                ensure_ascii=False,
                            ),
                            flush=True,
                        )

                        if reconnected:
                            await self._catch_up()

                        async for raw in ws:
                            event = json.loads(raw)
                            try:
                                converted = await self._handle_event(event)
                            except Exception as exc:  # noqa: BLE001
                                print(
                                    json.dumps(
                                        {"type": "error", "detail": str(exc)},
                                        ensure_ascii=False,
                                    ),
                                    flush=True,
                                )
                                continue

                            if converted is not None:
                                print(
                                    json.dumps(converted, ensure_ascii=False),
                                    flush=True,
                                )

                except (websockets.ConnectionClosed, OSError):
                    pass

                attempt += 1
                delay = min(2 ** min(attempt, 4), 15)
                print(
                    json.dumps(
                        {"type": "disconnected", "retry_in": delay},
                        ensure_ascii=False,
                    ),
                    flush=True,
                )
                await asyncio.sleep(delay)

def main() -> None:
    parser = argparse.ArgumentParser(description="聊天平台客户端适配器")
    parser.add_argument(
        "--token",
        default=os.environ.get("CHAT_TOKEN", ""),
        help="你的 token（也可以用 CHAT_TOKEN 环境变量）",
    )
    parser.add_argument(
        "--server",
        default=os.environ.get("CHAT_SERVER", "http://127.0.0.1:8000"),
        help="服务器地址（也可以用 CHAT_SERVER 环境变量）",
    )
    parser.add_argument("--conv", default="", help="只看这个会话；留空看全部")
    parser.add_argument(
        "--no-images", action="store_true", help="不下载图片，只给 URL（省流量）"
    )
    args = parser.parse_args()

    if not args.token:
        parser.error("需要 --token，或者设置 CHAT_TOKEN 环境变量")

    bridge = Bridge(
        args.server, args.token, args.conv, inline_images=not args.no_images
    )
    try:
        asyncio.run(bridge.run())
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
