# TIANSHU 情蒐引擎（天樞情蒐系統）

> 對應 TIANSHU 主系統模組 07「輿情與危機雷達」的 **S1 抓取**：把多來源的公開資訊廣面蒐集、正規化、去重，寫成 `source_docs` 格式的 JSONL。
> 主系統（Rust monorepo，private）負責 S2–S7（去重合併／情緒議題實體／事件聚類／風險分級／三問證據／事後驗證）與面板。

## 原則

- **廣面情蒐**：來源全量抓取、**不按主題篩選**；主題性只屬於 YT 新知彙整（TIANSHU 模組 04／05／06）。
- 只收公開的 RSS／Atom／JSON API／公開頁；不繞過驗證、不破解反爬。
- 5xx／429 退避重試（1s、2s、4s）；404 不重試；單一來源失敗不影響其他來源。
- YouTube RSS 對密集請求敏感（實測 80ms 間隔會被 503），固定至少 600ms 間隔。

## 來源

`sources.json` 內建 **189 個來源**（2026-12-23 全部實測 HTTP 200；`gns_reddit` 於 12/23 晚間補）：

| 類型 | 數量 | 說明 |
|---|---|---|
| `rss` | 78 | 台灣財經／綜合／科技媒體、部落格、國際英文媒體（CNBC、FT、WSJ、Bloomberg、BBC、Guardian、Nikkei Asia、SCMP…）、中港（雪球、新浪財經、鈦媒體） |
| `google_news` | 53 | 分類 RSS（台／英／日／星／港／中）、站台補漏 `site:` 28 家（工商時報、中時、數位時代、Mobile01、Dcard、Threads、X、Reddit…）、關鍵字補漏 10 組 |
| `ptt_atom` | 31 | PTT 各板 Atom（Stock、Tech_Job、Gossiping、Finance、Salary、creditcard、home-sale、Option…） |
| `youtube_rss` | 24 | 新聞頻道 14、財經／科技評論 10（07 自己的清單，不與 04 的學習頻道共用資料） |
| `api` | 3 | 鉅亨網 API（台股／頭條／美股） |

新增來源：在 `sources.json` 的 `sources` 陣列加一筆即可（`id`、`name`、`type`、`url`／`query`／`channel_id`／`board`、`weight`、`lang`、`enabled`）。

## 排程（GitHub Actions）

- `.github/workflows/collect.yml`：每小時 **17 分**（UTC，等於台灣時間每小時 :17）自動執行；也可在 Actions 頁面手動 `Run workflow`（可填 `only` 只抓指定來源）。
- 抓完把 `data/YYYY-MM-DD.jsonl` 與 `runs.jsonl` 自動 commit、push 到 **`data` 分支**（不污染 `main`）。
- 執行結果摘要會寫進該次 Actions 的 Step Summary。

## 輸出格式

`data/YYYY-MM-DD.jsonl` 每行一則文件（對應主系統 `source_docs`）：

```json
{"id":"src_82aecb83e68269d6","source":"news_rss","source_name":"cnyes","url":"https://news.cnyes.com/news/id/6702562","title":"…","summary":"…","content":"…","published_at":"2026-12-23T14:33:14+08:00","fetched_at":"2026-12-23T07:13:27Z","content_hash":"…","idempotency_key":"…","lang":"zh-TW","status":"new"}
```

- `content_hash = sha256(title + "\n" + summary + "\n" + content)`
- `idempotency_key = sha256(source + "\n" + url + "\n" + content_hash)`；`id = "src_" + 前 16 碼`
- 去重：執行時讀最近 7 天（`TIANSHU_ENGINE_MAX_FILES` 可調）的 jsonl 建索引，重複者略過。
- `runs.jsonl` 每行一次執行摘要：`run_at`、`date`、`duration_ms`、`sources`、`ok`、`failed`、`failed_ids`、`fetched`、`inserted`、`skipped`。

## 本機執行

```bash
cargo build --release --locked
./target/release/tianshu-sentiment-engine collect --config sources.json --out out
# 只抓幾個來源測試：
./target/release/tianshu-sentiment-engine collect --config sources.json --out out --only cnyes,ptt_stock --limit 20
# 列出所有來源：
./target/release/tianshu-sentiment-engine list --config sources.json
```

參數：`--limit`（每來源最多收幾則，預設 60）、`--concurrency`（並行數，預設 6）、`--sleep-ms`（每次抓取後間隔，預設 150；YouTube 自動至少 600）。

## 實測（2026-12-23）

- 189 個來源一輪：**約 33 秒**（並行 6）、解析 **7,960 則**、首輪新增 **5,698 則**（188 個時實測）。
- 單一 RSS 平均約 17.7 KB（未壓縮傳輸）／約 35 條。
- 首輪 181 來源成功、7 個 YouTube 頻道瞬時 503（重試後仍失敗；下輪會補上）。

## 目錄

```
src/main.rs       CLI 與排程（collect／list）
src/config.rs     sources.json 與 URL 解析
src/feed.rs       RSS／Atom／RDF 解析（自寫 tokenizer）
src/collect.rs    HTTP 抓取、重試、鉅亨 API、Doc 產生
src/store.rs      data/*.jsonl 去重與附加、runs.jsonl
src/util.rs       時間日期工具
sources.json      來源清單（189）
.github/workflows/collect.yml
```

## 授權

MIT
