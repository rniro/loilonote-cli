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
