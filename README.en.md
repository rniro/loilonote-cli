# loilonote

[![npm](https://img.shields.io/npm/v/loilonote-cli.svg)](https://www.npmjs.com/package/loilonote-cli)

An unofficial command-line client for LoiLoNote School (Rust).
Read and write courses, notes and cards from a terminal.

> Unofficial. Not affiliated with LoiLo Inc.
> Use at your own risk and follow your organization's rules.

[日本語](README.md)

## Features

| Command | Description |
|---|---|
| `loilonote login` | Sign in with a browser (Google / LoiLoNote ID / Microsoft) |
| `loilonote courses` | List courses |
| `loilonote notes <courseId> [--days N] [--limit N]` | List notes (filter by recency) |
| `loilonote read <noteId> [--limit N] [--range A-B]` | Show card text |
| `loilonote search <keyword>` | Search note names |
| `loilonote whoami` | Show your account |
| `loilonote unsubmitted` | All unsubmitted assignments |
| `loilonote recent [days] [--limit N]` | Recent notes across all courses (default 7 days) |
| `loilonote assignments <courseId>` | Assignments (submitted / unsubmitted) |
| `loilonote materials <courseId>` | Materials tree (recursive) |
| `loilonote timeline <courseId> [count]` | Timeline |
| `loilonote doc <documentId>` | Read a document (`.lnfragment`) |
| `loilonote body <noteId>` | Print the note body as JSON |
| `loilonote inspect <noteId>` | Structure summary (types / gadgets / tree) |
| `loilonote dump <noteId> [--out file]` | Save `.lnnote` |
| `loilonote open <file>` | Open a local `.lnnote` / `.lnfragment` |
| `loilonote find <noteId> <keyword>` | Search card text |
| `loilonote diff <a> <b>` | Diff two notes (file / note ID, `--text`) |
| `loilonote assets <noteId>` | List files inside cards |
| `loilonote asset <noteId> <index>` | Save one file (0-based index) |
| `loilonote asset <noteId> --all` | Save every file in the note |
| `loilonote outline <noteId>` | Card list (index / type / summary) |
| `loilonote stats <noteId>` | Counts, authors, characters, files |
| `loilonote export <noteId>` | Export to Markdown |
| `loilonote feed [count] [--days N]` | Merged timeline across courses |
| `loilonote fragment <noteId>` | Build a `.lnfragment` for submission |
| `loilonote check <noteId\|file>` | Validate the structure for submission |
| `loilonote submit <noteId> <courseId> <n>` | Submit (dry-run unless `--send`) |
| `loilonote new <courseId> <name> [text...]` | Create a note |
| `loilonote append <noteId> <courseId> <text...>` | Append a card |
| `loilonote set <noteId> <courseId> <index> <text...>` | Rewrite a card |
| `loilonote restore <backup> <noteId> [courseId]` | Restore from a backup |
| `loilonote rename <noteId> <newName...>` | Rename a note |
| `loilonote delete <noteId>` | Delete a note (dangerous) |

`--json` switches to JSON output where supported.

### Language

The CLI is available in Japanese and English:

```sh
loilonote help --lang en
loilonote status --lang en
LOILONOTE_LANG=en loilonote courses
```

Data (course names, note titles, card text) is shown as stored on the server.

## Safe Mode (default)

Read operations work as usual. **Writes, deletes and submissions are disabled by
default** and require an explicit opt-in:

```sh
loilonote new 12345678 "memo"          # error (Safe Mode)
loilonote --allow-write new 12345678 "memo"
LOILONOTE_ALLOW_WRITE=1 loilonote submit 87654321 12345678 3 --send
```

`submit` without `--send` is a dry run and works in Safe Mode.

### Backups and deletion

- `new` / `append` / `set` / `rename` / `delete` save the original `.lnnote`
  under `~/.loilonote/backups/` first.
- `delete` requires `--yes`.
- It refuses notes that contain cards by other users unless you pass `--force`.

### Privacy

`--redact` masks other people's names in `timeline` / `feed` / `export`
(e.g. `J***`).

### Being polite to the server

- `429` / `503` are retried (max 2 times) honoring `Retry-After`.
- Commands that span courses (`unsubmitted` / `recent` / `feed` / `search`)
  pause 200 ms per course (`LOILONOTE_NO_THROTTLE=1` disables it).

## Requirements

- Rust 1.75+
- Chromium (the one bundled with Playwright is fine; Google Chrome is not required)

```sh
npx playwright-core install chromium
```

Set `LOILONOTE_BROWSER` to use another Chromium-based executable.

## Install with npm

```sh
npm install -g loilonote-cli
npx loilonote-cli help
```

Prebuilt binaries for macOS (arm64/x64), Linux (x64/arm64) and Windows (x64)
are downloaded from GitHub Releases and verified with SHA-256.
Offline: `LOILONOTE_SKIP_DOWNLOAD=1`. Existing binary:
`LOILONOTE_BINARY=/path/to/loilonote`.

## Build and install

```sh
cargo build --release
cargo install --path .
```

## Usage

```sh
loilonote login          # first time only; saves the token after sign-in
loilonote refresh        # token refresh (no browser if the session cookie is valid)
loilonote courses        # find course IDs
loilonote notes 12345678 # find note IDs
loilonote read 87654321  # read cards

loilonote new 12345678 "Today's reflection" "Period 1: Chemistry"
loilonote append 87654321 12345678 "An extra note"
```

### Auth state

```sh
loilonote status
# ✓ Session cookie: present (connect.sid, about 30 days left)
# ✓ auth_token: cached
# ✓ API: reachable (token: iWl7Z6...)
# → You can use the CLI without a browser
```

- `connect.sid` keeps the login session
- `auth_token` is used for API calls and delivered in the page's `initial-state`
- `loilonote refresh` reuses the cookie; the browser is opened only when the session expired

> Handing a login from a browser on another machine to the CLI cannot be automated
> with LoiLoNote's current flow. Run `loilonote login` on the machine that runs the CLI.

### Data locations

| Path | Contents |
|---|---|
| `~/.loilonote/profile/` | Chromium profile |
| `~/.loilonote/token.json` | `auth_token` (20-hour cache, 600) |
| `~/.loilonote/cookies.json` | Session cookie (600) |
| `~/.loilonote/backups/` | Original `.lnnote` before writes |

Move everything with `LOILONOTE_HOME`.

## How it works

- Login: launch Chromium with `--remote-debugging-port=0`, watch
  `Network.requestWillBeSent` over CDP for `auth_token`, and verify it against
  `/api/courses/v3` before saving.
- Token refresh: GET `https://loilonote.app/_/` with the saved `connect.sid`
  cookie and read `authToken` from `<script id="initial-state" data-json="...">`.
  No browser needed unless the session expired.
- API: `https://n.loilo.tv` (`auth_token` as a query parameter)
- Notes: `.lnnote` (ZIP with `version` / `header` / `body`)

### Security

- `~/.loilonote/` is 700; `token.json` / `cookies.json` are 600
- Tokens and cookies are never written to logs (only the first 6 characters are shown)
- HTTPS only (`loilonote.app` / `n.loilo.tv`)
- Cookies are never sent to third-party servers
- Falling back to a browser sign-in when the session expires

## Caveats

- Unofficial; not affiliated with LoiLo Inc.
- Uses non-public APIs that may change without notice.
- Check your school's and the provider's terms of use.
- Do not save or publish other people's submissions or personal data.
- Deletes and renames are irreversible.
- Never share `token.json` / `cookies.json`.

## License

MIT
