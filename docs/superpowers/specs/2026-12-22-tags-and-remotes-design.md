# Tags and remotes: design

2026-12-22, approved by grego the same day, with the box for the local branch starting unticked. Step 1 of section 5 of `2026-12-21-git-operations-and-worktrees-design.md`. Built 2026-12-22.

## What you will be able to do

| Where | New |
|---|---|
| Right-click a tag | Push tag to a remote, Delete tag… |
| Right-click a commit, or the + on the Explorer's Tags heading | New tag here… |
| Right-click a remote branch | Delete on the remote… |
| Explorer, Remote section | The remotes as headings over their branches, a + for Add remote…, and Edit… and Remove… when one is right-clicked |
| Fetch button and command palette | Fetch every remote |

## How each one behaves

**New tag.** A name, an optional message, and a Push to origin box that starts unticked. With a message git makes an annotated tag, which records who made it and when; without one, a plain tag. A name that is taken is refused: a tag is never moved.

**Delete tag.** Deletes it here. A box, unticked, also deletes it on the remote. The app cannot see which tags a remote has without asking it, so the box is offered whenever there is a remote, and a tag the remote does not have is reported, not treated as a failure of the local delete.

**Delete on the remote.** The question names the branch and the remote, and lists the commits that are on no other branch the app knows of, up to ten and a count. git is told which commit was last seen there, so if somebody has pushed since, the delete is refused and the app suggests a fetch. The local branch stays; a second box, unticked, deletes it too when it is merged and not checked out. The remote's default branch, such as `origin/main`, cannot be deleted from here.

**Add remote.** A name and an address, then a fetch of it. If the fetch fails the remote stays, with the error shown, so that the address can be corrected.

**Edit remote.** Its name and its address. Renaming carries its branches and upstreams along. A separate push address, when one is set, is shown and kept.

**Remove remote.** The question counts the remote branches that leave the list, and names the local branches that would lose their upstream. Nothing on the server changes.

**Addresses on screen.** An address can hold a password or a token. It is shown with that part hidden, in the dialogs and in Activity. Edit leaves a hidden part alone unless the address is replaced.

**Fetch every remote.** One remote that fails does not stop the others: git goes on, and the message names the ones that failed. Cancel works as for Fetch. Automatic fetch keeps to the default remote.

## Built in this order

1. Tags: create, delete, push.
2. Remote branches: delete.
3. Remotes: add, edit, remove, and Fetch every remote.

Each new git command gets its row in `every_operation.rs`, which fails without one. Each dialog is rendered off-screen before it is called done.

## Checked beforehand

On throwaway repositories with git 2.56.1: a delete with the last seen commit is refused as "stale info" after somebody else pushes, and works after a fetch; fetching every remote goes on past one that cannot be reached and ends with an error; removing a remote also clears the upstream of the branches that followed it.

## Left out

Moving a tag, signing tags, pushing every tag at once, and several addresses for one remote. The built-in terminal does these.

## To decide

1. The order above.
2. Whether Delete on the remote should offer to delete the local branch too. The recommendation is yes, unticked.
