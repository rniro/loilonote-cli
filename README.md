# loilonote

[![npm](https://img.shields.io/npm/v/loilonote-cli.svg)](https://www.npmjs.com/package/loilonote-cli)

ロイロノートの授業・ノート・カードをターミナルから読み書きする非公式 CLI（Rust）。

> 非公式です。ロイロノートおよび LoiLo 社とは一切関係ありません。
> 利用は自己責任で、所属組織の規約・ポリシーに従ってください。

[English](README.en.md)

## できること

| コマンド | 内容 |
|---|---|
| `loilonote login` | ブラウザを開いてログイン（Google / ロイロID / Microsoft） |
| `loilonote courses` | 授業一覧 |
| `loilonote notes <courseId> [--days N] [--limit N]` | ノート一覧（直近 N 日に絞れる） |
| `loilonote read <noteId> [--limit N] [--range A-B]` | カードの本文を表示 |
| `loilonote search <keyword>` | ノート名を検索 |
| `loilonote whoami` | 自分の情報 |
| `loilonote unsubmitted` | 全授業の未提出（期限切れも表示） |
| `loilonote assignments <courseId>` | 提出物の一覧（提出済み/未提出） |
| `loilonote materials <courseId>` | 資料箱をツリー表示（再帰） |
| `loilonote timeline <courseId> [count]` | タイムライン |
| `loilonote doc <documentId>` | 資料（`.lnfragment`）を読む |
| `loilonote body <noteId>` | ノートの `body` を JSON で表示 |
| `loilonote inspect <noteId>` | 構造の要約（型・gadget・tree_states） |
| `loilonote dump <noteId> [--out file]` | `.lnnote` を保存 |
| `loilonote open <file>` | ローカルの `.lnnote` / `.lnfragment` を表示 |
| `loilonote find <noteId> <keyword>` | カード本文を検索 |
| `loilonote diff <a> <b>` | ノート同士の差分（ファイル / ノートID、`--text`） |
| `loilonote assets <noteId>` | カード内のファイル（PDF・画像）一覧 |
| `loilonote asset <noteId> <index>` | カードのファイルを保存（index は 0 始まり） |
| `loilonote asset <noteId> --all` | ノート内の全ファイルを保存 |
| `loilonote outline <noteId>` | カード一覧（index / 種類 / 内容） |
| `loilonote stats <noteId>` | 枚数・作者・文字数・ファイル数の集計 |
| `loilonote export <noteId>` | Markdown に書き出す |
| `loilonote recent [days] [--limit N]` | 全授業の直近ノート（既定 7 日） |
| `loilonote feed [count] [--days N]` | 全授業のタイムラインを新しい順にまとめる |
| `loilonote fragment <noteId>` | 提出用 `.lnfragment` を作る |
| `loilonote check <noteId\|file>` | 提出できる構造か確認 |
| `loilonote submit <noteId> <courseId> <n>` | 提出（既定はドライラン、`--send` で送信） |
| `loilonote new <courseId> <name> [text...]` | ノートを新規作成（text ごとにカード） |
| `loilonote append <noteId> <courseId> <text...>` | カードを追加 |
| `loilonote set <noteId> <courseId> <index> <text...>` | カードの本文を書き換え |
| `loilonote restore <backup> <noteId> [courseId]` | バックアップから復元 |
| `loilonote rename <noteId> <newName...>` | ノート名を変更 |
| `loilonote delete <noteId>` | ノートを削除（危険） |

`--lang en` または `LOILONOTE_LANG=en` で英語表示になります（`help --lang en`）。
データ（授業名・ノート名・本文）はサーバーのまま表示します。

`--json` を付けると JSON で出力します（`courses` / `notes` / `read` / `whoami` /
`unsubmitted` / `assignments` / `materials` / `timeline` / `doc`）。

### ノートの構造を調べる

```sh
loilonote dump 87654321            # .lnnote を保存
loilonote inspect 87654321         # カード型・gadget・tree_states の要約
loilonote body 87654321            # body 全体を JSON で
loilonote open 87654321.lnnote     # 手元のファイルを表示
loilonote doc 275081815            # 資料（.lnfragment）のカード
loilonote find 87654321 キーワード  # カード本文を検索
loilonote diff ~/.loilonote/backups/87654321-1.lnnote 87654321  # バックアップとの差分
loilonote assets 87654321          # PDF などの一覧（index / 拡張子 / 説明 / remote_id）
loilonote asset 87654321 1         # 2 番目のカードの PDF を保存
loilonote asset 87654321 --all     # ノート内の全 PDF・画像を保存
loilonote outline 87654321         # カードの一覧（本文なし）
loilonote stats 87654321           # 種類・作者・文字数の集計
loilonote export 87654321          # 87654321.md に書き出す
loilonote feed 50                  # 全授業のタイムラインをまとめる
loilonote notes 13017850 --days 7 --limit 10   # 7日以内に更新されたノート
loilonote recent 3                 # 全授業の直近3日
loilonote feed --days 2            # 直近2日のタイムラインだけ
```

### 提出する

```sh
loilonote assignments <courseId>                    # 提出物の番号を確認
loilonote check 87654321                            # 構造チェック
loilonote fragment 87654321 --cards 0,1 --out a.lnfragment
loilonote submit 87654321 <courseId> 3              # ドライラン（何も送らない）
loilonote submit 87654321 <courseId> 3 --send       # 実際に提出
```

`submit` は既定でドライランです。`--send` を付けたときだけ、
`.lnfragment` と白いサムネイル（240x180 / 480x360）をアップロードして送信します。
`--cards 0,1` で対象カードを絞れます（最大 30 枚）。

> `submit --send` は旧 JS 版と同じ手順ですが、Rust 版での実提出は未検証です。
> まずドライランと小さいノートで確認してください。

書き込みは `~/.loilonote/backups/` に元の `.lnnote` を保存してから行い、
内容の更新は `version` を +1 して送ります（楽観的ロック）。

## Safe Mode（既定）

読み取りはそのまま使えます。**書き込み・削除・提出は既定で無効**です。
明示的に許可したときだけ実行します。

```sh
loilonote new 12345678 "メモ"          # エラー（Safe Mode）
loilonote --allow-write new 12345678 "メモ"
LOILONOTE_ALLOW_WRITE=1 loilonote submit 87654321 12345678 3 --send
```

`submit` のドライラン（`--send` なし）は書き込みしないため、Safe Mode でも動きます。

### バックアップと削除

- `new` / `append` / `set` / `rename` / `delete` は、実行前に元の `.lnnote` を
  `~/.loilonote/backups/` に保存します（`rename` / `delete` も対象）。
- `delete` は `--yes` が必須です。
- ノートに他のユーザーのカードが含まれる場合は中止します（`--force` で続行）。

### 個人情報の出力

`--redact` を付けると、`timeline` / `feed` / `export` の他人の名前を伏せます
（例: `池***`）。

### サーバーへの配慮

- `429` / `503` は `Retry-After` を尊重して最大2回まで再試行します。
- 授業をまたぐコマンド（`unsubmitted` / `recent` / `feed` / `search`）は
  1授業ごとに 200ms 待ちます（`LOILONOTE_NO_THROTTLE=1` で無効）。

## 必要なもの

- Rust 1.75 以上
- Chromium（Playwright 同梱のもので可。**Google Chrome のインストールは不要**）

```sh
# Playwright の Chromium を使う場合（Node.js が必要）
npx playwright-core install chromium
```

`LOILONOTE_BROWSER` で任意の Chromium 系実行ファイルを指定できます。

## npm でインストール

```sh
npm install -g loilonote-cli
npx loilonote-cli help
```

macOS（arm64 / x64）、Linux（x64 / arm64）、Windows（x64）のビルド済み
バイナリを GitHub Releases から取得し、SHA-256 を検証します。
オフライン環境では `LOILONOTE_SKIP_DOWNLOAD=1`、既存のバイナリを使う場合は
`LOILONOTE_BINARY=/path/to/loilonote` を指定してください。

## ビルドとインストール

```sh
cargo build --release
cargo install --path .
```

`loilonote` が `~/.cargo/bin` に入ります。

## 使い方

```sh
loilonote login          # 初回だけ。ブラウザでログインするとトークンを保存
loilonote refresh        # トークン更新（セッションCookieがあればブラウザ不要）
loilonote courses        # 授業IDを確認
loilonote notes 12345678 # ノートIDを確認
loilonote read 87654321  # カードを読む

# カードを作る
loilonote new 12345678 "今日の振り返り" "1時間目: 化学" "2時間目: 数学"

# 既存ノートにカードを足す
loilonote append 87654321 12345678 "追加のメモ"
```

認証は `.profile`（Chromium のプロファイル）と `token.json` に保存され、
`~/.loilonote/` 以下に置かれます。`loilonote logout` で削除できます。

### 保存先

| パス | 内容 |
|---|---|
| `~/.loilonote/profile/` | Chromium のプロファイル |
| `~/.loilonote/token.json` | `auth_token`（20時間で更新・600） |
| `~/.loilonote/cookies.json` | セッション Cookie（600） |
| `~/.loilonote/backups/` | 書き込み前の `.lnnote` |

`LOILONOTE_HOME` で丸ごと移動できます。

### 認証の状態

```sh
loilonote status
# ✓ セッションCookie: あり（connect.sid・残り約 30 日）
# ✓ auth_token: キャッシュあり
# ✓ API接続: 成功（token: iWl7Z6…）
# → ブラウザなしで操作できます
```

- `connect.sid` … ログインセッションを維持する Cookie
- `auth_token` … API アクセスに使うトークン（HTML の `initial-state` で配布）
- `loilonote refresh` … Cookie があればブラウザを起動せず更新。切れている場合だけ再ログイン

> 別端末のブラウザで認証して CLI に引き渡す機能は、ロイロ側の仕組みだけでは
> 自動化できません。`loilonote login` はその端末で実行してください。

## 仕組み

- ログイン: Chromium を `--remote-debugging-port=0` で起動し、
  DevTools Protocol の `Network.requestWillBeSent` から `auth_token` を拾う。
  保存前に `/api/courses/v3` で実際に通るか検証する。
- トークン更新: 保存済みの `connect.sid` Cookie で `https://loilonote.app/_/` を取得し、
  HTML の `<script id="initial-state" data-json="...">` から `authToken` を取り出す
  （ブラウザ不要）。セッションが切れている場合だけ Chromium にフォールバックする。
- API: `https://n.loilo.tv`（`auth_token` をクエリに付与）
- ノート: `.lnnote`（ZIP。`version` / `header` / `body` の 3 エントリ）

### セキュリティ

- `~/.loilonote/` は 700、`token.json` / `cookies.json` は 600
- トークン・Cookie はログに出力しない（表示するのは先頭6文字だけ）
- 通信は HTTPS のみ（`loilonote.app` / `n.loilo.tv`）
- Cookie を外部サーバーへ転送しない
- セッション失効時はブラウザ再ログインにフォールバック

## 注意

- 非公式のCLIであり、LoiLo 社とは関係ありません。
- 非公開APIを利用しているため、予告なく動作しなくなる可能性があります。
- 学校・サービス提供者の利用規約を確認してください。
- 他人の提出物や個人情報を無断で保存・公開しないでください。
- 誤操作によるデータ消失に注意してください（削除・改名は復旧できません）。
- 認証情報（`token.json` / `cookies.json`）を第三者に共有しないでください。

## ライセンス

MIT
