# Feature inventory

What a complete desktop Git client offers, grouped in 18 areas, with ffwd's status for each feature. Pair Desk FF-32 tracks the work, with one issue per area (FF-33 to FF-50).

**Status in ffwd:**
- **Built:** ffwd has it today.
- **Partial:** started.
- **M1** = daily driver, **M2** = the full feature set, **M3** = ffwd's own additions ([SPEC.md](SPEC.md) §6).
- **Skip:** deliberately not planned.

## 1. History and commit list (FF-33)

| Feature | ffwd | Notes |
|---|---|---|
| Commit list with branch graph, ref labels, avatars | **Built** | Streamed; avatars are initials so far |
| Labels in their graph colours, compact labels | Partial | Chips after the subject, their icons coloured by kind |
| Stashes shown in the commit list (can be hidden) | **Built** | Each stash is a row on its base commit with a stash label and the stash menu; the list title's menu hides them |
| Highlight commits to push and to pull | **Built** | ↑ before commits to push, ↓ before commits to pull (against the upstream) |
| Branch filter: active branch (`Ctrl+Shift+A`), several branches, auto-switch on checkout | Partial | The list title switches to the current branch only (per tab; follows checkouts); several branches come later |
| Hide branches, folders or remotes; filter folders and remotes | M2 | |
| Collapse merges and branches in the graph (arrow keys, collapse all) | M2 | |
| "First parent" view mode | M2 | The diff already offers first-parent |
| Pin (star) branches and tags | M2 | |
| Message prefixes highlighted (`feat:`, `fix:`) | **Built** | Conventional-commit prefixes (`feat:`, `fix(ui)!:`) a step quieter than the words after them; ordinary colons stay plain |
| Icon when a commit has a description | Partial | "…" after the subject |
| Simplified graph tooltip on merge nodes; highlight the node under the mouse | M2 | |
| Commit-link hover shows commit details | M2 | |
| Double-click a label to check it out | **Built** | Row or sidebar |
| Space: commit details popup or large side-by-side view | **Built** | Space (or the diff bar's expand button) gives the selected commit's details and diff the whole main area; Space, Esc or the button brings the history back |
| Collapsible details (`Ctrl+Shift+D`), vertical layout, one-line list layout | Partial | Below/beside layout is built |
| Read a long commit description in full | **Built** | It scrolls in the commit header |
| Compare two selected commits (swap order); compare a commit with local changes | **Built** | Commit menu: *Mark for comparison*, then *Compare with …* on another commit, or pick two; the details list the files between them with their diffs, **Swap** and **Close** in the header. *Compare with the working tree* in the menu of a commit, branch, remote branch or tag also covers new files and follows edits |
| Open a commit for review in its own window | M2 | |
| Open a commit in the hosting site's web page | **Built** | Commit menu: Open on <host>, Copy web link (GitHub, GitLab, Bitbucket, Azure DevOps, Gitea-style) |
| Highlight one author with a colour; `.mailmap` | M2 | |
| Horizontal scroll (Shift+wheel, touchpad) | **Built** | In diffs (unified and side by side) when lines don't wrap: the code moves, line numbers stay, up to the widest line on screen |

## 2. Search (FF-34)

| Feature | ffwd | Notes |
|---|---|---|
| Commit search by message, author, SHA | **Built** | Find bar (`Ctrl+F`) |
| Search by diff content and by file path, with matching files listed | **Built** | The selected match's file list marks the files that matched and opens the first of them |
| Search the current branch or the whole repository | **Built** | The search covers what the history shows; switching the scope keeps the search and runs it again |
| Recent search queries | **Built** | The last 10 queries (session state); `↑`/`↓` in the empty find field walk them |
| Remove matches with Delete (a to-do list) | M2 | |
| Inline search in the diff (`Ctrl+F`), kept when switching files | **Built** | `Ctrl+F` with the diff focused; matches tinted, the current one stronger; the query stays for the next file or commit |
| Filter fields for the sidebar and file lists | Partial | The sidebar filter is built |

## 3. Local changes and committing (FF-35)

| Feature | ffwd | Notes |
|---|---|---|
| Staged and unstaged lists, or a combined list | **Built** (two lists) | FF-35; combined list in M1 |
| Stage by file, line, chunk; sub-chunk in entire-file mode | **Built** | Files, hunks and picked lines, also across hunks and in new files |
| Stage and unstage several files at once; Stage All; drag and drop | Partial | Pick files with Ctrl+click, Shift+click, Shift+↑ ↓, Ctrl+A or the file menu, then stage, unstage, discard or stash them. Stage all, Unstage all, double click and Space are built; drag and drop is not |
| Side-by-side view in local changes | **Built** | The diff bar's button switches (the same choice as the history's); hunk buttons, picking lines by click and the line cursor work side by side too |
| Discard (file, hunk, lines), reset a file to a revision | Partial | One or several files, hunks and picked lines: each asks first, says what goes, and `Ctrl+Z` undoes it. Resetting to a revision comes later |
| Hide untracked (remembered), show ignored files | **Built** | The Unstaged list's **…**: hide untracked files (the header counts them), show ignored files (a wholly ignored folder is one row, letter I); both remembered |
| Add to `.gitignore` (file, folder, pattern), template picker | Partial | Adding a file (`I`) is built |
| Commit, amend (shows the last commit's changes), commit and push, push after commit | Partial | Commit and amend (fills the last message) are built; the **Push** checkbox under the message pushes after each commit (remembered) |
| Subject length reminder and limit, wrap at ruler, auto-growing description | Partial | The length reminder (50, 72) and a description that grows with its text are built |
| Spell check of the message | M2 | |
| Recent messages, commit templates, `prepare-commit-msg` draft | Partial | Recent messages (`Ctrl+R`, or a searchable list of the last 20) and `commit.template` are built |
| `Co-authored-by` autocomplete, `--signoff` | **Built** | In the commit box's **…** menu: co-authors from the history or typed as `Name <mail>`; signing off is remembered per repository. Both show as chips |
| GPG and SSH signing | M1 | Through `git`, so the user's config applies |
| Skip hooks; show the hook's output; keep the message when a hook fails | **Built** | |
| Warning for large files not in LFS | M2 | |
| Uncommitted changes shown as a tab badge | **Built** | |
| UI never freezes during a long commit | **Built** | Rule 1 |

## 4. Branches, tags and refs (FF-36)

| Feature | ffwd | Notes |
|---|---|---|
| Create, rename, delete branches (several at once); create from any commit | **Built** | One at a time; several at once comes later |
| Quick checkout (`Ctrl+B`), checkout a revision (detached) | Partial | Detached checkout and double-click checkout are built; `Ctrl+B` creates a branch |
| Checkout a remote branch: offer to fast-forward, merge, rebase or reset | Partial | It creates or reuses the local tracking branch |
| Branch folders, autocomplete, move branches to a folder | Partial | Folders are shown |
| Space becomes `-` or `_` in branch names; name validation | **Built** | Space types `-` (pasted whitespace too); git's ref-name rules are checked while typing, with the reason, and Enter refuses an invalid name (branches and tags) |
| Sort references (alphabetical, recently used) | **Built** | Branches by name or by most recent commit (Branches header menu; setting `sidebar.branch_order`) |
| Upstream state icons; warning for an invalid upstream | Partial | Sidebar badges show ↑ahead ↓behind, and a red **gone** when the upstream was deleted on the remote; the branch menu offers *Stop tracking … (gone)*. Icons per state come later |
| Change the tracking branch; track a remote branch (stash and re-apply) | Partial | Branch menu: *Set upstream…* / *Change upstream…* (checks the remote branch exists, then `git branch --set-upstream-to`). Stash and re-apply come with FF-38 |
| Fast-forward a branch without checking it out; several at once | **Built** | Branch menu, when it is only behind; the Branches header's menu moves all of them. The notice names the way back |
| Select stale local branches | **Built** | The Branches header's menu selects those merged into the default branch or deleted on the remote; the notice says which reason counts how often, with a **Delete…** button that asks |
| Annotated and signed tags (with a message) | **Built** | One dialog: name, optional message, signing (GPG, SSH or X.509, through `git`; on by default when `tag.gpgSign` is). A tag's menu shows its message, tagger and signature |
| Tags: create (`Ctrl+Shift+G`), delete, push one or many | **Built** | Create, delete, push and delete on the remote, one or several (pick them in the sidebar) |
| Delete remote branches; create and delete remote repositories | M1 | |
| Remember which sidebar items are expanded, per repository | **Built** | |

## 5. Merge, rebase and rewriting history (FF-37)

| Feature | ffwd | Notes |
|---|---|---|
| Merge (fast-forward, `--no-commit`, squash) | **Built** | Default, fast-forward only, no fast-forward, squash |
| Rebase | **Built** | Backup ref first |
| Merge or rebase by drag and drop on the sidebar | M2 | |
| Conflict prediction before merge, rebase, cherry-pick, revert, apply patch | **Built** | The merge and rebase dialogs say "No conflicts" or name the files, and for several commits the one it stops at. A cherry-pick or revert that would stop asks first. `git merge-tree` on a worker, with nothing written to the repository; needs Git 2.40 (for several commits 2.45) |
| Interactive rebase: dialog, quick actions, multi-select, amend during rebase, `--update-refs` | **Built** | Plan view with pick, reword, edit, squash, fixup, drop and reordering; no editor ever opens; backup ref; autostash. Rewording keeps the description. At an edit stop the commit can be changed or taken apart in Local Changes. Other branches in between can move along |
| Reorder and squash by drag and drop in the commit list | M2 | |
| Squash, drop, cherry-pick, revert several commits | **Built** | Pick commits with Ctrl+click, Shift+click, Shift+↑ ↓ or the commit menu. Squash and drop open the prepared plan |
| Cherry-pick and revert, merge commits too | **Built** | For a merge ffwd asks which side is meant and names both. Commits that change nothing are skipped |
| Reset soft, mixed, hard | **Built** | Backup ref before every reset |
| Undo and redo a merge, rebase, cherry-pick, revert or reset | **Built** | The **Undo** button in the notice or `Ctrl+Z` in the history. It refuses when the branch moved on since or uncommitted work would be lost |
| Revert one file's bad merge resolution | M2 | |
| Git-flow (option to not merge a release into develop) | M3 | |
| Bisect: good and bad marks in colour, clickable refs in the status bar | **Built** | *Find what broke since this version…* in a commit's menu. A strip above the history asks **Good**, **Bad** or **Skip** and counts suspects and tests; answers are marked on their commits, and what is ruled out steps back |

## 6. Stashes (FF-38)

| Feature | ffwd | Notes |
|---|---|---|
| Stash, apply, pop, drop (several), rename | **Built** | Pick several stashes in the sidebar to drop them at once; each is kept as a backup |
| Partial stash (selected files); snapshot to a stash | Partial | Stash one or several files from their menu in Local Changes; everything else stays, also what is staged. Snapshots come later |
| Stash and re-apply on pull, checkout and track | **Built** | Also for merge, rebase, cherry-pick and revert. Asks when changes are in the way and names them; staged changes stay staged |
| Separate sidebar section; recent stashes in a toolbar dropdown | Partial | The sidebar section is built |
| Save a stash as a patch | M2 | |

## 7. Remotes and sync (FF-39)

| Feature | ffwd | Notes |
|---|---|---|
| Fetch, pull, push with progress | **Built** | |
| Force push, only when the remote is unchanged (`--force-with-lease`) | **Built** | Offered when a push is refused, in the Push button's right-click menu and in the palette. It names the commits that go; commits that were never on your branch are never replaced |
| Push to all remotes at once | **Built** | In the menu of a branch and of the Push button, when there are several remotes. One that fails does not keep the others from getting it |
| Cancel a running operation | **Built** | The busy button (or the palette) cancels; git and every helper it started end (job object on Windows) |
| Automatic fetch; prune on fetch | **Built** | Every 10 minutes by default (Settings: Off, 5, 10, 30 min); quiet unless something new arrives; never asks for credentials; fetch prunes |
| Ahead and behind badges on the toolbar | **Built** | |
| Push several branches or tags; push to a branch of another name | **Built** | Push or delete on the remote one branch or tag from its menu, or several picked in the sidebar in one push (asks before deleting, names the restore commands). *Push … to another name…* in the menu of a branch and of the Push button |
| Set an upstream on the first push | **Built** | |
| Multiple remotes; add, edit, remove; test the connection | **Built** | Add (URL, then a suggested name, then a fetch), edit URL, rename, remove (asks, names the way back), fetch one, test |
| Filter branches in the Push, Pull and Track dropdowns | M1 | |
| Pull: choose merge or rebase when diverged | **Built** | Asked only when Git's settings do not decide |

## 8. Hosting services (FF-40)

| Feature | ffwd | Notes |
|---|---|---|
| GitHub, GitLab, Bitbucket, Azure DevOps, Gitea accounts, including Enterprise and self-hosted | Partial | GitHub through the GitHub CLI (`gh`), which keeps the token in the OS keychain; ffwd never sees it. Others come later |
| OAuth sign-in; several accounts per service | M2 | |
| Clone from the account's repository list | M2 | |
| Create pull requests (uses the repository's PR template) | Partial | GitHub through the GitHub CLI: opens GitHub's new pull request page for the branch (with the template) |
| Pull request and issue tabs with author and assignee filters | Partial | GitHub: open pull requests in the sidebar (open in the browser, check out as `pr/<n>`); filters and issues come later |
| GitHub notifications (unread marks, menu bar on Mac) | M3 | |
| Avatars from GitHub, including anonymous addresses | M1 | |
| CI and pipeline status | Partial | GitHub Actions through the GitHub CLI: a dot before the SHA (green passed, amber running, red failed) and "Open the CI run" in the commit menu; GitLab pipelines come later (FF-24) |

## 9. Diff viewer (FF-41)

| Feature | ffwd | Notes |
|---|---|---|
| Unified diff | **Built** | |
| Side-by-side diff | **Built** | |
| Syntax highlighting | **Built** | Built-in tokenizer, about 25 language families |
| Token and inline highlights | **Built** | Word highlights within paired lines |
| Ignore whitespace, show the entire file, context size dropdown | **Built** | 3, 10 or the whole file |
| Show whitespace characters, `-`/`+` marks for colour blindness, word wrap, tab width, font size | Partial | Word wrap, whitespace characters, tab width and code text size (the diff bar's **…** menu); `+`/`−` marks are always drawn |
| Minimap or change marks on the scrollbar; next and previous change (`Ctrl+Up/Down`) | **Built** | An overview strip with change marks and the visible part (a click jumps there), and `n`/`p` |
| Reveal the line in an editor | **Built** | Right-click a line in a commit's or the Local Changes diff: *Open in editor at line n* (known editors get their go-to-line arguments; `{file}`/`{line}` placeholders for others) and *Copy line* |
| Copy as patch | **Built** | A commit, a stash, the working changes, or one file of a commit (its file menu); also *Save as patch…* |
| Remember the scroll position per file | **Built** | Per commit and file, for the session (up to 1,000 files); an option change keeps the current scroll |
| Image diff: PNG, JPEG, WebP, TGA, SVG, HEIC; swipe and onion; exact pixel diff, 16-bit | Partial | PNG and JPEG before and after, side by side, with size and bytes; other formats, swipe, onion and pixel diff come later |
| Binary and LFS file views | M2 | |
| Submodule diff that lists its commits | M2 | |
| Remove a stale `.git/index.lock` (asks first) | M2 | |
| Large diffs loaded on request | **Built** | Capped; paging in M1 |

## 10. Merge conflict resolver (FF-42)

| Feature | ffwd | Notes |
|---|---|---|
| Built-in three-way resolver with manual editing | **Built** | Choices per conflict (ours, theirs, both) and editing a conflict by hand (`e`) |
| Alternative three-column layout | M2 | |
| Branch names instead of ours/theirs | **Built** | From the conflict markers |
| Conflict marks on the scrollbar; navigation links | M2 | |
| Resolve several files at once (ours or theirs) | **Built** | “All ours…” / “All theirs…” in the conflict banner (with two or more conflicts), asking first and naming the files; per file in the resolver |
| Merge images, LFS files and submodules | M2 | |
| External merge tools (many presets, several configured); scene-file merge tools | **Built** | Settings lists every merge tool Git can start on this PC (installed and user-defined); the choice overrides the Git config. Scene-file tools work as user-defined Git tools |
| Diff of conflicted files resolved in an external editor | M2 | |
| Revision links during a conflicted rebase | Partial | The banner names the commit that has the conflicts, and which of how many it is. A link to it comes later |

## 11. Files, history and blame (FF-43)

| Feature | ffwd | Notes |
|---|---|---|
| File tree at any commit, with line numbers, image and LFS previews | Partial | The working tree (with change marks) and any commit, with a filter, line numbers and syntax colours; images and LFS come later |
| Save a commit's files to disk; drag files to other apps | M2 | |
| File history (follows renames), by file name from Quick Launch | Partial | The Files view's History tab follows renames; Quick Launch comes later |
| Directory history | M2 | |
| History for the selected code | M2 | |
| Timeline in the history window | M2 | |
| Blame with a timeline, back and forward | Partial | Blame per line with commit bands, at any commit. From a line to the blame before that change, through renames; back and forward. A timeline comes later |
| Reflog: show and recover lost commits | **Built** | Reflog view (sidebar, palette): entries on no branch are marked “lost”; Create branch here, Check out, Reset to here, Show in history, Copy SHA |

## 12. Repositories, tabs and workspaces (FF-44)

| Feature | ffwd | Notes |
|---|---|---|
| Tabs: close with middle click, restore closed (`Ctrl+Shift+T`), rename, colour, open in terminal or file manager | **Built** | Close (also middle click), restore, rename, five colours, close others, open in the file manager or a terminal, copy path; names and colours are kept with the session |
| Vertical tabs | M2 | |
| Repository manager: folders and subfolders, recent, rename, colour tags, rearrange | Partial | The picker and recent list are built |
| Several source-code folders; new repositories found automatically | Partial | `repos.roots` |
| Workspaces (groups of tabs; per window on Mac), switch from Quick Launch | M2 | |
| Clone, init, add an existing repository; clone from a URL | **Built** | Clone with progress and cancel (a failed clone removes only its own folder), create a new repository, open an existing one (`Ctrl+O`) |
| Repository settings (shared between worktrees); copy the repository path | Partial | Per-repository settings and Copy path (tab menu) are built; sharing between worktrees comes later |
| Repository manager shows the README as Markdown and the remote details | M3 | |
| Command line tool (open a repository, a file's log), URL handlers | M1 | `ffwd <path>` works |

## 13. Submodules, worktrees and LFS (FF-45)

| Feature | ffwd | Notes |
|---|---|---|
| Submodules: add, remove, update (on checkout by default), status on the sidebar, open the parent | Partial | Sidebar section with state, add, update one or all, open in a new tab; remove, update on checkout and open the parent come later |
| Worktrees: list, create, delete, check out a remote branch as a worktree, remove with its branch | **Built** | Create one from a commit, branch, remote branch or the palette; it opens in a new tab. Listed on the sidebar with a menu: open in a new tab, terminal, folder, the agent's CLI there, copy path, remove alone or with its branch (asks; Git refuses one with changes), forget one whose folder is gone. Agents create them too (FF-23) |
| Git LFS: status dialog, locks (filter, unlock several), prune, progress, preview and download | M2 | |
| *ffwd's own:* move a submodule (`git mv`, refuses or asks when it has uncommitted or unpushed work, optional rename) | **Built** | Refuses while it has uncommitted or unpushed work or `.gitmodules` has unstaged edits; creates missing folders. Renaming comes later |
| *ffwd's own:* automatic relative submodule URLs: propose `../lib.git` on add when the host and owner match the superproject's remote, convert existing absolute URLs in bulk (then `git submodule sync`), and make one absolute again | **Built** | Setting `submodules.relative_urls` = ask (default), always, never; per repository too |

## 14. Patches (FF-46)

| Feature | ffwd | Notes |
|---|---|---|
| Save as patch: working changes, a commit, a range or several commits, a stash | Partial | A commit (copy or save), a stash, the staged or unstaged changes; ranges come later |
| Apply a patch, also from the clipboard (`Ctrl+V`), with a conflict check | **Built** | From the clipboard or a file; checked first, then asked; a patch that does not fit can be applied 3-way with conflict markers |

## 15. Customisation and tools (FF-47)

| Feature | ffwd | Notes |
|---|---|---|
| Custom commands: shell, bash, URL; UI dialogs with text fields, branch pickers, file pickers and checkboxes; shared with the team; per OS; for branches, files and submodules | M2 | ffwd agents already have scripts (FF-23) |
| Open in an editor, IDE or terminal (long preset list); custom shell and terminal | Partial | File menus: open in the editor (`tools.editor`) or the default app, show in the folder; tab menu: open a terminal. Presets come later |
| External diff and merge tools, several, with presets | **Built** | `git difftool` / `git mergetool`; Settings → General → **Merge tool** / **Diff tool** lists the tools Git can start here, else the Git config (`diff.guitool`, `diff.tool`, `merge.tool`) decides |
| Issue-tracker link rules (Jira, Redmine, GitHub issues) | M2 | |
| Choose the Git binary (preferences or environment variable); bundled Git | Partial | Setting `git.path` or `FFWD_GIT`; no bundled Git |
| SSH key manager, SSH configuration helper, several keys; edit Git credentials | M2 | |
| Preferences: UI zoom (`Ctrl+=`/`-`), light and dark themes (or follow the system), system accent colour, fonts | Partial | ffwd has a dark theme and settings |
| Update channels (stable, develop) | **Built** | Stable and beta |

## 16. Activity and diagnostics (FF-48)

| Feature | ffwd | Notes |
|---|---|---|
| Activity manager: every operation with its output and result, sections so auto-fetch doesn't flood it | **Built** | Every user operation with the exact git commands, exit codes, times and output; sections for auto-fetch come with auto-fetch |
| Verbose Git output option; highlighted Git output | Partial | Errors are highlighted; a verbose option comes later |
| Progress for long checkouts | **Built** | Git's own progress ("Updating files: 45% (…)") shows in the status bar while a checkout runs; any branch or history operation passes its progress lines the same way |
| Repository benchmark | M2 | ffwd measures more: `FFWD_TRACE`, snapshots |

## 17. Statistics (FF-49)

| Feature | ffwd | Notes |
|---|---|---|
| Repository statistics: commits per author, weekday, hour | M3 | |
| Treemap of repository activity over time | M3 | |

## 18. AI (FF-50)

| Feature | ffwd | Notes |
|---|---|---|
| Commit messages and branch review with Claude Code, Codex or Cursor (if installed) | Partial | Commit messages are built: any OpenAI-compatible endpoint, local first, with the exact request shown before anything is sent. Branch review comes next; agents run in sandboxes (FF-23, FF-26) |
| Editable AI requests (prompts) in the preferences | M2 | |

## ffwd's own

- **Remote-desktop mode:** damage-only CPU presents, copy-scrolling, no animations.
- **Undo for every operation**, from the reflog and backup refs.
- **Agent workspaces (experimental):** a sandboxed agent works in its own worktree, and you review its branch.
- **AI against the user's endpoint:**
  - commit messages;
  - explaining commits;
  - branch review;
  - conflict help;
  - natural-language history search.
- **Linux builds.**
- **Measured speed budgets in CI** ([SPEC.md](SPEC.md) §3).
