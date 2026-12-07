# 自建音源 / Self-hosted sources

账号页可分别保存一个 OpenSubsonic/Navidrome 服务器与一个 HTTP 服务器。
地址、用户名、密码/鉴权头只保存在现有 AES-256-GCM vault；保存不联网。
点击“检查连接”才发请求，“搜索并导入”按返回顺序导入最多 50 首为歌单，
再次导入同一服务器/查询会刷新该歌单，保留喜欢、屏蔽和历史。
空结果/无效结果不写库。自动懒匹配也可搜索已配置的服务器。
本地文件优先，其次 OpenSubsonic、HTTP，再到在线源；原有错误计数、排除重试、
load ID 与暂停意图仍适用。取消/停止会隔离迟到加载；网络调用最长 30 秒。

The Accounts page connects one OpenSubsonic/Navidrome server and one HTTP server.
Configuration stays in the encrypted vault, with no plaintext read endpoint. Saving
is offline. Connection checks and search imports are explicit. Search imports at
most 50 ordered tracks into a persistent playlist, preserving user preferences and
history on repeat imports. Empty or invalid results leave the library unchanged.
Configured sources also participate in conservative lazy matching. Unknown durations
and version mismatches do not automatically bind. Local files take priority, followed
by OpenSubsonic, HTTP and the existing online providers.

OpenSubsonic 使用 Subsonic 1.16.1 的 `ping` / `search3` / `getSong` / `stream`
JSON 契约，每个请求生成新 salt 与 `MD5(password + salt)` token；密码不放 URL。
`format=raw` 请求原始音频，不主动请求有损转码。兼容省略空 song 数组，
HTTP 200 内 `status=failed` 同样失败；只显示错误码，不回显服务器自由文本。
服务器需支持标准 token 登录；API-key-only 登录、目录浏览/整库同步不在本轮范围。

OpenSubsonic implements salted Subsonic 1.16.1 token authentication, searches,
song validation and raw audio requests. Each request uses a fresh random salt.
It handles omitted empty arrays and HTTP-200 API errors. Only music entries are
accepted. No opensubsonic crate or GPL reference-player implementation is copied.

## HTTP JSON 契约 / Contract

服务器基础地址可含部署子路径，例如 `https://music.example/me/`。
仅允许 HTTPS；用户明确勾选后该服务器可用 HTTP。可选 `Authorization` 或 `X-*`
鉴权头会用于此服务器的 API 与音频请求，禁止 Cookie/Host 等特殊头。
API 与音频均不跟随重定向；resolve 返回的音频必须与配置地址**同源**（协议、主机、端口一致）。

The base URL may include a deployment subpath. HTTPS is required unless the user
explicitly permits HTTP for that server. An optional Authorization or X-* header
is sent only to the configured origin. Redirects are disabled for all source
requests. Cross-origin CDN streams are deliberately unsupported in this contract;
serve/proxy the audio through the configured origin.

`GET /search?q=...&isrc=...&limit=50` (`isrc` is populated for an ISRC-shaped query):

```json
{"tracks":[{"id":"opaque-stable-id","title":"Original song","artist":"Artist","album":"Album","durationMs":180000,"isrc":"USAAA2600001"}]}
```

`album`, `isrc`, `durationMs` may be omitted. Empty results use `{"tracks":[]}`.
An unknown duration can be imported but cannot pass automatic matching.

`GET /resolve?id=opaque-stable-id&quality=lossless`:

```json
{"id":"opaque-stable-id","url":"https://music.example/me/audio/opaque-stable-id?signature=ephemeral"}
```

`id` must match the request. Audio must be a format supported by the native
Symphonia/Opus decoder. JSON responses are capped at 2 MiB; audio at 512 MiB,
then the existing decoded-PCM limit applies. This is bounded full-track loading,
not progressive streaming. Error documents, oversized and truncated bodies fail
without displaying credential-bearing server messages or transport URLs.

曲库只存 `melo-subsonic://<服务器指纹>/<base64url曲目ID>` 或 `melo-http://…`，
不会持久化真实 endpoint、密码、token 或临时音频 URL。前端也仅拿到该身份；
加载 worker 才读取配置/解析/下载。更换服务器地址后旧绑定拒绝使用新服务器，
改密码可保留绑定。移除配置保留元数据；备份不含配置，恢复后需重新连接原地址。

SQLite and IPC store only opaque server-hash/track-ID references. The loading
worker alone reads credentials and resolves authenticated audio. A changed server
URL cannot play an old binding from a different server. Password changes preserve
bindings. JSON v1/schema 4 and CSV/M3U8 preserve those references without a schema
migration; imported metadata requires reconnecting the matching server locally.
Generic players cannot play Melo's opaque M3U8 references without a Melo adapter.

Tests use original synthetic music/loopback protocol fixtures, not a live server,
real credentials or physical listening acceptance. Owner verification remains open.
