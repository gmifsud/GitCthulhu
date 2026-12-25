# The first push of a repository without a remote, and an upstream under another name

2026-12-25. Approved by grego the same day with one change: GitLab and Bitbucket are named choices too ("they should be straight forward to implement"). Who creates the repository on the host is still his call. From his two requests of the same day: "Be able to push to a remote for a new repsitory without a remote. Then popup a platform selector github or devops and ask the user for the necessary information like url etc" and "In line with point 2 i should be able to set upstream for a given branch and give it a different name than the one currently being tracked as".

## Today

- With no remote, Push is grey and says "No remote: add one with the + beside Remote in the Explorer". That + asks for a name and an address, typed whole.
- With a remote and no upstream, Push reads "Publish to origin" and pushes the branch under its own name.
- "Set upstream…" is offered only on the current branch, only while it has no upstream, and only for a remote branch that already exists. Changing or removing an upstream is left to the terminal.
- A push already goes to the upstream's own name (`HEAD:` and the upstream's ref), so a branch that tracks another name pushes to the right place.

## Part 1: Publish a repository that has no remote

- With no remote, the Push button reads **Publish…** and can be pressed. It opens a dialog, **Publish repository**.
- **Where:** GitHub, Azure DevOps, GitLab, Bitbucket, or Another address.
  - GitHub asks for the owner (a user or an organisation) and the repository's name, which starts as the folder's name.
  - Azure DevOps asks for the organisation, the project and the repository's name.
  - GitLab asks for the group or user (a path such as `team/sub` is allowed) and the repository's name.
  - Bitbucket asks for the workspace and the repository's name.
  - Another address asks for the address, as the + does today.
- **How:** HTTPS (first) or SSH. The dialog shows the address it has built, so nothing is hidden:
  - GitHub: `https://github.com/OWNER/NAME.git` or `git@github.com:OWNER/NAME.git`
  - Azure DevOps: `https://dev.azure.com/ORG/PROJECT/_git/NAME` or `git@ssh.dev.azure.com:v3/ORG/PROJECT/NAME`
  - GitLab: `https://gitlab.com/GROUP/NAME.git` or `git@gitlab.com:GROUP/NAME.git`
  - Bitbucket: `https://bitbucket.org/WORKSPACE/NAME.git` or `git@bitbucket.org:WORKSPACE/NAME.git`
- **Remote's name:** origin, which can be changed.
- **Branch's name on the remote:** the branch's own name, which can be changed (see part 2).
- **Publish** adds the remote, then pushes the branch and sets its upstream. If the push fails, the remote stays and the message says what git said; Push then reads "Publish to origin" and tries again. (Built so on 2026-12-25: the dialog closes, as every other dialog does when its git action starts.)
- A pasted address of either host fills the fields in, so a link copied from the browser works.
- GitCthulhu keeps no password and no token. Signing in is git's own, as for every other push.

### Does GitCthulhu create the repository on the host? (grego's call)

1. **No, with a button that opens the host's "new repository" page** in the browser. The repository must exist before Publish. Nothing to sign in to. (Recommended to start with.) Built on 2026-12-25 as the page's address with a Copy button: the window starts no program itself (ADR 0001), so opening the browser needs a port, which is made together with choice 2 if grego picks it.
2. **Yes, through `gh` or `az` when one is installed and signed in**, with a Private or Public choice. It uses the sign-in those tools already have, as grego did by hand. Falls back to 1 when the tool is missing.
3. Through the hosts' own web interfaces with a token kept by GitCthulhu. Not recommended: the app would hold a credential.

## Part 2: an upstream under another name

- The branch menu gets **Upstream…** on every local branch, in place of "Set upstream…". It opens a dialog:
  - **Remote:** a list of the remotes.
  - **Branch on the remote:** starts as the upstream's name, or the branch's own name without one. Any name can be typed; the remote's existing branches are offered under the field.
  - **Push now** (a tick box). Ticked and fixed when the name does not exist on the remote yet, since git cannot track a branch that is not there.
  - **Stop tracking**, shown when the branch has an upstream.
- An existing name without Push now only sets the upstream. With Push now the branch is pushed to that name and the upstream is set in the same step.
- Pull, Push and the counts follow the new upstream at once.
- The names are checked as branch names are today, and a name that exists on the remote but has other commits is said before the push, never forced.

## Built with

- `core_domain`: the addresses for the two hosts and reading a pasted one, as plain functions with tests. `GitRepository` gets a publish under a given name and a way to stop tracking; setting an upstream is there already.
- `git_adapter`: both run through the git program, tested against a bare repository in a temporary folder.
- `gui_app`: the two dialogs in the form of the existing ones, the Push button's new state, the menu entry.

## Built on 2026-12-25

Both parts. grego then chose 2 with 1 as the fallback, built the same day: "Create the repository" runs `gh repo create OWNER/NAME --private` (or `--public`), `glab repo create GROUP/NAME --private`, or `az repos create --name NAME --organization https://dev.azure.com/ORG --project PROJECT --detect false`, with no input so a tool that would ask a question fails instead. Without the tool on PATH, the host's page opens in the browser and the dialog says so. When the tool refuses (not signed in, the name is taken), its own words are shown and "Open in browser" is beside them. Bitbucket has no such tool: page only. The port is `RepositoryHosts` in `core_domain`, run by `app/src/hosts.rs` (ADR 0001); only an `https://` address is ever handed to the system to open. "Upstream…" replaced "Set upstream…" and its picker. Not built: saying before the push how many commits the remote's branch holds that this one lacks (the dialog says that nothing is forced, and git refuses); the commands in the palette for the two dialogs.

## Left out

- Hosts on an address of their own (GitHub Enterprise, a self-hosted GitLab) as named choices: Another address covers them.
- Creating the repository with a token of our own (choice 3).
- Changing a remote's address: its own entry in the Remote menu, not part of this.
