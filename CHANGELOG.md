# Changelog

## Unreleased

- **Change a commit in the middle of a branch:** choose **Stop there to change it** in the interactive rebase. Local Changes opens with the commit's message; Continue puts your changes into it. **Take apart** splits a commit into several.
- **Branches in between move along** with an interactive rebase, when you switch that on. One undo takes all of them back.
- **The rebase plan** offers what can happen to a commit as a menu.
- **At a conflict in a rebase** the banner names the commit that has it, and which of how many it is.
- **Fix, continuing a rebase also pushed** when **Push** was ticked in the commit box.
- **Fix, several conflicts in a narrow Local Changes column:** with some fonts **Continue** stuck out of it. **All ours** and **All theirs** have a row of their own there.

## 0.2.0-beta.15

Fixes for bugs that could cost work, and much of what was missing for daily use: several files and commits at once, stashing what is in the way, worktrees, conflicts said beforehand, and a bisect. **Please update from any earlier beta.**

**Fixes that protect your work**

- **Lines of a commit message that start with `#` were deleted** without a word, such as "#12: fix the toolbar" or "#13 is fixed, too". Every line is kept now. If a message lost lines: `Ctrl+R` in Local Changes brings back the full text, and Amend puts it into the last commit.
- **Rewording a commit deleted its description** in the interactive rebase: only the subject was kept. Pressing `r` and `Enter` on a commit was enough. If it happened to you: the old branch tip is under `refs/ffwd/backup/`.
- **File names with `[ ]`, `*` or `?`:** staging, unstaging or discarding `[id].tsx` also hit files such as `i.tsx` and `d.tsx`, and those had no backup for undo.
- **Undo of a discard** brings back the exact bytes (with `core.autocrlf` it changed Windows line endings, and a Git LFS file would have come back as its pointer). It never overwrites work done since, and it also undoes the discard of a deleted file.
- **Staging a part of a file that changed meanwhile:** ffwd staged whatever stood at that place by then. It now stages only what was shown, or nothing.
- **Removing the worktree you are in** deleted its files and then failed. It is no longer offered there. The question also says that ignored files, such as a local `.env`, are deleted with the folder.

**Merge, rebase and history**

- **Conflicts are said before they happen:** the merge and rebase dialogs show whether it will conflict, in which files and at which commit. A cherry-pick or revert that would stop asks first. Needs Git 2.40, or 2.45 for several commits.
- **Find the commit that broke something** (bisect): choose **Find what broke since this version…** in the menu of a commit that still works, then answer Good or Bad for each version ffwd checks out. The history marks your answers and dims what is ruled out.
- **Several commits at once:** pick them with `Ctrl+click`, `Shift+click`, `Shift+↑ ↓` or the right-click menu, then cherry-pick, revert, squash or drop them. Squash and drop open the interactive rebase with everything prepared.
- **Cherry-pick and revert merge commits:** ffwd asks which side is meant. Commits that the branch has already are skipped instead of stopping halfway.
- **Compare with the working tree:** in the menu of a commit, a branch or a tag. It shows everything that differs from your files as they are now, new files included, and follows your edits.
- **The window no longer goes blank after an operation:** the history, branches, details and diff stay until the new ones are read, the list stays where you were reading, and an open search or the reflog stays too.
- **Fix, the interactive rebase did not react to the mouse:** a click on a commit's action or on its arrows only selected the row, so the plan could only be changed by keyboard.
- **Fix, a comparison mixed in the selected commit:** copying a file's patch, opening the diff tool and images used that commit instead of the two that were compared, and so did the author and date in the header.
- **Fix, a stopped merge or rebase** that was started from the history did not show in the sidebar, and neither did one that was already there when the repository was opened. A pull that stops with conflicts now shows them at once.
- **Fix, rewording after a conflict:** continuing the rebase failed with "could not read log file".
- **Fix, the selected commit after opening a repository** was sometimes the newest one of any branch instead of the one that is checked out.

**Local changes and commits**

- **Several files at once:** `Ctrl+click`, `Shift+click`, `Shift+↑ ↓` or `Ctrl+A`, or the file's right-click menu. Then stage, unstage, discard or stash all of them.
- **Discard a hunk or single lines:** the bin in a hunk's header, **Discard…** beside **Stage N lines**, `Delete` in the diff, or a right click. It asks first and says what goes and what comes back; `Ctrl+Z` undoes it.
- **Changes in the way of a checkout or pull:** ffwd names the files and offers to stash the changes, go ahead and put them back, staged ones as staged. Also for merge, rebase, cherry-pick and revert. Before, it only said that it failed.
- **Stash only some files:** **Stash this file…** or **Stash n files…** in the right-click menu. The stash holds exactly these files, and everything else stays, also what is staged.
- **Co-authors and signing off:** in the new **…** menu of the commit box. Co-authors are suggested from the history; signing off is remembered for each repository. Both show as chips before you commit.
- **Commit templates** (`commit.template`) fill the message, without their comment lines. **Recent messages** have a list with a search, too.
- **The description field** starts with three lines and grows with the text. It used to show only one.
- **Fix, staging many files on Windows:** with a few hundred long paths, **Stage all** failed with "The filename or extension is too long".
- **Fix, unstaging a renamed file** left the deletion of the old name staged.
- **Discarding and restoring many files** takes a few Git processes in all instead of several for each file.

**Branches, tags, remotes and worktrees**

- **Fast-forward branches without checking them out**, one from its menu or all of them from the menu of the Branches header.
- **Select stale branches** in the same menu: those merged into the default branch or deleted on the remote, with a **Delete…** button that asks first.
- **Push to another name** or **to all remotes**, from the menu of a branch or of the Push button.
- **Create worktrees:** from a commit, a branch or a remote branch, or with "New worktree…" in the palette. The new worktree opens in its own tab. A branch that another worktree has checked out opens that worktree instead of failing.
- **Remove a worktree with its branch**, and forget one whose folder is gone (it kept its branch from being checked out).
- **Tags with a message, and signed tags:** the dialog for a new tag has a message and a switch for signing (GPG or SSH, as your Git is set up). A tag's right-click menu shows its message, who made it and whether the signature is good.
- **Fix, pushing a branch that tracks one of another name** (such as `fix`, created from `origin/main`) only failed. ffwd now asks whether it becomes a branch of its own or goes to the one it tracks.
- **Fix, the first push** failed when the only remote is not called `origin`. Without any remote, Push now offers to add one.
- **Fix, pushing to a second remote** from a branch's menu made the branch track that remote, so the next pull came from there.
- **Fix, deleting a merged branch** was refused with "commits that are on no other branch" while another branch was checked out.
- **Fix, replacing the remote branch** after a rebase failed when a tag has the same name as the branch.
- **Fix, creating a tag never ended** when Git's `tag.gpgSign` was on: Git waited for an editor that nobody could see. Git commands that ffwd starts no longer open one.

**Files and blame**

- **Files at an older commit:** browse all files of a commit, or show one file, its blame or its history as they were then, from the right-click menu of a commit, a file or a row in a file's history.
- **Blame before a change:** click the commit beside a blamed line to see the file as it was before, also through renames. Arrows (or `[` and `]`) go back and forward.
- **Fix, Files kept showing old text** after an open file was saved in an editor. The file, its blame and its history now follow.
- **Fix, blame of a new file** said "Blame is loading…" forever.

**The window**

- **Fix, small windows and large text:** the conflict resolver's buttons ran out of the window, the search field covered Stash and Fetch, the lower sections of Settings could not be reached, the tabs in Files were cut, and in a narrow column the **…** menu of the commit box was hidden. The resolver's buttons did so at 1280 x 800 with the text at 140 %, too.
- **Fix, the Merge button was cut off** in the merge dialog.
- **Fix, a long branch name** pushed the search field over the buttons beside it. It keeps its beginning and end now.
- **Faster text:** each letter is rasterised once instead of once per sub-pixel position, and drawn without a clip check per pixel. The first paint and every later one are as fast as in 0.2.0-beta.13 again.

## 0.2.0-beta.14

A serious staging fix, a window that is easier to look at, and two dead ends closed: pushing a rewritten branch, and undo. **Please update from any earlier beta.**

- **Fix, staging the wrong hunk:** in Local Changes, hovering the second (or a later) hunk's **Stage hunk** button and clicking it staged the first hunk instead. Buttons now always act on the hunk they belong to; the same goes for **Unstage hunk**, side by side, and the conflict resolver, where hovering one conflict's buttons made the others stop answering.
- **Push a rewritten branch:** after an amend, a rebase or a reset, a refused push now asks whether to replace the remote branch and names the commits that go. It only goes through while the remote still has exactly those commits. Commits somebody else pushed are never replaced; ffwd offers to pull them in. Also in the Push button's right-click menu.
- **Undo and redo in the history:** a button after every merge, rebase, cherry-pick, revert and reset, and `Ctrl+Z`. Uncommitted changes are kept.

**Easier to look at**

- **Text is evenly spaced:** letters sit at thirds of a pixel instead of being rounded to whole ones, which had made the gaps between them uneven in all of ffwd.
- **Calmer colours, clearer steps:** softer text on a slightly lighter dark theme (the last releases had gone back to near-white on near-black), a white light theme, and two surfaces, chrome and content, instead of six with lines around them.
- **History:** every subject starts at the same place, with branches and tags after it. Dates are short ("yesterday", "27 Nov"). In a narrow list the SHA and then the author make room for the subject.
- **Commit details:** who and when follow the subject, and the whole description can be read: a long one scrolls. The file list scrolls with the wheel.
- **Sidebar:** the branch you are on comes first, a folder with one branch is one row, and Files, Activity, Reflog and Agents carry their names.
- **Less around it:** no tab strip while one repository is open (its name in the top bar opens another; a right click there has the tab menu), and no empty status bar.
- **One filled button per view** for its main action. Commit is off while a merge still has conflicts, since Git refuses it.
- **Local Changes** has the same Unified | Split switch as the history.

**Also fixed**

- **Hidden history:** a right click or a key in Files, Activity, Reflog or an interactive rebase no longer acts on the commit list behind it (it could open the menu of a commit you did not see, move its selection, or open a search bar nobody could see). `End` in a file goes to its end.
- **Stale parts of the window:** the commit count in the sidebar follows the history while it loads, a stopped merge or rebase shows in the sidebar at once, the diff's title follows the selected file in Local Changes, the tabs in Files stay clickable after the pointer moved over the tree, and scrolling behind the open palette no longer smears it.
- **Dialogs** are as tall as their text.
- **Command palette:** entries that only said they were not built yet are gone.
- **Dependencies:** Rust 1.101.0 and every library at its latest stable version that has been out for at least three days.

## 0.2.0-beta.13

Restored comfortable typography and chrome sizing on high-DPI displays, added a user UI scale setting, and persisted window size and maximized state across restarts.

- **Restored default scale & readability:** raised default `type_scale` from `0.92` back to `1.04`, restored comfortable commit list, details header, ref chip, sidebar and toolbar text sizes, and brought bar/row heights back up (`top_bar_h` 44 px, `tab_bar_h` 30 px, `row_h` / `side_row_h` 25 px, `status_bar_h` 24 px).
- **UI scale setting & zoom shortcuts:** Settings → Appearance → **UI scale** (`90%`, `100%`, `110%`, `125%`, `140%`) and `Ctrl+=` / `Ctrl+-` / `Ctrl+0` scale text, icons and chrome uniformly on top of the display's DPI.
- **Persistent window size & larger first-run default:** ffwd now remembers its logical window size and maximized state in `state.toml`, and picks a monitor-proportioned default (~78% × 80% of the primary screen, clamped cleanly) on first launch instead of always opening at 1440×900.
- **DPI & startup polish:** synced the pre-font startup chrome placeholder to active metrics so bars no longer jump on first paint, kept the drawing surface sized if the client area changes before first paint, and dropped cached glyphs from prior scale factors when DPI or UI scale changes.

## 0.2.0-beta.12

Cleaner contrast, a calmer layout, and a fix for sidebar view selection across tab switches and reloads.

- **Fix, view pre-selection:** switching repository tabs or reloading after a fetch, pull or push no longer resets the sidebar highlight back to All Commits while Local Changes, Files, Activity or Reflog is open.
- **Higher contrast, less visual clutter:** deeper dark canvas with distinct sidebar, toolbar, tab strip and details surfaces, crisper text contrast for metadata and controls, tighter default typography scale, steady single-weight commit subjects, unified ref chips with coloured icons (HEAD stays accented), desaturated author avatars, and a 55/45 History-to-Details split.
- **Decluttered sidebar & secondary views:** default List sidebar keeps Local Changes and All Commits at the top and tucks Files, Activity, Reflog and Agents into a compact footer strip; softer commit-box inputs, clearer checkboxes, non-overlapping conflict headers, and calmer diff bars.
- **UI iteration tooling:** offline `--demo` mode, multi-screen `--snapshot-ui`, `--audit` (contrast, overlap and partial-paint checks), live `--tokens` / `--dump-tokens`, persistent `--serve` renderer, and `dev-ui` build profile.

## 0.2.0-beta.11

ffwd is on crates.io: `cargo install --locked ffwd@0.2.0-beta.11` builds it from source.

- **crates.io:** ffwd and its crates are published there. All six crates package and build from their packed sources, checked in CI on every change. `ffwd-render` has its own SemVer version (0.1.0), so other projects can depend on it.
- **Updates for cargo installs:** a copy built with `cargo install` names the `cargo install` command for a new version instead of the release page.

## 0.2.0-beta.10

A calmer window, and changes made outside ffwd now show up without a reload.

- **Outside changes show up:** a commit, checkout, branch or fetch made outside ffwd now reloads the history when the window gets focus or you switch back to the tab. On Windows it also shows while ffwd is in the background, through a watcher on the `.git` folder that sleeps until refs change. Before, only the changed-file count was refreshed.
- **A calmer window:** toolbar buttons lose their boxes until the pointer is on them; ref chips are outlines with a coloured icon; commit prefixes are semibold instead of amber; the sidebar has neutral icons, sentence-case sections and no count clutter; history and sidebar rows are denser (25 px); the graph lines are finer.
- **Diff bar:** the context presets moved into its **…** menu (and `c`); a context other than 3 lines shows in the bar until you click it back.
- **Status bar:** it is empty when there is nothing to say. Timings, the session type and the last paint show only with `FFWD_TRACE=1`.
- **Commit header:** a commit without a description no longer leaves an empty gap above the author, a two-line subject no longer runs into the author row, and hand-wrapped descriptions flow as paragraphs.

## 0.2.0-beta.9

Local Changes catches up with the History diff: a switch to hide whitespace changes, and a scrollbar you can drag.

- **Local Changes, whitespace:** the diff bar has the History's **Whitespace shown / ignored** switch (one setting for both). While whitespace is ignored, staging single hunks or lines is off, because the hunks shown are not the ones Git would apply; whole files still stage.
- **Scrollbars:** the Local Changes diff gets the overview strip that the History diff has, and both strips now work as scrollbars: click to jump, hold and drag to scroll. The part in view stands out more, and the Unstaged and Staged lists show a scroll thumb when they are longer than their pane.

## 0.2.0-beta.8

A fix release: on Windows, opening a file or showing it in Explorer now reaches the file instead of the Documents folder. ffwd also has a website.

- **Website:** ffwd.renner.dev, with screenshots of the real app in both themes, measured speed figures and download links to the newest release. The README shows the current app.
- **Diff bar:** on a narrow pane its options drop out in whole groups (the context presets first, then the whitespace switch) instead of being cut off at the left edge.
- **Fix, Windows:** **Open with the default app** and **Show in Explorer** opened the Documents folder instead of the file: the path mixed forward and back slashes, which Explorer does not accept. Every path handed to Explorer now uses backslashes only.

## 0.2.0-beta.7

The redesign release: Settings, the agents view and the sidebar are new, ffwd gets a light theme, every pane border moves, and Settings has an About section.

- **History:** the messages start right after the graph lanes on screen; branches further down no longer push them far to the right.
- **Settings → About:** the version, ffwd's licence, the third-party licences and the source code. **Check for updates** no longer closes Settings; its answer shows under the button.
- **Sidebar, rebuilt:** Changes, History, Files, Activity, Reflog and Agents in a bar of icons under the card, each with a live figure (Settings → Appearance → Views also offers a rail, tabs over the content or a list); branches in their graph lane's colour with ahead/behind chips, fading ages and stale branches set back.
- **Light theme:** Settings → Appearance → Theme: System (follows your computer, also when it changes), Dark or Light.
- **Pane borders move:** drag any border between panes (sidebar, history and details, the diff, Local Changes, Files, agents); double click resets it; sizes are kept.
- **Sidebar:** a card at the top says where you are: branch, ahead/behind or in sync, upstream, changed files or a stopped merge or rebase. Branches show their age, worktrees their branch, and empty sections stay out of the way.
- **Settings → Git:** your name and email (for every repository and for the open one), the Git program and version, credential helper and certificates; **Browse…** beside every path.
- **Local Changes:** the commit controls no longer overlap in a narrow column.
- **Agents (experimental), redesigned:** a page of its own (and **Agents** in the sidebar, with a live badge). A composer with the agent to use, runs as cards grouped by state, and for each run the actions that fit: **Review changes** opens the branch's diff in the history, then Merge, Continue in terminal, Run again or Discard. Empty and off states explain how it works and turn agents on in one click.
- **Settings, redesigned:** a page of its own with sections in a sidebar, cards with full descriptions, switches and dropdowns instead of rows of buttons, search, and a clear **Applies to** picker for agent settings: every row set for one repository says so and can be reset. The agent sections show what is in effect for the open repository.
- **Agents (experimental), fix:** with the network on, a sandboxed agent inside WSL could not reach any server: names did not resolve, because WSL's DNS settings live outside the folders the sandbox shares. They are now shared read-only.
- **Agents (experimental), fix:** terminal sessions on Windows still closed at once: the tool got an empty input from the way its window was started, and quit. ffwd now creates the window's console directly, so the tool gets the console's own keyboard and screen (checked on Windows with WSL: the sandboxed session stays open).
## 0.2.0-beta.6

A fix release for the experimental agents' terminal sessions.

- **Agents (experimental), fix:** a sandboxed terminal session closed at once (the tool had no terminal inside bubblewrap). It now keeps its terminal, and a tool that fails leaves its window open with the exit code.
- **Agents (experimental):** **Open in terminal** lists every built-in agent, not only the configured one.
## 0.2.0-beta.5

A feature release: daily-driver gaps closed, and terminal sessions for the experimental agents.

- **Agents (experimental): terminal sessions.** **Open in terminal** in the agents panel opens the tool's own interactive CLI in a terminal window: in a new worktree (listed, committed when the window closes) or in this repository, with the sandbox or without.
- **Worktrees** in the sidebar have a menu: open in a new tab, open a terminal or the agent's CLI there, show the folder, copy the path, remove (asks first; Git refuses one with changes).
- **Checkout progress:** a long checkout shows Git's progress ("Updating files: 45%") in the status bar.
- **Merge and diff tools:** Settings → General lists the merge and diff tools Git can start on your PC (including your own); pick one, or keep using your Git config.
- **Local Changes:** the diff can show side by side (the **Side by side** button in its bar); staging hunks and picking lines work there too.
- **Automatic fetch:** the open repository fetches its remotes every 10 minutes (Settings → General → **Fetch automatically**: Off, 5, 10 or 30 minutes). It stays quiet unless something new arrives, and it never asks for a password.
- **History:** stashes show in the commit list, each on the commit it was made from, with the stash's menu (apply, pop, drop…). The list title is now a menu: all commits or the current branch, and **Show stashes** to hide them.
- **Several at once:** pick branches, remote branches, tags or stashes in the sidebar (`Ctrl+click`, `Shift+click`, or **Select for several** in their menu) and push them in one push, delete them here or on the remote, or drop the stashes. Every delete asks first and names how to restore.
- **Agents (experimental):** access per path. Settings → Agents lists every folder or file the agent may use, below **Home folder**: the tool's own paths (switch each to Off, Read or Write) and the ones you add (**Add a folder or file**, then Read, Write or Remove). The home folder itself can stay private.

## 0.2.0-beta.4

A fix release for the experimental agents.

- **Agents (experimental), fix:** inside WSL, an agent installed in your own folders (for example `~/.local/bin/claude`, put on PATH by your shell profile) was reported as not installed. ffwd now asks your login shell for it, starts it by its real path, and mounts its folder read-only into the sandbox, so it also runs with a private home.

## 0.2.0-beta.3

The third beta: easier to read, more to click, and a stronger diff viewer.

- **Readability:** clearer contrast for secondary text, borders that separate panes, a clearer selection, stronger diff colours, and menus and the palette on their own surface.
- **Icons:** in every context menu, on the toolbar buttons and on branch, remote and tag labels.
- **Everything has a button:**
  - Install update, Discard and Undo in the status bar;
  - Stash on the toolbar, and Find in the history header;
  - previous and next change, find and the large view in the diff bar;
  - Stage, Discard and Add to .gitignore in the Local Changes file menu.
- **Conflicts:** ours and theirs are told apart by colour and labels, conflict headers are clearer, and the banner never clips (two rows when narrow).
- **History:**
  - compare two commits (Swap, Close);
  - Space opens a large view of the selected commit;
  - up to five lines of the commit message in the details.
- **Diff viewer:**
  - wrap long lines and scroll sideways (Shift+wheel, touchpad);
  - code text size and tab width, and whitespace characters;
  - JPEG in the image diff;
  - right-click a line to open your editor there;
  - each file's scroll position is remembered.
- **Local Changes:**
  - commit and push in one step;
  - hide untracked and show ignored files;
  - list heights follow their content.
- **Branches:**
  - set or change the upstream;
  - a warning for a gone upstream, and Stop tracking;
  - names are checked as you type.
- **Fix:** on some fonts the diff bar drew into the pane next to it.
- **Agents (experimental):** Settings → Agents lists the installed WSL distributions; pick the one the WSL sandbox runs in (it was a settings-file-only value).

## 0.2.0-beta.2

The second beta. ffwd now covers daily work end to end: staging and committing, branches and history operations, interactive rebase, conflicts, stashes, remotes, submodules, a find bar and a much richer diff viewer, and it starts faster.

- **Local Changes** (FF-35):
  - unstaged and staged lists, and the diff of the selected file;
  - stage or unstage files (Space, double click, Stage all, Unstage all) and single hunks;
  - commit with a subject and a description, and amend (`Ctrl+Enter`);
  - a tab badge for uncommitted changes, and a refresh when the window gets the focus back;
  - stage single lines (`Space` picks, `S` stages);
  - discard with a confirmation and `Ctrl+Z` to undo;
  - add to `.gitignore` (`I`), skip hooks, recent messages (`Ctrl+R`).
- **Branches, tags and history** (FF-36, FF-37):
  - right-click menus and `Ctrl+.` for commits and sidebar refs;
  - check out (also remote branches, with tracking, and detached), create, rename and delete branches and tags;
  - merge (four modes), rebase, cherry-pick, revert, reset (soft, mixed, hard), each with a backup ref where commits could be lost;
  - double-click checkout; `Ctrl+B` and `Ctrl+Shift+G`.
- **Interactive rebase** (FF-37): a plan view to pick, reword, squash, fixup, drop and reorder commits (`Ctrl+Shift+R`); no editor ever opens, a backup ref keeps the old tip, and conflicts stop in Local Changes.
- **History list** (FF-33): ↑/↓ marks for commits to push and to pull; the list title switches to the current branch only; "Open on <host>" for a commit.
- **Fix:** a Local Changes diff could stay empty when history arrived at the same moment; its request now has its own place in the worker (FF-56).
- **Patches** (FF-46): copy or save a commit (or a stash, or the working changes) as a patch; apply one from the clipboard or a file, checked first, with a 3-way fallback.
- **File menus and external tools** (FF-47): right-click files to open them in your editor or the default app, show them in the folder, or open the external diff or merge tool from your Git config; choose the Git binary (`git.path`, `FFWD_GIT`).
- **Diff:** `n` and `p` jump to the next and previous change (FF-41).
- **Conflicts:** take ours or theirs for all conflicted files at once, after asking (FF-42).
- **Conflicts:** edit a conflict by hand (`e`, `Ctrl+Enter` keeps) (FF-42).
- **History:** conventional-commit prefixes (`feat:`, `fix:`) in the accent colour (FF-33).
- **Sidebar:** sort branches by most recent commit or by name (FF-36).
- **Diff:** an overview strip with change marks; a click jumps there (FF-41).
- **Tabs:** rename a tab and give it a colour; both survive a restart (FF-44).
- **CI status** (FF-24): GitHub Actions results as a dot on each commit, and "Open the CI run" in its menu.
- **Image diff** (FF-41): changed PNGs show before and after side by side.
- **Find bar:** recent queries with `↑`/`↓` in the empty field (FF-34).
- **Pull requests** (FF-40): open GitHub pull requests in the sidebar (via the GitHub CLI), check one out as `pr/<n>`, open it in the browser, and create one for the current branch.
- **Reflog** (FF-43): a view of where HEAD has been; commits on no branch are marked lost, and a branch from the menu brings one back.
- **Remote branches and tags** (FF-36): push a branch or a tag from its menu; delete a branch or tag on the remote (asks first, names the way back).
- **AI commit messages** (FF-50): **AI draft** in Local Changes, against any OpenAI-compatible endpoint (local servers such as Ollama first). It shows exactly what will be sent and where before anything leaves, never sends secret-looking files, streams the reply, and only fills the message box. Off until an endpoint is set.
- **Repositories and tabs** (FF-44): clone with progress and cancel, create a new repository, and a tab menu (close others, open in the file manager or a terminal, copy path).
- **Submodules** (FF-45, FF-54):
  - a sidebar section with each submodule's state; open one in a new tab; update one or all; add;
  - **move a submodule** to another folder (refuses while it has unsaved work);
  - **automatic relative submodule URLs**: offered on add when the host matches, convert all or one, and back (setting `submodules.relative_urls`).
- **Activity log** (FF-48): every operation with the exact git commands it ran, their exit codes, times and output; a sidebar badge counts new failures.
- **Remotes and sync** (FF-39):
  - add (with a suggested name and a first fetch), edit the URL, rename, remove (asks first), fetch one, test the connection;
  - cancel a running fetch, pull or push from its button;
  - a diverged pull asks merge or rebase.
- **Stashes** (FF-38): stash with a message (`Ctrl+Shift+S`, untracked files optional), and apply, pop, rename and drop from the sidebar. A drop asks first and keeps a backup; a conflicting pop keeps the stash.
- **Files view** (FF-51, FF-43):
  - the repository's folder tree with change marks and a type-to-filter search;
  - the selected file's content with syntax colours, its blame, and its history (following renames), which jumps to the commit.
- **Conflict resolver** (FF-42):
  - a banner for a stopped merge, rebase, cherry-pick or revert, with Continue and Abort (which asks first);
  - per-conflict choices (ours, theirs, both in either order), or one side for the whole file, then save and mark resolved;
  - keys `o`, `t`, `b`, `Enter`.
- **Diff viewer** (FF-41): side by side or unified, syntax colours, word highlights within changed lines, context of 3 or 10 lines or the whole file, whitespace ignored or shown (remembered; `s`, `c`, `w` in the diff).
- **Find bar** (`Ctrl+F`, FF-34): search messages, authors, SHAs, content (`-S`) and paths. Results stream in, non-matches are dimmed, matches are marked on the scroll track, and `↑`/`↓` jump between them.
- **Fix:** the Settings backdrop no longer stays on screen after closing (FF-52).
- **Fix:** the taskbar and Alt+Tab show the ffwd mark. The window now sets its big icon at the monitor's DPI (again on a scale change), and the Windows executable embeds the app icon, so Explorer, pinned buttons and shortcuts show it too.
- **Faster start-up** (FF-8): the window and its colours appear before the fonts are ready, and a slow Windows frame call no longer redraws the hidden window. The first frame takes 21 to 30 ms on the owner PC (it was 35 to 39 ms).
- **Find bar** (FF-34):
  - content and path searches mark the files that matched in the selected commit, and open the first of them;
  - the search covers the history the list shows: all branches, or the current one;
  - `Ctrl+F` with the diff focused finds text in the diff; the query stays when you switch files.
- **Diff viewer** (FF-41):
  - each file's scroll position is remembered;
  - copy or save one file of a commit as a patch;
  - the bar's **…** menu shows whitespace characters and sets the tab width and the code text size;
  - right-click a line (in a commit or in Local Changes) to open your editor at that line, or to copy it;
  - JPEG images in the image diff.
- **Fix:** opening find in the diff left the list's selection colour stale until the next repaint; the conflict view's "unchanged lines" label showed a box instead of "…".

## 0.2.0-beta.1

The first beta. ffwd shows history fast and fetches, pulls and pushes; staging and committing come next.

- **History:** a streamed commit graph with refs, commit details and diffs. The first rows show before the log ends.
- **Repository tabs:** open, close and reopen repositories; the tabs come back on the next start. `Ctrl+O` finds repositories next to the open ones.
- **Fetch, Pull and Push** from the top bar, with progress and a one-line result.
- **Sidebar:**
  - Branches, remotes, tags, stashes and worktrees in folding sections, with branch folders.
  - It keeps its own selection, has a filter and works from the keyboard.
- **Command palette** (`Ctrl+K`): jump to branches, tags and SHAs, and run commands. It has real text editing, and entries can be clicked.
- **Settings** (gear or `Ctrl+,`): the layout, updates and channel, repository folders, and the AI endpoint and model. Changes save at once, and `settings.toml` keeps your comments.
- **Look and feel:**
  - A new "graphite and amber" theme and larger, higher-contrast text.
  - Hover and press feedback on every control, and hand and I-beam cursors.
  - One logo everywhere.
- **Agents (experimental, off by default):** hand a task to a coding agent such as Claude Code, Codex, Antigravity, opencode or Muse.
  - Each run gets its own worktree and branch, inside a sandbox, with a time limit and scripts.
  - You review the result and then merge or discard it.
  - Settings can differ per repository.
  - See `docs/AGENTS-EXPERIMENTAL.md`.
- **Windows 11 title row** with Snap Layouts; macOS title bar under the traffic lights.
- **Install and update:**
  - Windows: a per-user setup (no admin rights) and a portable zip. macOS and Linux: archives.
  - Installed Windows copies check daily and install a checksum-verified setup on request (`Ctrl+Shift+U`). Betas follow the beta channel.

**Known limits:**
- The setup is not code-signed yet, so Windows SmartScreen warns on the first run.
- The macOS archive is unsigned, so Gatekeeper asks.
- macOS and Linux only report new releases; they don't install them.
