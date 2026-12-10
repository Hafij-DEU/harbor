## Harbor Files for Linux 0.5.63

- Harbor asks before closing a window with file operations still running. **Keep Transferring** leaves them running. **Cancel Transfers and Close** stops the remaining work.
- Paste local files or folders anywhere inside the MeshDrop-backed Google Drive mount to queue a one-time upload. Copy keeps the local source. Cut removes a source file after its upload passes verification.
- Create Google Drive folders, copy or move items within the mount, and move items to Google Drive Trash. Copying from the mount to a local folder downloads files as before.
- Folder conflicts offer **Merge**, **Keep Numbered**, and **Cancel**. Merge preserves differing files with conflicting names by assigning a numbered name to the incoming file.
- The mounted Drive integration works with MeshDrop 0.13.0 or Native Preview 15.
## Harbor Files for Android 0.1.25

- Pressing Back or choosing **Close Harbor Files** during a copy or move asks whether to **Keep transferring** or **Cancel transfer and close**.
- Canceling waits for the transfer to stop. Completed files stay in place. An interrupted local copy drops its temporary partial file, and an unfinished move keeps its source.
