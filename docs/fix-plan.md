# 修复清单（2026-12-06）

来源：[`review-2026-12-06.md`](review-2026-12-06.md)。这里只记状态，细节看那份报告。

顺序按报告：P0 安全/正确性 → P1 数据一致性 → Android 体验 → 文档偏差。

**状态**：待修 / 进行中 / 已修（提交号） / 暂缓（原因）

---

## P0：安全与正确性

| ID | 问题 | 位置 | 状态 |
|---|---|---|---|
| P0-1 | 登录后 WebSocket 永久不重连 | `ChatApp/ui/AppViewModel.kt:252` | 已修（6288872） |
| P0-2 | 退群/被踢者能永久读新消息 | `message_store.rs` 加 `until_ts` | 已修（775ff2c） |
| P0-3 | 私聊可拉第三人/踢人/解散 | `permissions.rs:41,52,77,127` | 已修（4f8b860） |
| P0-4 | 僵尸 ChatViewModel 上报已读，吞掉未读 | `ChatViewModel.onEnter/onLeave` | 已修（bd377a4） |
| P0-5 | 富消息状态读改写丢更新；per_user 状态广播全员 | `interaction/services.rs` | 已修（70a4e03） |
| P0-6 | WS 无界队列（可 OOM） | `connection_registry.rs` | 已修（ec974a4） |
| P0-7 | argon2 同步跑在 async worker，无限流 | `identity/services.rs` + `throttle.rs` | 已修（48eab5b） |

## P1：数据一致性

| ID | 问题 | 状态 |
|---|---|---|
| P1-8 | 私聊退出后永久无法恢复 | 已修（f0237fc） |
| P1-9 | 建群绕过 agent 归属 / 已删账号可进群 | 已修（f0237fc） |
| P1-10 | 建群非原子（留半成品群） | 已修（51959e8） |
| P1-11 | 群主永远退不了群 | 已修（f0237fc） |
| P1-12 | 改群名把 dissolved_at 写回（群复活） | 已修（8970ffc） |
| P1-13 | 改角色/转让不发事件、非原子 | 已修（8970ffc） |
| P1-14 | 建私聊不发事件 | 已修（f0237fc） |
| P1-15 | seq 先提交后落库；唯一冲突报错误码 | 已修（f0a74b6） |
| P1-16 | storage 错误一律 400 + 泄露 SQLite 文本 | 已修（8fc16c6） |
| P1-17 | 未读数不减隐藏线 | 已修（56301a7） |
| P1-18 | 已退出成员仍能删记录/标已读 | 已修（56301a7） |
| P1-19 | before_seq 与 after_seq 同传时忽略后者 | 已修（a584320） |
| P1-20 | 富消息 payload 无大小上限 | 已修（a54abd9） |
| P1-21 | rich/prepare 不鉴权 + 全局 51MB body | 已修（398b03d） |
| P1-22 | reset-token 未认证可枚举 + 爆破 | 已修（8581fe7） |
| P1-23 | agent token 永不过期、scope 不校验、可无限繁殖 | 部分修复（e6df302）：scope 两个能力位生效、禁止 agent 派生；**agent token 不过期暂缓**——agent 没有登录能力，过期即永久失联，只能靠 owner 重置 |

## Android 体验

| ID | 问题 | 状态 |
|---|---|---|
| A-24 | 乐观消息与 WS 回推重复 | 已修（cc864ea） |
| A-25 | HTTP 失败但消息已发出 → 重发产生重复 | 已修（cc864ea） |
| A-26 | 心跳只发不验（半开连接） | 已修（cc864ea） |
| A-27 | 重连后不补拉历史 | 已修（cc864ea） |
| A-28 | 列表刷新无并发保护 | 已修（e9aec35） |
| A-29 | 旋转屏幕丢当前页 | 已修（8a78a31） |
| A-30 | 发送期间禁用输入框 | 已修（e9aec35） |
| A-31 | 来消息强制滚到底 | 已修（e9aec35） |
| A-32 | 群详情 VM 残留 left/dissolved | 已修（3bbd4d0） |
| A-33 | 设置页切 key 竞态 | 已修（3bbd4d0） |
| A-34 | 删除记录后旧消息复活 | 已修（93a26ac） |
| A-35 | 选图 OOM 静默失败 | 已修（93a26ac） |
| A-36 | 分页未实现 | 已修（93a26ac） |
| A-37 | WS 收到非 auth 错误后自标离线不重连 | 已修（cc864ea） |

## 文档偏差

| ID | 问题 | 状态 |
|---|---|---|
| D1-D5 | CLI 命令与参数错误（login/msg send/watch/agents/--members） | 已修（d4eab21、bf5ecc4、919f072） |
| D6-D10 | 事件与数据模型字段（user_id / kind / rich / data / image_inline / invalid_handle / X-Admin-Token） | 已修（d4eab21、5a8bb8b、890a8f7、c2eb477） |
| D11-D12 | chat-store-memory 不存在（README + layers.md + Cargo.toml 悬空依赖） | 已修（919f072） |
| D13 | README 的 Android 工程路径 | 已修（919f072） |
| D14 | 打包脚本位置 | 已修（919f072） |
| D15-D17 | 数字过期（行数/测试数/Kotlin 行数/roadmap/health 版本） | 已修（919f072、e071758） |
| D18-D23 | 缺删除接口、dissolved 字段、renamed 事件、10 个端点、错误码表、部署变量 | 已修（5a8bb8b、d4eab21、bf5ecc4、e071758） |

**核对方式**：`docs/api.md` 与 `routes/*.rs` 里的 35 条路由逐条比对（参数名
归一化后），全部覆盖；错误码表与 `codes.rs` 对齐；README 的行数/测试数由
`stats` 脚本重新统计生成，不再手写。
