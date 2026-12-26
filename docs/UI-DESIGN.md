# UI design

Status: first design, shown in the proof of concept (2026-11-13).

![ffwd: history, details and diff](images/history-dark.png)

The capture above is the real PoC UI. `ffwd --snapshot` rendered it offscreen from the Kwil repository, using the same paint code that the window uses.

## Layout

```
┌ top bar ──────────────────────────────────────────────────────────────────┐
│ ▶▶ repo ⌄ ⑂ branch     [ Jump to branch, commit or command   Ctrl K ]  Fetch Pull↓ Push↑ AI │
├ sidebar ──┬ history ──────────────────────────────────────────────────────┤
│ Changes   │ graph │ ↑ │ subject  refs             │ author │ date │ sha   │
│ Commits   │  virtualised rows, one per commit                             │
│ Branches  ├ commit ──────────────────┬ diff ──────────────────────────────┤
│ Remotes   │ subject; author, date    │ path          Unified │ Split      │
│ Tags …    │ description              │ the selected file's changes        │
│ Files Act.│ files (status, +/−)      │                                    │
└───────────┴──────────────────────────┴────────────────────────────────────┘
```

- **The top bar holds one input for everything:** branches, tags, SHAs and commands, with `Ctrl+K`, `Ctrl+P` or `/`. The main actions (Fetch, Pull, Push) stay visible with live ahead/behind counts. The AI button is the single entry point to AI features.
- **Two surfaces** (FF-68): the chrome (top bar, tabs, sidebar) and the content (lists, details, diffs). Their step in value separates them; inside the content only hairlines do. A new view takes the content surface, headers and gutters included.
- **One filled button per view:** its primary action (Commit, Start rebase, Continue, Save and mark resolved). It is filled only while it can be used; everything else stays quiet.
- **The sidebar is the map, not a second list.**
  - Local Changes shows a count badge.
  - The current branch is marked in the accent colour and shows its ahead/behind counts.
  - Remotes, tags, stashes and worktrees are grouped, and long sections end in "N more".
- **The history list shows:**
  - the graph;
  - the subject, always starting at the same x, with a "…" marker when the commit has a body. What varies per row comes after it, so the eye runs straight down the list;
  - ref chips after the subject: a quiet fill, the icon in the kind's colour (local green, remote blue, tag amber); HEAD's chip alone is tinted. At most three, then "+n"; long names keep both ends;
  - ↑ and ↓ (commits to push and to pull) in a column of their own, there only while there are any;
  - the author, the date ("8 min ago", "yesterday", "27 Nov", the year only when it is another one) and a short SHA, all in muted text. In a narrow list the SHA and then the author give their room to the subject.
  The selected row has a calm fill, and the scroll track marks where the selection is.
- **The details pane has three layers that arrive at different times.** The header (subject, author, date, SHA, parents) paints in the same frame as the selection, from the history row. The body, the files and the diff fill in behind it. Placeholders are solid, still bars, never spinners.
  - The order is subject, who and when (with the SHA and the parents), description, files. A commit without a description has no room for one.
  - The description takes the room the file list can spare. A longer one scrolls with the wheel and shows a thumb: it is never cut off without a way to read it. The file list scrolls too.
  - Hand-wrapped description lines are joined into paragraphs and wrapped to the pane; short lines, list items and indented code keep their lines.
- **The status bar speaks only when there is news:** history still loading, a notice with its action button, an error. Idle, it is not there: the sidebar and the content run down to the window's edge. With `FFWD_TRACE=1` it also shows the measured timings, the session type and the last paint.

## Themes and pane borders (FF-57)

- **Themes:** dark ("graphite and amber") and light (white content, light grey chrome) keep the same roles and contrast steps. Settings → Appearance → Theme: **System** (default; follows the computer's light or dark mode, also when it changes), **Dark**, **Light** (`ui.theme`). The Windows title bar follows.
- **Pane borders move:** sidebar | content, history / details, details header | diff, Local Changes' column | diff, unstaged / staged, lists / commit box, the Files tree and the agents rail. The pointer shows a resize cursor and the border an accent line; drag to move, double click to reset. Sizes are kept in `state.toml` (`ui.split.*`).
- **The views** (Changes, History, Files, Activity, Reflog, Agents), each with a live figure: changed files (conflicts in red), commits, failures in red, agents running or to review. Settings → Appearance → Views offers them four ways:
  - **Icon bar:** a row of icons under the card; the open view is lit, a dot marks a view that asks for attention, and a line beneath names the open view (or the hovered one) with its figure.
  - **Rail:** labelled icons along the sidebar's left edge, counts as badges; the sidebar grows by the rail's width.
  - **Tabs:** the views as tabs over the content, right of the sidebar; counts as badges.
  - **List** (default): Local Changes and All Commits as rows at the top; Files, Activity, Reflog and Agents, by name, in the sidebar's footer.
- **The sidebar is calm** (FF-59): neutral icons, section titles in sentence case, the current branch in semibold with a check. Ahead, behind and a gone upstream are chips; branches untouched for a month step back. A section's count shows only while it is closed; remotes and folders show no counts.
- **The sidebar's "here" card** (top): the branch (or the detached commit), its sync as chips (↑ ahead, ↓ behind, in sync, no upstream, upstream gone), the upstream, and changed files or a stopped merge or rebase with its conflicts; a click opens Local Changes. Worktrees show their branch; empty Stashes is hidden and Remotes without a remote offers Add remote….

## Window frame

- **Windows 11:** the top bar is the title row, the way Explorer, Settings and Terminal look. ffwd draws minimise, maximise/restore and close with Windows 11 metrics (46 px wide, red close hover). The maximise button reports itself as `HTMAXBUTTON`, so hovering it opens Snap Layouts. The empty parts of the bar drag the window and double-click maximises; side, bottom and top resize edges stay native (`crates/ffwd-app/src/frame.rs`, the same approach as Ferrow).
- **macOS:** a transparent, full-size title bar; the native traffic lights sit over the left of the bar, which leaves room for them.
- **Linux:** server-side decorations from the desktop.
- **Icon:** the window icon is drawn from the logo's geometry at startup; `ffwd --icon-png out.png 256` writes it as a PNG for packaging.

## Sidebar

- Sections: Workspace (Local Changes, All Commits), Branches, Remotes, Tags, Stashes, Worktrees. Every section, remote and branch folder (`t3/…`) folds open and closed; the state is remembered.
- The sidebar keeps **its own selection**: clicking a branch or tag highlights it there and jumps the history to its commit. Choosing a branch in `Ctrl+K` selects it in the sidebar too.
- The checked-out branch comes first, by its whole name and never inside a folder, with a check mark; ahead/behind counts sit on the right.
- A folder with one branch in it is one row (`fix/scroll`), and a folder that holds nothing but another folder is one row (`ci/win`) (FF-68).
- A filter field at the top narrows branches, remotes, tags and stashes (folders open while filtering). Typing while the sidebar has focus starts filtering.
- Keyboard: `Tab` cycles sidebar → history → files → diff; in the sidebar `↑ ↓`, `←` closes or goes to the parent, `→` opens, `Enter` jumps.

## Local Changes (FF-35)

**Local Changes** in the sidebar replaces the history and details with the working tree. **All Commits**, or jumping to any ref, shows history again.

- **Side by side:** the diff bar's **Side by side** / **Unified** button switches the layout (`diff.layout`, shared with the history's diff). Side by side, each hunk keeps its **Stage hunk** button, a click on a line picks it in the half it shows in, and the line cursor scrolls by rows.

- **Left column:**
  - **Unstaged** (with **Stage all**) and **Staged** (with **Unstage all**): one row per file, with a status letter (A, M, D, R, U), its name and its folder.
  - Below them, the commit box: a subject (its length turns amber past 50 characters and red past 72), a multi-line description, **Amend**, and the **Commit** button (`Ctrl+Enter`).
- **Several files at once** (FF-38), on one side at a time:
  - **Pick:** `Ctrl+click` (`Cmd+click` on macOS) adds a file or takes it out, `Shift+click` and `Shift+↑ ↓` pick a range, `Ctrl+A` picks the whole list. A file's menu has **Add to the selection** and **Select all n files**. `Esc` or a plain click ends it.
  - Picked rows are filled and have an accent bar on the left, as in the sidebar. The list's header counts them ("2 of 4 selected"), and its button becomes **Stage 2 files** or **Unstage 2 files**.
  - `Space`, `Delete` and the right-click menu of a picked file act on all of them: stage or unstage, discard, stash.
  - A picked file that is gone after a reload leaves the selection.
- **File names are names, never patterns:** an action on `[id].tsx` does not touch `i.tsx` (FF-75). Hooks and tools don't see this setting.
- **Right:** the selected file's diff.
  - Every hunk header has a **Stage hunk** or **Unstage hunk** button, and on the unstaged side a bin that discards the hunk.
  - Single lines: `Space` (or a click) picks a `+` or `−` line, and `S` (or the **Stage N lines** button) stages the picked lines, also across hunks and in new files. **Discard…** beside it (or `Delete`) discards them; with nothing picked, `Delete` in the diff means the hunk under the line cursor. While lines are picked these buttons take the place of the bar's switches.
  - A right click on a hunk header or a line has the same actions.
  - **Discarding asks first** and says what goes ("Discard this hunk of theme.rs? 2 new lines go, 1 old line comes back."). The notice's button, or the same action again within 4 s, does it.
  - **What is done is what was shown:** staging, unstaging and discarding a part compare it with the file as it is now. If that hunk is no longer there, nothing happens and the diff shows the new state (FF-74).
- **Keys:**
  - `↑ ↓` move through both lists as one.
  - `Space` or `Enter` stages or unstages the selected file or files; a double click does the same for one.
  - `→` goes into the diff; `Tab` moves through the lists, subject and description.
  - Typing a letter in a list starts the subject.
  - `Ctrl+Enter` commits from anywhere in the view.
  - `Delete` discards the unstaged changes of the selected file or files, or deletes a new file. The first press names what will be lost; a second press within 4 s discards it.
  - `Ctrl+Z` undoes the discard: the file's exact bytes were saved in Git's object store first (no filters, so line endings and LFS files come back as they were). If the file was edited since, nothing is overwritten and the undo stays available.
  - `I` adds an untracked file to `.gitignore`.
  - `Ctrl+R` cycles through the last 20 commit messages.
- **Amend** fills an empty message with the last commit's message. **Skip hooks** commits with `--no-verify`.
- **The message's options** are in the **…** menu beside the checkboxes:
  - **Recent messages…** lists the last 20 with a search; `Ctrl+R` goes through them without it.
  - **Add a co-author…** suggests earlier co-authors, then the authors of the history, the busiest first. `Name <mail>` adds anybody else. They count for the next commit only.
  - **Sign off commits here** adds `Signed-off-by` to every commit in this repository until it is switched off.
  - What will be added to the message shows as chips above the buttons; a click on one takes it away. The lines go into the block of trailers at the end, and nobody is added twice.
  - **Template:** `commit.template` is put into the empty fields once per commit, without its comment lines. A message that is still the template is not committed. **Use the commit template** brings it back.
- **Every line is kept,** also one that starts with `#` (FF-79).
- **The description** shows at least three lines and grows with its text to twelve, unless the box was dragged to another size.
- **Hook failures** show their message above the Commit button, and the message stays.
- **Fresh state:**
  - the view reloads when the window gets the focus back, and after every operation;
  - a tab shows an amber ring while its repository has uncommitted changes;
  - every Git call runs on a worker.

## Several refs at once (FF-36, FF-38)

- **Pick:** `Ctrl+click` (`Cmd+click` on macOS) adds a branch, remote branch, tag or stash to a batch or takes it out; `Shift+click` picks the range from the sidebar selection. Without the keyboard: **Select for several** in an item's menu, and **Select all tags / branches / stashes** in a header's menu. Picked rows carry an accent bar on the left.
- **Act:** right-click a picked row: **Push … to <remote>** (one push; branches get their upstream), **Delete … on <remote>…** (tags, remote branches), **Delete …** (local; the checked-out branch stays, unmerged branches are kept unless you choose *Delete, unmerged too*), **Drop n stashes…**, **Clear the selection**. Every delete asks first, names what goes, and the result names the restore commands.
- A plain click, `Esc` in the sidebar, or a delete clears the pick; a push keeps it.

## Branch order (FF-36)

- The Branches header's menu sorts local and remote branches **by name** or **by most recent commit**: newest first, with folders ordered by their newest branch. The choice is saved as `sidebar.branch_order` (`name` or `recent`).

## Remotes and sync (FF-39)

- **Reading a repository again** (after an operation, or a change from outside; FF-76) never empties the window:
  - Branches, status, pull requests and the reflog show their old state until the new one arrives.
  - The old history stays, and can be used, until the new one covers what the list shows. Then the same commit is selected and the same rows are in view; a list at its top shows the new commits. If the selected commit is gone (amended), the checked-out one is selected.
  - The commit's details and diff stay as they are, and an open search runs again over the new history.
- **Changes made outside ffwd** (a commit in a terminal, a checkout, an agent's work) show without a manual reload:
  - **On focus**, and when you switch back to a tab, a worker compares a fingerprint of all refs and HEAD (`refs::state_key`, two read-only Git calls) with the one read when the history loaded. If they differ, history, refs and status reload, and the selected commit stays selected. The working-tree status is read again on every focus.
  - **In the background** (Windows), the repository's `.git` folder is watched. The watcher thread sleeps in the OS until something is written, then waits for 300 ms of quiet. It wakes the window only if HEAD, packed-refs or a folder under `refs/` changed, by file metadata alone, so another tool refreshing the index costs no Git process. Other systems rely on the focus check for now.
- **Automatic fetch:** every 10 minutes the open repository fetches all remotes (Settings → General → **Fetch automatically**: Off, 5, 10 or 30 min; `remotes.auto_fetch` in minutes). The Fetch button shows "Fetching…" meanwhile; nothing else shows unless refs changed (then the status bar says so and the history reloads) or it failed (said once until a fetch works again). It never asks for credentials. Clicking Fetch while it runs takes it over. The clock thread sleeps the whole interval: an idle window gets no wakeups in between.

- **Remote menu** (right click on a remote in the sidebar): Fetch, Test connection, Edit URL…, Rename…, Remove…, Add remote…, Copy URL.
- **Remotes header menu:** Add remote…, Fetch all remotes. The header always shows; configured remotes show before their first fetch.
- **Add remote:** two steps.
  1. The URL or path.
  2. The name: `origin` when free, else the owner for hosted URLs or the folder name for local paths.
  ffwd then fetches it.
- **Remove** asks first. Only ffwd's remote-tracking branches go; the server is untouched, and the notice names `git remote add …` to bring it back.
- **Test connection** runs `git ls-remote --heads` with a 30 s limit and reports how many branches answered.
- **Cancel:** while a fetch, pull or push runs, its button reads "Fetching…" and shows **Cancel** on hover; clicking it (or the palette command) ends git and every helper it started.
- **Pushing a rewritten branch** (FF-71): when the remote refuses a push because the branch was amended, rebased or reset, ffwd fetches that branch, compares, and asks.
  - **Replace origin/<branch>?** names how many commits go and which of them were changed or dropped, and warns on the default branch. The push carries a lease on exactly the commit shown (`--force-with-lease=<ref>:<sha>`), so a push by somebody else in the meantime makes it fail, also when an automatic fetch already saw it.
  - If the remote has commits that were never on the local branch (its reflog decides), replacing is not offered, only pulling them in.
  - The same question is in the Push button's right-click menu and in the palette. A plain `--force` exists nowhere.
- **Diverged pull:** when both sides have new commits and Git's settings don't decide, a dialog offers **Merge** or **Rebase**.
- **Where a push goes** (FF-39, FF-80):
  - **First push:** to the remote that the Git settings name, else `origin`, else the first one. The branch tracks that from then on.
  - **No remote yet:** Push opens **Add a remote**.
  - **The branch tracks one of another name** (`fix`, created from `origin/main`): Git leaves that open, so ffwd asks: **Push as fix**, a branch of its own that it tracks from then on, or **Push to origin/main**. The second answer holds until the window closes.
  - **Another name, all remotes:** in the right-click menu of a branch and of the Push button. The dialog takes the remote and the name in one field, and a switch says whether the branch tracks it from then on.
  - **What a branch tracks never changes by itself:** a push to another remote leaves it, unless the branch tracks nothing yet.
- **Branches and tags on the remote:** a branch's menu has "Push <branch> to origin"; a tag's menu has "Push tag" and "Delete tag on origin…"; a remote branch's menu has "Delete <branch> on <remote>…". Deleting asks first and names the command that pushes it back.

## Activity log (FF-48)

- **Progress:** branch and history operations pass Git's progress lines to the status bar while they run (for example "Checking out… Updating files: 45% (900/2000)"), at most every 150 ms. The automatic fetch stays quiet.

- **Where:** the sidebar's Workspace section has **Activity**; the palette has "Activity log". A red "n failed" badge counts failures since the log was last open.
- **What:** every operation the user starts, in every tab: fetch, pull, push; branch, tag and history operations; stashes; Local Changes actions.
- **List (left):** newest first, with a tick or cross, the title and repository, the result line, the time and the duration.
- **Detail (right):** each git command the operation ran (`$ git …`), with its exit code, its duration and what it printed. Errors are red.
- **Keys:** `↑`/`↓` move; `j`/`k`/Space scroll the detail; `Ctrl+C` copies the entry with its commands and output; `Esc` goes back to the history.
- **Privacy and memory:** the log lives in memory only, capped at 500 entries and 200 commands of 16 KB output each; nothing is written to disk.

## Branches in order (FF-36)

- **Fast-forward without a checkout:** in the menu of a branch that is only behind its upstream, and for all of them in the Branches header's menu. A branch with commits of its own, or one that a worktree has checked out, is not offered. The notice names the command that goes back.
- **Select stale branches** (Branches header's menu) picks the local branches that are merged into the default branch, here or on the remote, and those whose remote branch is gone.
  - It never picks the default branch, a long-lived one (`main`, `master`, `trunk`, `develop`, `development`, `dev`), one that is checked out in a worktree, or one that never got a commit.
  - The notice says how many are picked for which reason, with **Delete…** beside it. That asks first.
- **Deleting** keeps a branch only if it has commits that are on no other branch, whichever branch is checked out.

## Several commits at once, and merges (FF-37)

- **Pick:** `Ctrl+click` (`Cmd+click` on macOS) adds a commit or takes it out, `Shift+click` and `Shift+↑ ↓` pick a range. A commit's menu has **Add to the selection**. `Esc` or a plain click ends it. Stashes in the list can't be picked.
- Picked rows are filled and have an accent bar on the left; the list's header says "3 selected".
- **The menu** of a picked commit: cherry-pick all of them; compare two; copy the SHAs. When all of them are on the checked-out branch also revert, squash and drop.
- **Order:** cherry-picks go from the oldest to the newest, reverts the other way round.
- **Squash** and **Drop** open the interactive rebase plan with the commits prepared. It shows what will happen, and nothing happens before **Start rebase**. Squashed commits move next to the oldest of them.
- **Merge commits:** cherry-pick and revert ask which side is meant, and name the last commit of each. With several commits, a merge counts as what it brought in.
- **Commits that change nothing** (the branch has them already) are skipped, and the notice says how many.

## Comparing (FF-33)

- **Two commits:** pick both, or mark one in its menu and choose **Compare with …** on the other.
- **With the working tree:** in the menu of a commit, a branch, a remote branch or a tag. The files are as they are on disk, committed or not, new ones too. The comparison follows edits when the window gets the focus and after each operation.
- **The header** names both ends by their branch or tag, else by their commit, with **Swap** and **Close** (also `Esc`). Swap is not there for the working tree, which is always the newer side.
- **Everything in the pane is about the comparison** (FF-81): diffs, images before and after, and a file's menu with its patch and the diff tool.

## Undo in the history (FF-72)

- After a merge, rebase, cherry-pick, revert or reset the notice has an **Undo** button; `Ctrl+Z` in the history and the palette do the same. After an undo it says **Redo**.
- Undo covers the last operation, and only while the branch still is where that operation left it. Uncommitted changes stay; if they are in the way, nothing changes and the notice says what to do.
- What a hard reset threw away is not a commit and does not come back; the question before it says so.

## Interactive rebase (FF-37)

- **Open:** a commit's menu ("Interactive rebase <branch> from <sha>…"), `Ctrl+Shift+R` on the selected commit, or the palette. The plan holds that commit and everything above it up to HEAD, newest first like the history.
- **Per commit:** an action pill (a click, or a right click on the row, offers the others) or keys `p` pick, `r` reword (edit the subject in place, `Enter` keeps it; the description stays), `e` edit, `s` squash, `f` fixup, `d` drop. Squash and fixup fold into the commit below (older); dropped commits are struck through.
- **Order:** `Shift+K` / `Shift+J` or the arrows on the selected row.
- **Run:** `Ctrl+Enter` or **Start rebase**. The footer says why a plan cannot run (for example the oldest kept commit squashing into nothing).
- **Safety:**
  - ffwd keeps the current tip as `refs/ffwd/backup/rebase-i-<time>`;
  - uncommitted changes are stashed and restored (`--autostash`);
  - Git never opens an editor;
  - conflicts stop the rebase, and the Local Changes banner continues or aborts it;
  - ranges with merge commits are refused (history stays linear).
- **Edit** stops the rebase after that commit:
  - Local Changes opens with the commit's message and Amend on. The banner says "Editing abc1234 <subject> · 2 of 5". A message that was being written before comes back at the end.
  - **Continue** puts the staged changes and the message into the commit and goes on. Changes that are not staged are a question, since Git would refuse.
  - **Take apart** makes the commit's changes uncommitted, to be committed in parts. Continue refuses as long as nothing is committed again: with new files only, Git would go on and the commit would be gone. If only a part is committed again, Continue names the new files that would be left out, and asks.
  - **Push after the commit** waits: nothing is pushed in the middle of a rebase, nor because one goes on.
- **Other branches in between** show as chips on their commits. **Move part along** (`u`) lets them follow, also into the commit that theirs is folded into. It starts as Git's `rebase.updateRefs` says, else off. A branch that another worktree has checked out stays. Undo takes them back with the rest; one that has moved on since stays and is named.
- **At conflicts** the banner names the commit that has them, and which of how many it is.

## Submodules (FF-45, FF-54)

- **Sidebar:** a Submodules section lists each submodule by path, with "not set up", "moved" or "conflict" when it is not clean. Clicking one opens it in a new tab.
- **Submodule menu:** Open in a new tab, Update, Move…, Make the URL relative (or absolute), Add submodule…, Copy path, Copy URL.
- **Header menu:** Update all submodules, Make all URLs relative, Add submodule….
- **Add:** URL, then the folder (suggested from the URL).
  - When the URL is on the same host as this repository's remote, ffwd offers the relative URL (`../lib.git`), which keeps working for forks, mirrors and ssh or https clones.
  - Setting `submodules.relative_urls` (user or repository): `ask` (default), `always`, `never`.
- **Move:** `git mv`, so `.gitmodules`, the index and the checkout follow, and missing folders are created. It refuses while the submodule has uncommitted or unpushed work, or while `.gitmodules` has unstaged edits, and says which.
- **Relative and absolute URLs:** rewritten in `.gitmodules`, then `git submodule sync --recursive`. The `.gitmodules` change waits in Local Changes to be committed.

## Worktrees (FF-45)

- **Create:** "New worktree here…" in a commit's menu, "Open <branch> in a new worktree…" in the menu of a branch or remote branch, "New worktree…" in the menu of the Worktrees section or a worktree, and in the palette.
  - The dialog asks for the new branch (when it needs one) and the folder. ffwd suggests a folder next to the main worktree, named after both; it follows the branch name until you type your own.
  - The new worktree opens in a tab of its own. When Git refuses, the dialog stays open with the reason, and no half-made branch is left behind.
- **A branch is checked out in one place only.** In the menu of a branch that another worktree has, **Open its worktree <folder>** takes the place of Checkout, and a double click or a checkout opens that worktree's tab.
- **Remove:** alone, or with its branch. Git refuses a worktree with changes or untracked files, and a branch with commits of its own is always kept. The question says that ignored files (build output, a local `.env`) are deleted with the folder. Its tab closes. The worktree you are in is not offered: from inside, Git deletes the files and then fails.
- **Missing:** a worktree whose folder was deleted by hand is marked, since Git still counts its branch as checked out. **Forget it** removes the record and frees the branch.

## AI commit messages (FF-50)

- **Off by default.** Settings → General has **AI endpoint** (an OpenAI-compatible base URL such as `http://localhost:11434/v1` for Ollama), **AI model**, and **AI key variable**: the name of an environment variable that holds a key. The key itself is never stored in settings. All three can be set per repository.
- **Start:** **AI draft** next to Amend and Skip hooks in Local Changes, or the palette's "AI: Draft a commit message". With AI off, it says so and opens Settings.
- **Preview first:** the diff pane shows exactly what Send sends, and to which host and model. The header is green ("stays on this machine") for localhost and amber ("leaves this machine") otherwise.
  - The request holds the staged diff (cut at 24 KB) and the last 8 commit subjects for style.
  - Secret-looking files (`.env`, keys, certificates, credentials) appear by name only, never their content; the footer lists them.
- **Send** (or `Enter`) streams the reply in; **Stop** ends it.
- **Use this message** (or `Enter`) puts the subject and body into the message box to edit; nothing is committed automatically. **Try again** builds a fresh request; `Esc` closes.
- **Transport:** `http://` uses ffwd's own small client; `https://` uses the system `curl`, configured on stdin so the key is never on a command line. All of it runs on workers.

## Repositories and tabs (FF-44)

- **Clone:** the palette's "Clone repository…". First the URL, then the folder, suggested as the first `repos.roots` folder (else next to the current repository) plus the name Git would pick.
  - Progress shows in the status bar, and "Cancel the running clone" stops it.
  - A failed or cancelled clone removes only the folder it created.
  - The clone opens in a new tab.
- **New repository:** "Create a new repository…" with a suggested folder. The folder is created when missing; an existing repository there is just opened.
- **Tab menu** (right click a tab): Close, Close other tabs, Show in Explorer/Finder (or Open the folder), Open in terminal (Windows Terminal, else a console; Terminal on macOS; the desktop's terminal on Linux), Copy path. A middle click closes a tab.
- **Tab name and colour:** the tab menu has **Rename tab…** (an empty name shows the folder's again) and five colours (red, amber, green, blue, purple; **No colour** removes it). The colour shows as a dot at the tab's left. Both are kept with the session by repository path.

## History list (FF-33)

- **Title menu:** the list title ("All commits · n") opens a menu: **All commits**, **Current branch only**, and **Show stashes** (setting `history.stashes`, on by default).
- **Stash rows:** each stash is a row on its base commit, with a stash label; the index and untracked-files commits inside it never show. Its menu is the stash's (apply, pop, rename, drop, copy as patch), and the sidebar's stash jumps to it.

- **To push and to pull:** an amber ↑ before commits your branch has and its upstream lacks, a blue ↓ before commits the upstream has and your branch lacks.
- **Current branch only:** click the list title ("All commits · n") to show only HEAD's history ("Current branch · n", amber), and click again for all. The palette has the same toggle; each tab remembers its own.
- **Web link:** the commit menu has "Open on <host>" and "Copy web link" when the remote is on GitHub, GitLab, Bitbucket, Azure DevOps or a Gitea-style host.
- **Prefixes:** a conventional-commit prefix (`feat:`, `fix(ui)!:`; a short lowercase type, an optional scope without spaces) shows in semibold.

## Patches (FF-46)

- **Make:** the commit menu has "Copy as patch" and "Save as patch…" (`git format-patch`, with the message). The suggested file is `<sha>-<subject>.patch` in Downloads. The stash menu has "Copy as patch". The palette has "Copy unstaged changes as patch" and "Copy staged changes as patch".
- **Apply:** the palette's "Apply patch from the clipboard" or "Apply patch from a file…". ffwd checks the patch first (`git apply --check`), then asks, naming the files it changes. Only the working tree changes; nothing is staged or committed.
- **When it does not fit:** the dialog says why and offers "Apply with conflict markers" (`git apply --3way`), and the conflicts then show in Local Changes.
- Patches up to 32 MB; reading, writing and checking run on workers.

## Files and external tools (FF-47)

- **File menus** (right click a file in Local Changes, the Files view or a commit's file list): Open in editor, Open with the default app, Show in Explorer/Finder, Open in the diff tool (for a conflicted file: Resolve in the merge tool), Copy path, Copy full path.
- **Editor:** Settings → General → **Editor** (`tools.editor`), a command such as `code` or a full path, with quotes for spaces. Empty uses the default app.
  - Right-click a line in a commit's diff or the Local Changes diff for **Open in editor at line n** (the line in the new file; a removed line opens where it was) or **Copy line**.
  - The line is passed the way known editors expect: VS Code, Cursor and VSCodium `-g file:n`; Sublime Text, Zed and Helix `file:n`; JetBrains IDEs `--line n file`; Notepad++ `-nn file`; Vim, Neovim, Emacs and nano `+n file`; Kate `-l n file`. Other editors get the file only.
  - `{file}` and `{line}` in the command place them yourself, for example `myeditor --goto {file}:{line}`.
- **Diff and merge tools:** `git difftool` / `git mergetool`. Settings → General → **Merge tool** and **Diff tool** list the tools Git can start on this PC with their own window (from `git mergetool --tool-help`: installed and user-defined ones; terminal tools are left out, there is no terminal); **Git config** uses `merge.tool` / `diff.tool` (`tools.merge_tool`, `tools.diff_tool`). Without a tool, ffwd says how to choose one instead of starting a terminal tool. After the merge tool closes, Local Changes reloads.
- **Git program:** Settings → General → **Git program** (`git.path`) or the `FFWD_GIT` variable, chosen once at start, off the UI thread.

## Pull requests (FF-40)

- **Source:** the GitHub CLI (`gh`), signed in by the user; ffwd never sees a token. With a GitHub remote, ffwd lists the open pull requests (up to 50) on a worker after the refs load. A reload after a fetch lists them again. Setting `hosting.enabled = false` (or `FFWD_NO_HOSTING`) turns it off.
- **Sidebar:** a Pull requests section with "#<n> <title>", "draft" marked. Its menu: Check out as `pr/<n>` (fetches GitHub's `pull/<n>/head`, no `gh` needed), Open in the browser, Copy link, Copy branch name.
- **Create:** the section header's menu or the palette, "Create pull request on GitHub", runs `gh pr create --web`. GitHub's page opens with the repository's template. If the branch is not pushed yet, ffwd says so.
- **CI status** (FF-24): with the pull requests, ffwd reads the newest GitHub Actions runs (up to 100). A dot before a commit's SHA shows them, worst first: red failed, amber running, green passed. The commit menu opens the deciding run.

## Reflog (FF-43)

- **Where:** the sidebar's Workspace section has **Reflog**; the palette has "Reflog (recover lost commits)".
- **List:** every place HEAD has been, newest first: `HEAD@{n}`, the SHA, what moved HEAD ("commit: …", "reset: moving to …", "checkout: moving from …") and when. Commits on no loaded branch carry a red **lost** chip.
- **Menu** (`Enter` or right click): Create branch here… (brings a lost commit back), Show in history (when it is in the list), Check out (detached), Reset <branch> to here… (asks first, keeps a backup ref), Copy SHA.
- `↑`/`↓`/Page keys move; `Esc` goes back to the history. Up to 2,000 entries, read on a worker.

## Stashes (FF-38)

- **Save:** `Ctrl+Shift+S` (or the palette's "Stash changes") opens a dialog with an optional message. Untracked files are included by default; `Tab` toggles that.
- **Only some files:** **Stash this file…** or **Stash n files…** in the menu of a file in Local Changes. The stash holds exactly these files, staged and unstaged changes and new files alike; Git's own `git stash push -- <file>` would also put everything else that is staged into it. All other files stay as they are, staged or not. Not offered while there are conflicts, since Git cannot stash then.
- **Stash and re-apply:** when Git refuses a checkout, pull, merge, rebase, cherry-pick or revert because it would overwrite uncommitted changes, ffwd names the files and asks. Nothing has changed at that point.
  - **Stash and re-apply** stashes all changes, does it, and puts them back; what was staged stays staged. New files are only stashed when one of them is in the way.
  - **Stash only** leaves them in the stash.
  - **They no longer fit:** Git marks the conflicts and the stash is kept. A new file that the other side has as well is not overwritten; your own version stays in the stash.
  - **It does not work out:** when the operation fails for another reason, the changes go back to where they were. When it stops with conflicts, they wait in the stash, and once it is finished or aborted the status bar offers **Put them back**.
  - A squash merge is not offered this: it leaves staged changes of its own.
- **Sidebar menu** (right click or `Ctrl+.` on a stash):
  - **Apply** keeps the stash; **Pop** applies it, then drops it.
  - **Rename…** changes its message (the stash moves to the top).
  - **Drop…** asks first.
  - **Copy message**.
- **Safety:**
  - a drop keeps the stash commit under `refs/ffwd/backup/` and names the `git stash store` command that brings it back;
  - a rename stores the new entry before dropping the old one;
  - an apply or pop with conflicts keeps the stash and points to Local Changes.
- The sidebar shows each stash's list message, so a rename shows at once.

## Files (FF-51, FF-43)

- **Where:** the sidebar's Workspace section has **Files** below All Commits. It replaces history and details, like Local Changes.
- **Tree (left):** every tracked and untracked (not ignored) file of the working tree, folders first.
  - Changed files and the folders above them are coloured; files carry a letter (`M`, `D`, `U`) or "new".
  - A single top folder opens on the first look; the open folders and file survive a refresh.
- **Filter:** typing in the tree filters by path, showing matching files under their folders (at most 5,000). `Esc` clears it.
- **Right pane:** the open file with three tabs:
  - **Content:** line numbers and syntax colours.
  - **Blame:** per line, the commit that last changed it. Each commit run gets a band with SHA, author and age on its first line and the subject on its second.
  - **History:** the commits that changed the file, following renames. `Enter` or a double click shows the commit in the history.
- **At an older commit:** "Browse the files at <sha>" in a commit's menu, or "Show the file", "Blame it" and "Its history" at this commit in the menu of a file: in a commit's file list, in the tree, and on a row of the History tab, which knows the name the file had then.
  - A strip across the top names the commit, with **Back to the working tree**. The sidebar's **Files** leads there, too.
  - **Blame:** a click on the commit beside a line opens its menu: **Blame before this change** (the parent commit, under the file's name there, at about the same line), the file at that commit, the commit in the history, its SHA and subject.
  - **Back and forward** through the places looked at: the arrows at the right end of the tabs, shown when there is somewhere to go, or `Backspace` or `[` and `]`.
- **The working tree moves on:** an open file is read again when the window gets the focus back and after every operation, together with its blame or history. The old text stays until the new one is there, at the same place.
- **Keys:** `↑`/`↓` move; `→`/`←` open and close folders (`←` on a file goes to its folder); `Enter` opens; `Tab` switches between tree and pane; `c`, `b`, `h` (or `1`, `2`, `3`) pick the tab; `[` and `]` go back and forward.
- **Speed:** the tree, content, blame and history load on workers. Content stops at 4 MB, the tree at 300,000 files, and only visible rows paint.

## Small windows and large text (FF-83)

Everything stays reachable by mouse, down to the smallest window (720 x 420) and with the text at 140 %. A test lays out every demo screen at several sizes, also with the panes dragged narrow, and checks each click target: inside the window, inside its pane, and not under another one. On Windows it does so with a wider font as well, since the fonts of other systems are wider.

- **Toolbar:** when it gets tight, the buttons lose their labels first (what runs keeps its own), then a long branch name loses its middle, then the search field shrinks to its icon.
- **Conflict resolver:** the buttons say less in steps ("Ours · main (o)", "Ours (o)", "Ours"), and the file's name gets a row of its own.
- **Files:** the tabs lose their keys, and the path keeps both ends.
- **Commit box:** in a narrow column one of **Skip hooks** and **Push** shows: skipping when it is on, since the button says that it pushes. Both are always in the **…** menu, too.
- **Settings:** the sections move with the chosen one.
- **Dialogs:** as wide as their buttons need, which wrap to a second row in a narrow window.

## Conflicts (FF-42)

- **Banner:** while a merge, rebase, cherry-pick or revert is stopped, an amber banner at the top of Local Changes names it and counts the conflicted files.
  - **Continue** becomes available once no file is conflicted.
  - **Abort…** asks first, naming what is thrown away.
- **Resolver:** selecting a conflicted file (letter U) shows its conflicts in place of the diff.
  - Every conflict has buttons: **Ours · HEAD**, **Theirs · branch**, **Both**, **Both, theirs first**.
  - The chosen result replaces the two sides in the view; clicking the choice again undoes it.
  - Unchanged text between conflicts folds into "⋯ n unchanged lines".
- **Whole file:** **Take ours** or **Take theirs**, and **Save and mark resolved** once every conflict has a choice.
- **Keys:** `o`, `t`, `b`, `B` choose for the current conflict and move to the next unresolved one; `↑`/`↓` move between conflicts; `Enter` saves.
- **Safety:** Space on a conflicted file never stages it, because that would mark the markers themselves as the resolution. Git never opens an editor (`GIT_EDITOR=true`), so Continue cannot hang.
- **All files at once:** with two or more conflicted files the banner adds **All ours…** and **All theirs…**. They ask first, naming the files, then take that side for each file and mark them resolved; Abort still gets everything back.
- **By hand:** `e` opens the current conflict as text: its chosen side, or ours then theirs. Type freely (`Enter` makes a new line); `Ctrl+Enter` keeps the edit and the conflict counts as resolved; `Esc` cancels. A later choice replaces the edit, and `e` edits it again. The resolver keys also work while the conflicted file is selected in the list.

## Diff viewer (FF-41)

- **Diff bar** of a commit's file: a **Unified** | **Split** switch, the same as in Local Changes, and **Whitespace shown** or **ignored**. The context (3 lines, 10 lines, whole file) is in the **…** menu and on `c`; when it isn't 3 lines, the bar shows it as a chosen segment, and a click goes back to 3 lines. The **…** menu also wraps long lines (unified view; a wrapped line takes several rows, colours and highlights carry over), shows whitespace characters (`·` for a space, `→` for a tab, dimmed) sets the tab width (2, 4 or 8; tabs go to the next stop) and the code text size (10 to 16 pt, for diffs and the file viewer). The choices are remembered (`[diff]` in settings.toml).
  - In the diff, `s` switches the layout, `c` cycles the context and `w` toggles whitespace.
  - Local Changes keeps Git's own patch (3 lines, whitespace shown), so that hunk and line staging always apply exactly.
- **Syntax colours:** about 25 language families by file extension: keywords, type names, strings, numbers and comments, including block comments across lines. The colours are muted and stay readable on the added and deleted backgrounds.
- **Word highlights:** in a changed line paired with the line it replaces, the changed part gets a stronger background. A line that changed for the most part gets none.
- **Side by side:** each deletion sits next to the addition that replaces it. Lines with no partner leave the other side empty.
- **Speed:** only visible lines are tokenized; the pairing and comment state are computed once per diff.
- **Next and previous change:** `n` and `p` in the diff jump between blocks of changes (unified or side by side), with three lines of context above; past the last one the status bar says so.
- **Images:** a changed PNG shows before and after side by side on a checkerboard, each with its pixel size and file size (enlarged at most 2x, large ones shrunk on decoding). A new or deleted image says so on its side.
- **Overview strip:** a slim strip on the diff's right edge marks every change (green added, red removed, amber both) and shades the visible part. A click jumps there.

## Find bar (FF-34)

`Ctrl+F` (or *Search commits…* in `Ctrl+K`) turns the list header into a find bar.

- **Fields:** Message, Author, SHA, Content and Path. `Tab` switches between them, or click a chip.
  - Message and author search as you type (literal text, case-insensitive).
  - SHA matches prefixes in the loaded history without calling Git.
  - Content (`git log -S`) and Path (any part of a path) search on `Enter`, because they read every commit.
- **Scope:** the search covers the history the list shows: all branches, or only the current branch (the list header's scope). Switching the scope keeps the bar open and runs the search again.
- **Results:** they stream in from a worker, and a newer search stops the older one at once.
  - Commits that don't match are dimmed; matches are marked in amber on the scroll track.
  - The first match is selected, and the bar counts "n of m".
  - **Matching files:** for content and path searches, the selected commit's file list marks the files that matched with an accent bar, its header adds "· n MATCHES", and the first matching file opens instead of the first file. Git's own `-S` and pathspec filtering decides which files matched; at most 1,000 files per commit and 200,000 per search are kept.
- **Keys:** `Enter`/`↓` go to the next match, `↑` to the previous; `Esc` closes the bar. Clicking the list gives it the keyboard back; `Ctrl+F` returns to the bar.
- **Recent queries:** Enter and Esc remember the query (the last 10, kept in the session). In the empty field `↑` walks back through them and `↓` forward; past the newest the field is empty again.

**Find in the diff:** `Ctrl+F` with the diff focused puts a find field in the diff's bar, in place of the file name.
- Literal text, case-insensitive, searched as you type. Every match is tinted amber, the current one stronger, and the bar counts "n of m".
- `Enter`/`↓` go to the next match and `↑` to the previous one, scrolling the diff to it (wrapping at the ends); `Esc` closes the field.
- The query stays when another file or commit is shown, and the new diff is searched at once from the top of the view.
- The diff is in memory and capped (20,000 lines), so the search runs on the UI thread and only when the query or the diff changes.

## Branches, tags and history operations (FF-36, FF-37)

- **Commit menu:** right-click a commit, or press `Ctrl+.`, for:
  - check out its branches, or the commit itself (detached);
  - create a branch or tag here;
  - merge it or rebase onto it;
  - cherry-pick, revert;
  - reset the current branch to it;
  - copy the SHA or subject.
- **Ref menu:** right-click a branch, remote branch or tag in the sidebar to check it out (a remote branch gets a local tracking branch), merge it, rebase onto it, create a branch from it, rename or delete it, or copy its name.
- **Double click** a branch in the sidebar, or a commit row carrying a branch, to check it out.
- **Shortcuts:** `Ctrl+B` creates a branch at the selected commit; `Ctrl+Shift+G` creates a tag.
- **A new tag** (FF-36) is one dialog: the name, an optional message of several lines, and **Sign it with your GPG or SSH key**.
  - Without a message it is a lightweight tag; `Enter` in the name is enough. With one it is an annotated tag, and `Ctrl+Enter` creates it. `Tab` goes through the fields.
  - Signing starts on when Git's `tag.gpgSign` is on, and needs a message. It uses whatever Git is set up with (`gpg.format`). When it fails, the dialog stays open and shows the signing program's reason, not "gpg failed to sign the data".
  - **Show the message of v1.2.0** in the menu of an annotated tag: its message, who tagged it and when, and what Git says about the signature.
- **Git never opens an editor from ffwd** (FF-78): nobody would see it, and the operation would never end.
- **Name prompt:** errors (an invalid or existing name) show in place.
- **Choice dialog:** says what an operation does before it runs:
  - merge: default, fast-forward only, always a merge commit, or squash;
  - rebase: the old tip is kept as `refs/ffwd/backup/…`;
  - reset: soft, mixed or hard, with a backup first;
  - delete: with the restore command.
  - Deleting an unmerged branch asks a second time, naming its tip. `Enter` runs the highlighted button; `Esc` cancels.
  - **As wide as its buttons need** (FF-82). In a window that is too narrow for one row of them, they take two.
- **Conflicts are said beforehand:**
  - The merge and the rebase dialog have a line for it: "No conflicts", "No conflicts: main only moves ahead by 3 commits", "Nothing to do", or the files in amber. When several commits are replayed, a second line names the one it stops at.
  - A cherry-pick or a revert has no dialog. It just runs, unless it would stop: then ffwd asks first, and nothing has changed yet. The same goes for a dialog that was confirmed before the answer was there.
  - It is a trial merge in memory on a worker, usually done in less than a tenth of a second. Room for the line is there from the start, so nothing jumps. After 150 ms it says that it is checking; after 8 seconds it gives up.
- **Conflicts that happen** stop the operation and say how to abort it. Local Changes helps to resolve them (FF-42).

## Finding what broke something (FF-37)

- **Start:** **Find what broke since this version…** in the menu of a commit that still works; with two commits picked, **Find what broke between the two…**; or "Bisect" in the palette, from the selected commit.
- **The strip above the history** asks one thing: "Is this version good?", with **Good**, **Bad** and **Skip**. Beside it are the version and how much is left ("6 suspects, about 3 tests").
- **In the list** the answers are marked on their commits (green, red, grey), the version to test says "testing" and is selected, and commits that are ruled out step back. The bad version is in the list even when it shows the current branch only.
- **Any commit** can be marked from its menu, also one that was marked before.
- **Found:** the commit is selected, so its details and diff are there at once. **End** goes back to the branch where it started. Ending it earlier asks, since the answers are forgotten.
- **Changes in the way** of the next version are the usual question (stash them or not). The answer that was given counts either way.
- It is Git's own bisect: one that a terminal started shows up here, and the other way round, also with other words for good and bad.

## Settings

The gear in the top bar (or `Ctrl+,`) opens Settings as a page of its own: the whole window below the top bar. Changes save at once; the file keeps your comments.

- **Sidebar:** sections in two groups. General: Appearance (theme: System, Dark, Light; commit details), Updates, Repositories, Git (name and email for every repository and for the open one, the Git program and its version, credential helper, certificate checks, CA file, TLS backend: Git's own settings, read and written on a worker), Tools (editor, merge and diff tools), Remotes, AI, Advanced, About (version, licence, third-party licences, source). **Check for updates** answers under its button and Settings stays open. Path rows have **Browse…** (the system's picker). Agents (experimental): Agent, Sandbox, Access, Scripts & limits. `Ctrl+Tab` goes to the next section.
- **Cards:** each section has a heading, a sentence on what it is for, and a card of rows. Every row has its label, a full description (up to three lines, never cut mid-word) and its control on the right.
- **Controls:** on/off settings are switches with their state written next to them; long lists (agent, sandbox, WSL distribution, merge and diff tools, fetch interval) are dropdowns with readable names; only two or three short choices are segmented; text settings are fields.
- **Search:** the field at the top, or just typing, finds any setting across every section; `Esc` clears it.
- **Scope (agent sections):** **Applies to: all repositories ▾** in the header switches to the open repository's own values. A row set for this repository says "Set for <repo>" with **Reset**; seen from all repositories, it says "<repo> has its own value" with **Show it**.
- **Status (agent sections):** a box says what is in effect for the open repository (on or off, the tool, the sandbox, and why it cannot run). When agents are off it has a **Turn on** button.
- **Done** (or `Esc`) closes Settings.

## Agents page (experimental)

**Agents** in the sidebar's Workspace section (shown when agents are on, with a badge such as "2 running" or "1 to review"), `Ctrl+Shift+A`, or *Agents (experimental)…* in `Ctrl+K` opens the agents page of the current repository: the whole window below the top bar. It is off by default and labelled EXPERIMENTAL. All settings are listed in [AGENTS-EXPERIMENTAL.md](AGENTS-EXPERIMENTAL.md).

- **Header:** a chip says what runs and where (the tool, the sandbox, the network, or why it cannot run); a click opens the agent settings. **Done** (or `Esc`) closes the page.
- **Composer (left, top):** the task field, the agent for this task (the configured one, or any built-in one), **Terminal** (the tool's CLI in a terminal window: in a new worktree or here, sandboxed or not) and **Start** (or `Enter`).
- **Runs (left):** cards grouped as Running, To review, Failed and Finished. A card shows the title, the phase or status with its age, and the live last output line or the change summary; a dot marks a result you have not seen.
- **The selected run (right):** title, a status pill, branch and base, when and in which sandbox, the result in a sentence, and the actions that fit its state, the main one first:
  - running: **Cancel run**, Open folder, Open log;
  - to review: **Review changes** (the branch against its base, in the history's compare), Merge…, Continue in terminal, Run again, Discard…;
  - merged: Show branch, Run again, Discard…;
  - failed or stopped: **Run again** (the task back in the composer), Open log, Open terminal here, Discard….
- **Output / Details:** the live log (`PageUp`/`PageDown` or the wheel scroll it), or the run's facts (task, branch, base, worktree, sandbox, times, commits, changes, result).
- **Confirmation:** Merge and Discard ask in place and name exactly what happens. `Enter` confirms; `Esc` keeps the run.
- **Empty page:** how it works in three steps and example tasks that fill the composer; when agents are off, **Turn on** and **Agent settings**.
- **Keys:** `↑ ↓` select a run, `Enter` or `r` reviews, `m` merges, `d` discards, `c` cancels, `t` opens a terminal in its worktree, `o` opens the folder, `l` the log; typing starts a new task.
- **Tab badge:** a dot after the tab's name. Accent while an agent runs; green or red when a run ended and you have not opened the page since.

## Repository tabs

One tab per repository under the top bar, from the second repository on. With one repository there is no tab strip: the top bar names it, a click there opens another, and a right click has the tab menu.
- Click a tab to switch; × or a middle click closes it; `+` opens another repository.
- **Open repository** (`Ctrl+O`, `Ctrl+T`, `+` or a click on the repository name): a picker listing recent repositories first, then repositories found next to the open ones (and in `repos.roots` in `settings.toml`, `;`-separated). Typing a folder path opens it directly.
- Each tab keeps its own history, selection and loaders. Background tabs collect their updates and apply them when shown; saved tabs from the last session load only when first shown.
- The open tabs and the active one are restored on the next start (`%APPDATA%\ffwd\state.toml`).

## Top bar actions

- **Fetch / Pull / Push** run `git` on a worker with the user's own config and credential helper. The button reads "Fetching…" while it runs, the status bar shows git's progress line and then the result; the history reloads and keeps the selected commit. Push of a branch without an upstream pushes to `origin` and sets it.
- **AI** opens the AI commands; until an endpoint is configured they say how to set one.
- **Stash** opens the stash dialog (also `Ctrl+Shift+S`).
- Fetch, Pull, Push and Stash carry icons; so do context-menu items (chosen from the action) and ref chips (branch, remote, tag, HEAD).
- Commands in `Ctrl+K` that are not built yet are marked **planned**.

## Interaction (keyboard first, never keyboard only)

Every shortcut has a clickable twin (owner, 2026-11-14):
- **Install update:** a button in the status bar next to the update notice (`Ctrl+Shift+U`).
- **Discard and undo:** *Discard changes…* in the Local Changes file menu, then **Discard** in the status bar (Delete twice). After a discard, **Undo** in the status bar (`Ctrl+Z`).
- **Local Changes file menu:** *Stage* / *Unstage* (Space) and *Add to .gitignore* (`I`).
- **History header:** **Find** (`Ctrl+F`).
- **Diff bar:** previous and next change (`p`, `n`) and find in the diff (`Ctrl+F` with the diff focused).


| Key | Action |
|---|---|
| `↑ ↓` / `j k` | Move the selection (history, files) or scroll (diff) |
| `PgUp PgDn Home End` | Page through the focused pane |
| `Tab` / `Shift+Tab` | Move focus: history → files → diff |
| `Enter` | Move focus into the next pane |
| `Esc` | Back to the history |
| `Ctrl+K` / `Ctrl+P` / `/` | Palette: jump to a branch, tag or SHA, or run a command |
| `Ctrl+O` / `Ctrl+T` | Open a repository in a tab |
| `Ctrl+,` | Settings |
| `Ctrl+Shift+A` | Agents panel (experimental) |
| `Space` / `Enter` (Local Changes) | Stage or unstage the selected file |
| `Ctrl+Enter` | Commit (Local Changes) |
| `Ctrl+.` / right click | Actions for the selected commit or ref |
| `Space` (history) | The large view: the selected commit's details and diff fill the main area (also the diff bar's expand button; `Esc` returns) |
| `Ctrl+F` | Find bar: search commits; with the diff focused, find in the diff |
| `Ctrl+B` / `Ctrl+Shift+G` | Create a branch / tag at the selected commit |
| `Ctrl+A`, `Shift+↑ ↓`, `Ctrl+click`, `Shift+click` | Pick several files in Local Changes, or several commits in the history (not `Ctrl+A`) |
| `Ctrl+A` `Ctrl+C` `Ctrl+V` `Ctrl+X` `Ctrl+Backspace` `← →` `Home End` | Text editing in the palette and settings fields |
| `Ctrl+W` / `Ctrl+Shift+T` | Close the tab / reopen the last closed one |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` / `Ctrl+1…9` | Next, previous, n-th tab (9 = last) |
| `Ctrl+Shift+F` / `L` / `K` | Fetch / Pull / Push |
| `Ctrl+Shift+U` | Install a found update |

Mouse: click to select rows and files, click a sidebar ref to jump to its commit, and use the wheel over the history or the diff.

Planned M1 keys follow common Git-client conventions (for example `Ctrl+Shift+G` for create tag, `Ctrl+Shift+T` to restore a tab, `Ctrl+↑/↓` for hunk navigation), so that switching costs nothing.

## Visual language

- **Graphite and amber** (FF-30, `crates/ffwd-app/src/theme.rs`).
  - Neutral greys carry everything. Dark: content `#1B1C1F`, chrome `#232428`, fields `#17181A`. Light: content `#FFFFFF`, chrome `#F4F4F6`.
  - Depth comes from value steps, never from shadows, blur or gradients. That keeps remote sessions cheap and the screen calm.
- **One accent:** amber `#E8A33E`. It marks only what is active or primary: focus, HEAD, the one filled button and the logo. Toolbar buttons have no box at rest; the pointer brings a soft fill.
  - Graph lanes use ten hues at one muted saturation.
  - The graph column is as wide as the lanes of the rows on screen (at most ten), so a long-lived branch further down does not push every message to the right; when scrolling changes that width, the list repaints instead of copying pixels.
  - Ref chips and diff colours are tinted, never neon.
- **Text contrast:** four steps, measured against the content surface (dark theme).
  - `#D9DBE0` for primary text, 12.3:1.
  - `#B4B8C0` for secondary text, 8.6:1.
  - `#9196A0` for metadata, 5.7:1.
  - `#777C86` only for placeholders and hints, 4.1:1.
  - Near-white on near-black (15:1 and more) glares and was reported as hurting the eyes twice. To make something stand out, quieten what is around it; do not brighten the text.
- **Type:** Inter for the UI and Cascadia Mono for SHAs and diffs, falling back to the system fonts.
  - Sizes in the code are design sizes; the type scale (`TYPE_SCALE`, 1.08) applies to all of them.
  - The smallest text on screen is about 12 px.
  - Glyph coverage gets a gamma boost so light text on dark keeps its weight.
  - Glyphs start at thirds of a pixel (FF-68). Rounded to whole pixels, the gaps between letters are uneven, which no colour can make up for. Coverage stays greyscale: no colour fringes, also over remote desktop.
- **Feedback everywhere** (`ui_hover.rs`). Every clickable thing answers the pointer in the next frame:
  - rows and list entries get a hover fill;
  - buttons, fields and segments brighten their fill and border, and darken while pressed;
  - the cursor turns into a hand over buttons and an I-beam over fields.

  Only the element that changed is repainted.
- **Modal panels** (Settings, Agents) dim what is behind them. In remote sessions they don't, because dimming would be translucency.
- **One logo:** the same mark everywhere: the top bar, the window icon, the installer icon (`--icon-png`) and the README. It is a commit, its branch line and two fast-forward triangles, dark on a flat amber tile, drawn by `icon.rs` and `assets/logo/*.svg`.
- **Density:** 25 px history and sidebar rows at 100 %, scaled by the OS DPI factor.
- **No motion.** There are no animations. In local sessions, smooth scrolling may come later as an option, driven only while a scroll is running.

## Next design steps

1. Local Changes, next steps: a combined list, drag-and-drop staging, and an AI draft of the commit message.
2. Side-by-side diff with token highlights.
3. Interactive rebase as an editable list in the history pane.
4. A light theme, with theme files in the Kwil format.
