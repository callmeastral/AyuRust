# AyuRust for Windows

[Русский](../README.md) · [Checksums](https://github.com/callmeastral/AyuRust/releases/download/v0.1.0/SHA256SUMS.txt) · [Screenshots](TOUR.md) · [Performance tests](PERFORMANCE.md) · [User guide in Russian](GUIDE.ru.md) · [Security](../SECURITY.md) · [Contributing](../CONTRIBUTING.md)

AyuRust is an independent Telegram client written in Rust for Windows x64. It has a Russian interface built with egui and wgpu, and uses grammers for Telegram connectivity. It has no affiliation with Telegram or [AyuGram](https://github.com/AyuGram/AyuGramDesktop).

![A fictional conversation with a topic sidebar, unread divider and reply previews](images/forum-thread.png)

## Try the preview

1. Download the [Windows x64 installer](https://github.com/callmeastral/AyuRust/releases/download/v0.1.0/AyuRust-Setup-x64.exe) or the [portable ZIP](https://github.com/callmeastral/AyuRust/releases/download/v0.1.0/AyuRust-Windows-x64.zip) from [the preview release](https://github.com/callmeastral/AyuRust/releases/tag/v0.1.0). Both are unsigned. Compare the result of `Get-FileHash .\AyuRust-Setup-x64.exe -Algorithm SHA256` (or the ZIP filename) with the matching entry in `SHA256SUMS.txt`.
2. Run the installer, then open **Start → AyuRust → AyuRust Demo**. For the ZIP, extract the entire folder and run **Demo.cmd**. Use the **Демо** badge next to the chat list title to try topics, message history or the media picker offline. No account or application credentials are needed for the demo. In a standalone demo, select **Демо → Закрыть демо** to close the window. If you opened the preview at sign-in, **Демо → Ко входу** restores your original settings.
3. To connect an account, open **AyuRust** from the Start menu or **AyuRust.exe** in the extracted folder. The public build contains no developer credentials. On a clean machine, [register your own Desktop application](https://core.telegram.org/api/obtaining_api_id) at [my.telegram.org/apps](https://my.telegram.org/apps). Press **F1** for the [setup guide with example field values](GUIDE.ru.md#вход-в-telegram). Enter your API ID and hash locally once. Both sign-in methods use this registration.
4. On your phone, open **Telegram → Settings → Devices → Link Desktop Device** and scan the QR. Alternatively, select **Войти по номеру телефона** and enter the login code Telegram sends you. Enter your two-step verification password if requested.

You need Windows x64, a compatible graphics driver and Media Foundation. Windows N users may need the Media Feature Pack.

## What to try

- **Forum topics** open in the sidebar with their own drafts and saved reading positions. Press **Ctrl+K** and type `#` to browse known forums and loaded topic titles. Add words from the group and topic titles to narrow the results.
- **Stickers and GIFs** open when you hover over the smiley next to the composer. Click the smiley to keep the panel open. In wide windows the column button next to GIF lets you [dock the panel on the right](images/dock-stickers.png). Select a pack by its cover. Click a sticker or GIF to send. Hover and use the small heart or bookmark in its upper right corner to save it without sending. The × removes a saved item. Hold the mouse button and slide across the grid to preview. Release to close without sending. Right-click opens a preview showing the destination chat and topic. Press **Esc** to return to the same search results and scroll position. Type a single emoji for matching recent and favourite stickers.
- **Emoji** can use the optional Mac set from AyuGram Desktop. After sign-in, open **Настройки → Сообщения → Стиль эмодзи** (Settings → Messages → Emoji style). Click **Установить эмодзи Mac** to download eight files from a pinned GitHub revision (9.1 MB). The app checks their SHA-256 digests and lets you switch between Mac and Windows without restarting. Hold or right-click a marked emoji to pick a skin tone. Each profile remembers the choice per emoji. Pick the first option to reset it.
- **Search as you type** is optional. Under **Настройки → Сообщения → Поиск при вводе**, enable it to search for stickers and GIFs after half a second without typing. Queries go to Telegram and GIF queries reach the search bot. Pasting alone does not start a search. GIF tiles use the clip’s proportions and keep their positions when preview frames arrive.
- **Smooth scrolling** can be toggled with **Ctrl+Shift+J**. Open settings with **Ctrl+,** or customise shortcuts with **Ctrl+/**.

For groups, drag the right edge of the topic list to resize it. Double-click the divider to follow the chat list width. Use **⋯ → Непрочитанные темы** to show loaded topics with new messages, mentions, reactions or votes.

## Privacy and limitations

Account data lives under `%LOCALAPPDATA%\AyuRust\data`. Windows DPAPI protects session files. Interface preferences are stored in plain JSON.

Text retention after deletions and edit history are optional and off by default. They only cover eligible incoming messages already received by this client. With retention enabled, a temporary memory buffer holds up to 256 messages or 512 KiB for up to 10 minutes when an incoming message has no open chat or a topic window is replaced. The client clears this buffer on lock, in streamer mode and when retention is disabled.

A deleted message stays in the conversation at 70% opacity with a small bin next to its time. Set **Метка удаления** to a short label or emoji to replace the bin. Click it to open the copy at full opacity.

Optionally turn on **Показывать удалённые вложения** to retain the attachment type. Up to 48 already loaded previews (12 MiB total) may stay in memory until lock, profile switch, streamer mode, disabling retention or exit. Adjacent photos or videos can keep their album layout in memory even if Telegram reports each deletion separately. Open a tile to inspect its individual copy. Only the type and caption survive a restart. Files cannot be downloaded from a local copy.

Click **В чате** to highlight a copy among loaded messages. When switching chats or topics, the card stays open if the copy falls outside the loaded page. For an older copy, click **По дате** to request the surrounding history from Telegram using the original timestamp. The request omits the deleted message ID and its text. Press **Alt+Left** to go back. **Ctrl+G** opens the calendar and stays in the current forum topic.

Press **Ctrl+Shift+U** to search retained copies locally by text, attachment type, sender or chat. The filter button beside the search box narrows the list to text or a specific type of attachment. Select a row with the up and down arrows, press Enter and use the left and right arrows to browse messages. Press **F3** or **Shift+F3** to jump between highlighted matches inside one copy. For a deleted reply, a short preview comes from its original message or an available copy in the same topic. AyuRust stores the local reference without embedding the quoted text. In a forum you can select one topic and clear just its copies. Removing the executable leaves your local data in place. See [privacy details in Russian](PRIVACY.md).

This is an experimental preview. Calls, streaming and camera support need more live testing. Secret chats, RTMP publishing and end-to-end encrypted conferences are unavailable. Keep other signed-in devices available. Never share login codes, QR images, credentials, screenshots of private chats or profile folders in bug reports.

## Build

Use Rust 1.100 or newer, the `x86_64-pc-windows-msvc` target, MSVC C++ Build Tools and a Windows SDK. From PowerShell in an x64 developer shell, run `.\Build.ps1 -Check` in the repository root. The binary is written to `target\x86_64-pc-windows-msvc\release\AyuRust.exe` by default. No account is required to build or test.

[GPL-3.0-or-later](../LICENSE.txt) · [Component notices](../THIRD-PARTY.txt) · [Rust library notices](../RUST-LIBRARY.html)
