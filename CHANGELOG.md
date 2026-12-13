# Changelog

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
