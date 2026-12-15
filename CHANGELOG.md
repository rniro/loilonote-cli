# Changelog

## 未リリース

- `restore <backup.lnnote> <noteId> [courseId]`: バックアップから復元
  （復元前の状態もバックアップし、`diff` で確認できる）

## 0.4.0

- `delete` / `rename` も実行前に `.lnnote` をバックアップ
- `delete` は `--yes` 必須
- 他のユーザーのカードを含むノートの変更を拒否（`--force` で続行）
- `429` / `503` を `Retry-After` に従って再試行（最大2回）
- 授業をまたぐコマンドは 1 授業ごとに 200ms 待機
- `--redact`: `timeline` / `feed` / `export` で他人の名前を伏せる
- Safe Mode の判定を各コマンドの入口にも追加（ブラウザを起動せず即エラー）
- `diff <a> <b> [--text] [--json]`: ノート同士の差分（ファイル / ノートID）
- `read` / `open` に `--limit N` / `--range A-B`（1始まり）

## 0.2.0 — 2026-12-14

- **Safe Mode（既定）**: 書き込み・削除・提出は `--allow-write` /
  `LOILONOTE_ALLOW_WRITE=1` を明示した場合だけ許可
- npm パッケージ `loilonote-cli` を公開（バイナリは `loilonote`）
- 英語表示（`--lang en` / `LOILONOTE_LANG=en`）
- `connect.sid` から `initial-state` を取得してブラウザなしでトークン更新
- `status` でセッション / token / API を個別に確認
- 直近ノートの絞り込み（`notes --days`, `recent`）
- カード内ファイルの取得（`assets`, `asset`, `asset --all`）
- ノート分析・出力（`outline`, `stats`, `export`, `feed`）
- 提出用 `.lnfragment`（`fragment`, `check`, `submit` は既定ドライラン）
- 読み取り専用の分析・出力コマンドとユーティリティを追加

## 0.1.0

- 初回リリース
- ログイン（Chromium + CDP）、授業・ノート・カードの読み書き
- `.lnnote` の解析・生成、バックアップ、`--json`
