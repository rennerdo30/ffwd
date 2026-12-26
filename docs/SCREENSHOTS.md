# Screenshots

Every image in the README, these docs and on [ffwd.renner.dev](https://ffwd.renner.dev) is the real UI. `ffwd --snapshot` renders it offscreen with the same code that paints the window. Nothing is drawn by hand or retouched.

## History

![The history with its branch graph, the selected commit's details and its diff](images/history-dark.png)

Labels show the checked-out branch, local and remote branches and tags. Commits ahead of the upstream carry an ↑. The branch you are on comes first in the sidebar, with how far it is ahead of or behind its upstream.

## Local changes

![Unstaged and staged files, the selected file's diff and the commit box](images/changes-dark.png)

Stage whole files, hunks or single lines. The commit box has Amend, Skip hooks, Push after commit and an AI draft; co-authors, signing off, templates and recent messages are in its **…** menu.

## Side by side, light theme

![A Rust file's diff side by side in the light theme](images/diff-light.png)

Diffs show unified or side by side, with syntax colours and word highlights. The scrollbar marks every change.

## Settings

![The Settings page with sections on the left and the Appearance section open](images/settings-dark.png)

## How they are made

The images come from version 0.2.0-beta.15, at 1600 × 1000 pixels and 125 % scale, in a throwaway clone of this repository at `v0.2.0-beta.13` with a few local edits:

```sh
ffwd <clone> --snapshot history-dark.png --size 1600x1000 --scale 1.25 --theme dark --select 0 --file 5
ffwd <clone> --snapshot changes-dark.png --size 1600x1000 --scale 1.25 --theme dark --changes
ffwd <clone> --snapshot diff-light.png   --size 1600x1000 --scale 1.25 --theme light --select 5 --diff-split --file 2
ffwd <clone> --snapshot settings-dark.png --size 1600x1000 --scale 1.25 --theme dark --settings --settings-section Appearance
```

The website uses the same captures as WebP, in both themes (`website/assets/shots/`). To refresh them, render again with the release you are showing and convert the PNGs:

```sh
ffmpeg -i history-dark.png -c:v libwebp -quality 88 history-dark.webp
```

Use a clone with no personal paths, other worktrees or secrets in it. Every screenshot is public.
