# Project sources

## Obsidian and Markdown

Open a meeting series and choose **Materials → Add source → Choose note**. Select a single UTF-8 `.md` or `.markdown` file up to 200 KB. The reader opens that file only. It does not scan the vault, follow embedded links or modify your notes. Symbolic links are not supported.

Review the title and text before approving. Automatic redaction can miss sensitive information. Shorten notes over 4,000 estimated tokens in the original editor. Approval stores the path and reviewed text in the local private library for this project. The path is kept out of meeting prompts. The approval time identifies the snapshot. The next meeting preselects it like other recurring materials. Uncheck it to leave it out. Approval does not grant cloud access.

**Check for updates** reads the same file on demand. Compare both versions before replacing the snapshot. Cancelling or losing access to the original leaves the approved snapshot in place. Move or rename a note by revoking it and selecting it again.

**Revoke** removes the saved path and text from this project, prevents further refreshes and detaches this source from an active meeting. The original note, other projects and previous meeting records are unchanged. Revocation cannot recall content already sent to a provider.

For a note shared by the optional [sync companion](../companion/README.md#work-in-markdown), select its checked-out Markdown file. Run the companion explicitly to exchange changes, then review the updated file here. A revoked remote grant cannot remove previously downloaded notes or approved snapshots.

## Synced cloud files

In **Materials → Add source**, label the source Google Drive, OneDrive or SharePoint and select **Choose synced file**. Use a single locally synced UTF-8 Markdown or plain text file (.md, .markdown, .txt) up to 200 KB. For SharePoint, use a file already synced by your provider. The label describes the source you selected. OpenGlance cannot verify its cloud origin, inspect remote permissions or read a cloud-only document link. The system file picker or sync client may download the selected file.

Review and approve the redacted local snapshot before reuse. **Check for updates** compares it with the same file. Approving rechecks the proposed text and replaces only this project's version. Meeting preparation and project questions check local readability before reuse. An unavailable file is excluded while the saved snapshot remains on disk. A remote removal may not yet be reflected by the sync client. **Revoke** immediately removes this project link and local copy, including from the active meeting. It does not delete the source or recall earlier disclosures.

## Notion

In **Materials → Add source → Notion**, enter the exact page link or ID and a token for a [read-only connection](https://developers.notion.com/reference/capabilities) with access limited to the intended page. Use a separate connection for any publishing workflow. The token is used in memory for this read and cleared from the input. You will need it again to check for updates.

**Load preview** requests page metadata and [top-level blocks](https://developers.notion.com/reference/get-block-children) from the official API using GET. The reader never follows the pasted URL, indexes a workspace or writes to Notion. It skips nested content, tables, child pages and attachments. Large pages may exceed the ten-batch or text limits. Review the displayed title, page ID and text before saving the snapshot.

The project uses the approved local snapshot until you approve an update or revoke it. Remote access changes are detected only on **Check for updates**. A denied read, including a wrong token, a missing page or a trashed page, removes the linked copy. A transient network failure leaves it in place. Use **Revoke** for immediate local removal, even offline. Existing meeting records are preserved.
