# API メモ（実機で確認した範囲）

ロイロノートの Web アプリが使っている REST API を、実際の通信から確認した内容です。
非公式・自己責任で利用してください。仕様は予告なく変わります。

## 認証

```
1. Chromium を専用プロファイルで起動（このツールは CDP で操作）
2. アプリが n.loilo.tv へ送るリクエストから auth_token を取得
3. auth_token をクエリに付けて REST API を叩く
```

- `auth_token` は localStorage / sessionStorage / IndexedDB には保存されない（メモリのみ）。
  そのため、ブラウザのリクエストを観測する必要がある。
- 有効期間は約 24 時間。`loilonote refresh` で取り直せる。
- ログインは Google / ロイロ（学校ID + ユーザーID + パスワード）/ Microsoft の 3 方式。
  自動入力は実装しない（規約・2 段階認証のため）。
- `POST /api/apps/authenticate` は `app_id` と `auth_token` の両方が必要。

## エンドポイント

ベース URL: `https://n.loilo.tv`

| メソッド | パス | 用途 |
|---|---|---|
| GET | `/api/courses/v3` | 授業一覧（グループごと） |
| GET | `/api/notes/v2?course_id={id}&order_by=update_time_desc` | ノート一覧 |
| GET | `/api/notes/{id}` | `.lnnote` のダウンロード（302 → 署名付き URL） |
| POST | `/api/notes/upload` | 新規作成 / 上書き（multipart） |
| POST | `/api/notes/{id}/rename` | 名前変更 |
| DELETE | `/api/notes/{id}` | 削除 |
| POST | `/api/apps/authenticate` | ユーザー情報（`app_id` + `auth_token`） |
| GET | `/api/courses/{id}/submissions/v2?limit=100` | 提出物の一覧 |
| GET | `/api/courses/{id}` | 授業の詳細（`document_groups`） |
| GET | `/api/document_groups/{gid}/contents` | 資料箱のフォルダ内容 |
| GET | `/api/documents/{id}` | 資料のダウンロード（`.lnfragment` など） |
| GET | `/api/assets/{remote_id}` | カード内ファイル（PDF・画像）のダウンロード（302 → 署名付き URL） |
| GET | `/api/courses/{id}/timeline_entries?count=100` | タイムライン |
| POST | `/api/courses/{c}/submissions/{n}/v2` | 提出 |
| POST | `/api/generic_files?extension=.png` | サムネイル画像のアップロード |

### 授業一覧の形

```json
[{ "user_group_name": "○年A組", "courses": [{ "course_id": 12345678, "name": "国語" }] }]
```

### ノート = ZIP

| 形式 | ZIP の中身 | 用途 |
|---|---|---|
| `.lnnote` | `version` / `header` / `body` | ノート全体 |
| `.lnfragment` | `body` のみ | 提出物・共有物・資料 |

`body` の形:

```json
{
  "format": "note",
  "version": "3.15.0.0",
  "features": ["sheet", "hangingPunctuation"],
  "data": {
    "metadata": {},
    "frames": [],
    "connections": [],
    "fold_states": [],
    "group_states": [],
    "tree_states": [],
    "pinned_items": [],
    "favorite_items": []
  }
}
```

カードは `data.frames` のフラットな配列。親子関係は `data.tree_states` に
`{ "id": "<frame id>", "children": [...] }` として持つ。

本文の取り出し:

```
gadgets.title.text       title カード
gadgets.text.text        text カード
content.asset.remote_id  pdf / picture などの実体
```

カードの種類（`frame.type`）: `title` `pdf` `quiz` `picture` `video` `audio`
`web` `map` `attendance` など。

### アップロード（新規）

`multipart/form-data`:

| フィールド | 内容 |
|---|---|
| `name` | ノート名 |
| `course_id` | 授業 ID（`self-study` のときは省略） |
| `version` | `"3"` |
| `data` | `.lnnote` のバイト列（filename `note.lnnote`） |

### アップロード（上書き）

`id` と `course_id` を付け、`version` は**既存 +1** にする。同じ値だと `version_error` (400)。

## 提出物

```
GET /api/courses/{id}/submissions/v2?limit=100
→ { "submissions": [ { submission_number, message, expiry, submitted, open_at } ] }
```

## 資料箱

```
GET /api/courses/{id}
→ course.document_groups = {
    common_group_id, common_group_has_contents,
    class_group_ids: [{ id, name }]
  }

GET /api/document_groups/{gid}/contents
→ { name, documents: [{ id, name, extension, timestamp }], subfolders: [{ id, name }] }

GET /api/documents/{id}   （ZIP。.lnfragment など）
```

## タイムライン

```
GET /api/courses/{id}/timeline_entries?count=100
→ { entries: [ { id, timestamp, type, <type>: {...} } ] }
```

`type` は `share` / `assignment` / `submission` など。ペイロードは
`author.display_name`、`message` / `submission_message`、`submission_number`、
`document.{id,extension,page_count}` を持つ。

## .lnfragment（提出・資料）

ZIP は `body` のみ。`body` は `entire_body` に通常の body を持ち、
外側にも同じ内容を展開する:

```json
{
  "entire_body": { "format": "note", "version": "...", "features": [], "data": {} },
  "frames": [], "connections": [], "group_states": [], "fold_states": [],
  "tree_states": [], "favorite_items": [], "pinned_items": []
}
```

## 提出の必須条件（実機で判明）

```
data                  : .lnfragment のバイト列
thumbnails            : [{index, small:<ファイルID>, medium:<ファイルID>}]  ← 空配列は 400
annotation_thumbnails : []
```

サムネイルは `POST /api/generic_files?extension=.png` に PNG を送り、返った `id` を使う。

## カード（frame）の構造（実機で確認）

```json
{
  "id": "DF27E5B6-...",
  "type": "pdf",
  "content": {
    "backcolor": "#00FFFFFF",
    "size": { "width": 1024, "height": 768 },
    "asset": { "remote_id": "25054285-...", "extension": ".pdf", "description": "故郷（本文）" },
    "page_index": 0, "page_size": { "width": 841.92, "height": 595.32 }
  },
  "metadata": { "author": { "id": 20584980, "name": "..." }, "position": { "left": 0, "top": 0 } },
  "gadgets": {
    "title": { "text": "...", "font_size": 30, "enable_hanging_punctuation": true },
    "bgm": { "play": "continue" },
    "drawn": { "asset": { "remote_id": "...", "extension": ".lnstroke" } }
  }
}
```

| `type` | `content` の主なキー | 表示に使うもの |
|---|---|---|
| `title` | `backcolor`, `size` | `gadgets.title.text` |
| `pdf` | `asset`, `page_index`, `page_size` | `asset.description` / ページ番号 |
| `web` | `uri`, `asset` | `uri` |
| `quiz` | `title`, `question_count`, `preset`, `quiz_id` | タイトル・問題数 |
| 画像など | `asset` | `asset.description` / `extension` |

PDF は 1 ページ = 1 カードで、同じ `asset.remote_id` を共有する。
`GET /api/assets/{remote_id}` は PDF 全体を返す（ページ単位ではない）。

## 罠

| 罠 | 内容 |
|---|---|
| `features` 必須 | `.lnnote` に `["sheet","hangingPunctuation"]` が無いとアプリで開けない |
| 上書きは version +1 | 同値だと 400 |
| `.lnnote` ≠ `.lnfragment` | ZIP 構成も body 構成も違う |
| 配列と辞書 | `fold_states` / `group_states` / `tree_states` は配列 |
| `tree_states` はカードごと | `{id, children: []}` が無いと地図が壊れる |
| `auth_token` はメモリのみ | ブラウザのリクエスト観測が必要 |
| 学校アカウント | 管理者の制限で API 自体が使えない場合がある |
