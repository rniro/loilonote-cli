# リリース手順（npm + GitHub Releases）

## 1. バージョンを揃える

- `Cargo.toml` の `version`
- `package.json` の `version`

タグは `vX.Y.Z`（例: `v0.1.0`）。

## 2. タグを push する

```sh
git tag v0.1.0
git push origin v0.1.0
```

`.github/workflows/release.yml` が動き、次を行います。

1. 5 プラットフォームのバイナリをビルド
   - `loilonote-darwin-arm64` / `loilonote-darwin-x64`
   - `loilonote-linux-x64` / `loilonote-linux-arm64`
   - `loilonote-win32-x64.exe`
2. `SHA256SUMS` を生成
3. GitHub Release を作成して添付
4. npm に公開（`NPM_TOKEN` がある場合）

## 3. npm のトークンを設定する

リポジトリの Secrets に `NPM_TOKEN` を追加します。

- npm の **Automation** トークン（2FA の OTP を要求しない種類）を使う
- 権限は `loilonote` パッケージの publish のみ

トークンがない場合、npm の job だけ失敗します。Release は作成済みなので、
手元から公開できます。

```sh
npm login          # ブラウザで認証
npm publish --access public
```

## 4. 公開後の確認

```sh
npm view loilonote-cli version
npm install -g loilonote-cli
loilonote help --lang en
```

## 注意

- `npm publish` は `package.json` の `files` だけを同梱します
  （`bin/`, `lib/`, `scripts/`, README, LICENSE）。Rust のソースは含みません。
- `postinstall` が Release からバイナリを取得し、`SHA256SUMS` と照合します。
- バイナリ名を変える場合は `lib/binary.js` と workflow の `asset` を両方更新してください。
