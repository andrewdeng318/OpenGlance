# Selected sync and project roles

This optional command-line preview runs independently of the desktop app. It has no background job, hosted endpoint or archive scanner. Use a trusted test server and fictional data until independent review. No package installation is required.

## What leaves a device

| Selection | Transferred after preview | Access |
| --- | --- | --- |
| One saved meeting review | Only the saved summary text | Devices of the same account |
| One private Markdown note | The complete file text, including front matter and links | Devices of the same account |
| One approved project brief | Only the approved text, including any inline reference labels | Owner's devices until the owner grants access |

Each copy gets a new identifier. The server keeps the kind, optional copy name, owner, revision, modification time, role grants, device labels and last successful transfers. It does not receive the original meeting or project ID, file path, other review fields, local access grant, raw audio, screenshots or API credentials. The device token authenticates requests. Common credential patterns in text are blocked, but private facts can still occur in the text. Review all text and recipients before confirming.

Use a trusted operator. TLS protects transfer and the server can read stored text. This preview does not provide end-to-end encryption. Protect the database, backups and local working files with private directories and encrypted storage. Anyone holding a device token can act as that account until revoked. Revocation blocks future service access. Previously downloaded copies remain on recipients' devices.

## Run a private test endpoint

Use Node 24.2 or newer. Run commands in this directory. Keep the database, certificates and selections outside the checkout. The operator provisions each device separately. Choose lowercase account and device labels beginning with a letter. Generate a fresh 32-byte random value as 64 lowercase hex characters per device using a credential manager. Deliver it privately and pipe it to the enrollment command on standard input. Never pass a token in an argument, commit it or capture it in logs.

```sh
node server.mjs enroll "$DB" casey desktop
node server.mjs enroll "$DB" casey laptop
node server.mjs enroll "$DB" river desktop
node server.mjs serve "$DB" "$TLS_CERT" "$TLS_KEY"
```

Enrollment creates a device once and stores its token digest. Existing names and tokens cannot be replaced. The listener binds only to 127.0.0.1 on port 8743. For a second device use a private authenticated tunnel with a trusted certificate matching the client hostname. Keep certificate verification enabled. There is no public enrollment API.

Set `OPENGLANCE_SYNC_URL` to the trusted HTTPS origin without a path. Supply `OPENGLANCE_SYNC_TOKEN` through the credential manager for just the client process. Keep these separate from the local desktop grant. Use a different token for each device.

## Choose, preview and sync

1. Stage one file offline. For a meeting, select a single saved `.review` file. For a brief, use the existing [approved project grant](../docs/guide.md#local-agent-access) with the desktop executable and pipe its text export directly into the client. Staging creates a new private JSON file and does not contact the service.
2. Run `push` to see the exact text and destination. Repeat the same command with the displayed confirmation code only if the selection is correct. Changed text, destination, account, device, role or revision requires another preview. A successful write returns the copy ID and new revision.
3. Use `list` on another device and `pull` one ID into a **new** file. Only the chosen text is downloaded. Use `devices` to see successful sync times. Previews do not count as transfers. A download is acknowledged only after writing the new file. If acknowledgement fails, check the saved file and current revision before retrying.

```sh
node client.mjs stage meeting "$NEW_NOTE" < "$REVIEW_FILE"
"$OPENGLANCE_BIN" --brief --text | node client.mjs stage project "$NEW_BRIEF"
node client.mjs push "$NEW_BRIEF"
node client.mjs push "$NEW_BRIEF" --confirm="$CODE"
node client.mjs list
node client.mjs pull "$ID" "$NEW_COPY"
node client.mjs devices
```

To work offline, edit only the `text` value of a pulled JSON file. Push that file when ready. After each successful write, pull the latest revision into a fresh file before the next edit. Never change revision numbers manually. A conflict preserves both copies. Pull into a separate file, compare and combine the texts yourself, then preview the merged version and confirm. If a response is lost, inspect the ID and remote text before retrying. A repeated creation cannot overwrite an existing copy with that ID.

## Name a copy

When several projects have the same owner, give each a short name so other devices can pick the right copy from `list` without downloading its contents. Only the owner can name a meeting, private note or project copy. Names start empty. The client never uses the file name, meeting title or first line automatically.

Provide one line of up to 80 characters on standard input. Check the current name, proposed name, text and members in the preview. Use a non-sensitive label. The server, your other devices and everyone with access to this copy can read it. A new member will see the same name. Confirm using the same input and the code from that preview.

```sh
printf '%s\n' 'North pilot' | node client.mjs name "$ID"
printf '%s\n' 'North pilot' | node client.mjs name "$ID" --confirm="$CODE"
node client.mjs list
```

Repeat with a new name to rename the copy. To remove the name, preview `node client.mjs name "$ID" --clear` and repeat with the new `--confirm` value. Changes advance the revision and invalidate older confirmations. The text and local file names stay unchanged. Keep using the ID to distinguish copies with identical names. Update the server and clients together. A client that cannot preview a name cannot grant access to a named project.

## Start with one private Markdown note

Choose one local UTF-8 `.md` file up to 64 KiB. The client reads it once without following a file symlink, scanning siblings or loading attachments. Check the entire text for private details, including front matter and embedded paths. Use matching client and server versions.

```sh
node client.mjs stage note "$NEW_SELECTION" "$ORIGINAL.md"
node client.mjs push "$NEW_SELECTION"
node client.mjs push "$NEW_SELECTION" --confirm="$CODE"
# Use the returned ID and a new file on each device.
node client.mjs checkout "$ID" "$WORKING.md"
```

Staging stores a private JSON snapshot offline. The original file stays independent. Continue editing the [working Markdown copy](#work-in-markdown) and use `sync` for later changes. Only the account's own devices can retrieve the note. Staging again creates another copy. To use a checkout as project context, review and approve it separately in the desktop app.

## Refresh from the desktop

Keep the original staged file in private storage. It contains the selected text, a random copy ID and a local digest of the source type and ID. The digest prevents accidental updates from another meeting or project. It never travels to the service.

Once the first push succeeds, the owner can refresh the same copy from a newly saved review or approved brief. For a project, obtain the desktop grant for the new revision first. Use just the command pair for your selection.

```sh
node client.mjs refresh "$NEW_NOTE" < "$REVIEW_FILE"
node client.mjs refresh "$NEW_NOTE" --confirm="$CODE" < "$REVIEW_FILE"

"$OPENGLANCE_BIN" --brief --text | node client.mjs refresh "$NEW_BRIEF"
"$OPENGLANCE_BIN" --brief --text | node client.mjs refresh "$NEW_BRIEF" --confirm="$CODE"
```

Compare the current and proposed text, destination and members before confirming. Review any teammate changes first. A changed preview needs a new confirmation. The owner keeps a private backup of the displaced version beside the staged file. The copy ID and sharing roles stay in place. Other devices can sync their existing Markdown checkouts. Matching text needs no write. A deleted copy cannot be refreshed.

A pulled JSON file or an older staged file without a source digest cannot establish this link. Keep using the Markdown workflow for those copies. Staging again creates a separate private copy.

## Work in Markdown

For a reusable working copy, choose a new `.md` file on a private local volume that supports hard links. Use the same copy ID on each device. Close the editor before syncing. No directory scan, polling or automatic transfer takes place.

```sh
node client.mjs checkout "$ID" "$NOTE.md"
# Edit the Markdown file offline.
node client.mjs sync "$NOTE.md"
node client.mjs sync "$NOTE.md" --confirm="$CODE"
```

On macOS, use **Materials → Add source → Choose note** in the desired series to [review the Markdown](../docs/project-sources.md#obsidian-and-markdown). After a download, use **Check for updates** there to compare and approve it. Sync never updates an approved desktop snapshot by itself. Treat incoming text and links as untrusted.

- If only one version changed, review the direction, local and incoming text, account and audience. Confirm to apply. A current copy needs no confirmation. The device timestamp updates after a successful sync, including a check with identical text.
- If both changed, compare the two versions. Edit the local copy to combine them if needed. Run `sync "$NOTE.md" --keep-local` to preview an upload or `sync "$NOTE.md" --take-remote` to preview a download. Repeat with the same option and the displayed confirmation code. A changed version or grant invalidates the preview. Viewers cannot upload.
- Keep the hidden sibling directory (for example `.Plan.md.sync`) with the file. It holds the origin, account, owner, ID, revision, content digest and any displaced versions. The returned `backup` path identifies the saved copy. No device token is saved. If interrupted, preserve the directory and working file, check out a fresh copy under a new name and compare before continuing.
- Revocation or server deletion stops sync. It does not erase downloaded files, backups or approved desktop snapshots. Revoke the project source separately and remove local copies when no longer needed.

## Combine independent offline edits

Suppose you change **Next steps** while a teammate updates **Decisions**. When `sync` reports a conflict, look for `--merge` among the choices. Owners and editors can preview a combined local draft.

```sh
node client.mjs sync "$PLAN.md" --merge
node client.mjs sync "$PLAN.md" --merge --confirm="$CODE"
node client.mjs sync "$PLAN.md"
```

Review `local`, `incoming` and `merged` before confirming. Confirmation backs up the previous local file and writes the draft only to your checkout. The server keeps its version. Run the third command to preview a separate upload, review the audience and use that upload's own confirmation code if you want to share the draft.

This option requires the same unique Markdown headings in the same order as the last sync. Use up to 200 headings starting with one to six `#` characters and a space at the start of a line. The introduction counts as a separate section. Different edits to one section, renamed or repeated headings, fenced code and oversized results require manual review. Existing checkouts need a successful sync with this client before section comparison is available. The hidden checkout directory stores local digests of the heading order and sections. These digests stay on the device.

## Check selected notes

Run `node client.mjs status "$PLAN.md" "$REVIEW.md"` to check multiple local checkouts in argument order. The result includes the device’s last successful sync, each file name, version numbers and current role when available. This comparison uses a remote content digest. Only the selected copy IDs are requested. The check never sends local text or paths, downloads remote text, updates a timestamp or writes a file. Use the matching server version.

| Status | Next action |
| --- | --- |
| `current` | Text matches. Check the role and revision for membership changes. |
| `upload` or `download` | Run `sync` for that file to review the change first. |
| `conflict` | Compare both edits in `sync` before deciding which version to keep. |
| `read-only` | A viewer edited the local file. Keep it offline or preview `sync "$PLAN.md" --take-remote`. Confirmation backs up the edit and restores the shared text. |
| `deleted` or `unavailable` | The owner deleted the copy or access is no longer available. The local file stays intact. |
| `check-local-file` | Check that the file and its hidden sibling directory are present and readable. Other selected notes are still checked. |

## Update selected notes together

Before a meeting, bring several existing Markdown checkouts up to date without uploading anything. Use a private terminal. The preview shows local paths, the server, account and device, and the previous and incoming text for each proposed replacement. Use `status` instead for a text-free check.

```sh
node client.mjs update "$PLAN.md" "$REVIEW.md"
node client.mjs update "$PLAN.md" "$REVIEW.md" --confirm="$CODE"
```

Only rows marked `download` can change, including viewer copies. The command skips other rows, including edits, conflicts, deleted copies and lost access. No code is needed if nothing can be updated. A stale code returns a new preview when there are still downloads. Check the selection again before confirming. Use the single-file `sync` command separately to send an edit or resolve a conflict.

Each replacement has its own backup. Updates run in order and stop on the first transfer failure. An `updated` row already succeeded. For `check-file`, inspect the checkout and its hidden directory. For `check-receipt`, the replacement reached disk but the local sync record or server acknowledgement may be missing. Keep the backup and check `status` and `devices` before retrying. Later `pending` downloads have not run. A partial update exits with an error and never rolls back other files.

## Upload selected edits together

Choose only the checkouts you want to send. Close the editors and review the preview in a private terminal.

```sh
node client.mjs upload "$PLAN.md" "$REVIEW.md"
node client.mjs upload "$PLAN.md" "$REVIEW.md" --confirm="$CODE"
```

For each `upload` row, compare `local` (what you will send) with `incoming` (the current server copy). Check the destination, device, path, owner, role and visibility. Owners see the member list. For editors, the service keeps member names private and the update goes to the owner and existing project members. A change to membership advances the revision and invalidates an earlier review.

Only independent edits by owners and editors qualify. All other rows stay untouched. Choose one edit per copy. Use `sync` for conflicts. The preview sends no local text or paths. A changed selection, version or outgoing edit needs a new review. Confirmation never replaces your Markdown files.

Uploads run in order. Each `uploaded` row shows the saved revision. If a transfer stops, the command exits with an error. The server may already have saved a `check-upload` row. Check `status` and compare that file with `sync` before proceeding. Later `pending` rows have not run. There is no automatic retry.

## Control access

All commands below preview first. Repeat with the displayed `--confirm` value to apply. Confirm on a private terminal. Membership changes advance the revision, so older previews cannot silently send an update to a new audience.

```sh
node client.mjs share "$ID" river viewer
node client.mjs share "$ID" river editor
node client.mjs share "$ID" river remove
node client.mjs revoke laptop
node client.mjs delete "$ID"
```

A viewer can read one project copy and subsequent updates. An editor can also change its text for the project members. Only the owner can change membership or delete. Meeting summaries and private Markdown notes cannot be shared with another account. Device revocation affects only the acting account and requires a second active device. Deletion removes text and grants, retaining a revision marker so a stale device cannot restore it accidentally. Nothing here changes desktop records, their retention rules or the original project brief.

## Check the workflow

Run `node --test tests/selected-sync.test.mjs` from the repository root with OpenSSL available. The tests use disposable accounts, a temporary database and a loopback HTTPS listener. They cover a private note across two devices, the selected summary, owner refresh of a shared brief, Markdown checkouts, multi-file status, updates and reviewed uploads, partial transfers, failed download handling, manual conflict resolution, reviewed section merges, deletion, device revocation, project isolation, viewer and editor behavior and removed access. Native desktop controls, remote deployment and a physical two-device trial are outside this milestone.
