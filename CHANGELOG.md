# Changelog

## [0.8.6] - 2026-11-28

### <!-- 0 -->⛰️  Features

- Improve subagent coordination
- Unify headless and TUI sessions
- Add headless magi serve gateway

## [0.8.5] - 2026-11-27

### <!-- 0 -->⛰️  Features

- Pack-bundled profiles/skills, Lua footer status pill, break config<->rules cycle
- Add inline /commands, turn lifecycle hooks, profile persistence, and card UX
- Add higher-level session profiles with live switching, tool/skill filters, and permission overlays
- Add partial cancel output, Lua tool hooks, and tree-sitter bash permissions

### <!-- 1 -->🐛 Bug Fixes

- Wire profile write grants to jail, follow dotfile symlinks, and harden frontmatter/Lua parsing
- Prevent mode/model leaks, clamp thinking, harden parsing, and clear stale TUI state

### <!-- 2 -->🚜 Refactor

- Use rune for in-process shell permission parsing

### Profiles

- Harden resume/lag sync, model/thinking/helper overrides, normal-mode alt+p, and strict spawn schema

## [0.8.4] - 2026-11-25

### <!-- 0 -->⛰️  Features

- Compile AGENTS.md/CLAUDE.md rules into magi.deny and magi.ask

## [0.8.3] - 2026-11-25

## [0.8.3] - 2026-11-25

### <!-- 0 -->⛰️  Features

- Redesign permission prompt and login float, fix float clicks and NixOS devShell jail

## [0.8.2] - 2026-11-24

### <!-- 0 -->⛰️  Features

- Scope model picker and account floats for subscriptions

## [0.8.1] - 2026-11-22

### <!-- 0 -->⛰️  Features

- Add adapters and login UI

### <!-- 1 -->🐛 Bug Fixes

- Allow tokio 1.54's AsyncFd deprecation
- Tell a rebound socket by more than inode

### <!-- 6 -->🧪 Testing

- Read exe once exec has finished
- Make the stalled socket overflow
- Allow a full backlog time to drain

### <!-- 7 -->⚙️ Miscellaneous Tasks

- Publish to cache.bresilla.com

### Build

- Take tokio 1.54.1

## [0.8.0] - 2026-10-29

### <!-- 0 -->⛰️  Features

- Render the memory catalog as context

### <!-- 7 -->⚙️ Miscellaneous Tasks

- Take the later develop work
- Carry later develop work
- Carry uncommitted develop work

## [0.7.5] - 2026-10-16

### <!-- 0 -->⛰️  Features

- Fold any block, list only unpinned
- Running blocks survive reattach
- Running blocks, pinned and found again
- A surface may draw in its own block
- Transcript as a stack of cached blocks
- Coloured labels, header on the body
- Double-line header, spaced dash seam
- Dashed seam inside a block
- Draw every entry as a block

### <!-- 1 -->🐛 Bug Fixes

- Say what a call was given once

### Build

- Move to 1.96

## [0.7.4] - 2026-10-15

### <!-- 9 -->◀️ Revert

- Magi's flake is magi alone

## [0.7.3] - 2026-10-15

### Build

- Ship magi with its siblings

## [0.7.2] - 2026-10-15

### <!-- 1 -->🐛 Bug Fixes

- Send only a smaller request on refusal

### <!-- 5 -->🎨 Styling

- What clippy 1.95 asks for

### Build

- Move to rustc 1.95

## [0.7.1] - 2026-10-14

### <!-- 7 -->⚙️ Miscellaneous Tasks

- Reproducible across build dirs

## [0.7.0] - 2026-10-14

### <!-- 0 -->⛰️  Features

- :env and :source session variables
- Live details and tail attach
- Route child approvals to the parent
- MCP tools supplied through casper
- Models as a table with prices
- Attach images to prompts and results

### <!-- 3 -->📚 Documentation

- Images, MCP, agents and environment
- Image as a tools role extension

### <!-- 6 -->🧪 Testing

- Role checks in a file of their own

### <!-- 7 -->⚙️ Miscellaneous Tasks

- Recipes for the new feature suites

## [0.6.1] - 2026-10-14

### <!-- 3 -->📚 Documentation

- The model role's spend cap

## [0.6.0] - 2026-10-14

### <!-- 0 -->⛰️  Features

- Key each session's balthasar serve
- Handle:call frames family calls

### <!-- 1 -->🐛 Bug Fixes

- Sweep given dirs of dead sessions
- Send print and warn to the log
- Bound Lua-to-JSON by nodes, bytes, cycles
- Hide the metatable errors share
- Refuse precompiled chunks everywhere
- Hold every VM under a memory ceiling
- Refuse __gc metatables and drop debug
- Hold a sealed frame's length to the cap
- Read a published key, retry once
- End an unrecorded turn on an error
- Find a sibling by the runtime rule
- Bind only in a private directory
- Spill per project and hand it to the jail
- Let a screen go when it stops reading
- A command value is never an option
- Open beneath the root with openat2
- A reply that breaks closes the connection
- Read leave to spawn off the session
- Replay a row cut to fit a frame
- Leave no lock file beside a live socket
- Hand reports in by message; given to all
- Take a killed balthasar's lock files too
- Count what a failed or retried try cost
- Sums saturate rather than wrap
- Private log files, no arguments or secrets
- Write chosen.json whole, under a lock
- Private runtime dirs, safe XDG only
- A deadline on every sibling a session asks
- Read a tenant on a clock and reap it
- Keep serving through accept errors and lag
- Unlink a socket only when it is stale
- Drain balthasar's stderr as it comes
- A panic or a bad report ends one turn
- End options before a brief or an id
- Hand the stop secret over in a file
- A session's controller holds its key
- Never wedge, lose or overflow a record
- Cap, deadline and uid check on family calls
- Dial the session's own melchior socket
- Saturate usage sums
- Stop a command tool on cancel
- Cap frames, check family and descriptors
- Intersect a child's handed-down grants
- Pass the session's NERV_GIVEN
- Write atomically, privately, escaped
- Private editor scratch and spill files
- Restore the terminal on a panic
- Show control characters, survive tiny frames
- Resolve the tools program once
- Judge argv by program, strip capability
- Gate and write on real paths, no links
- Ask by tool name, and web by host
- Read programs and hosts strictly
- Mask a tool's brief and way back
- Run each call once, keyed, cancellable
- Keep the network open, guard home writes
- Run a project file as budgeted data
- Never auto-approve run-later files

### <!-- 2 -->🚜 Refactor

- No panics in menus and the prompt
- No panics in the beacon and charts
- No panics in text and table drawing
- No panics on input in the transcript
- No panics on input in the editor
- No panics on input
- No panics on input
- Mark the helpers that may panic
- No panics on input
- Sum usage with Usage::plus
- One runtime rule, peer check, secret file
- One record of where melchior listens

### <!-- 3 -->📚 Documentation

- Name the walker's bounds without links
- Name the new sandbox refusals
- The memory key and socket families
- Balthasar's agent is its spawn env's
- One contract in all four
- Releases and the ai-nerv Nix cache
- Say what the sockets and grants now do
- No link to a private item
- Name hexe and oslo sockets
- Frames, sockets, deadlines, callers

### <!-- 4 -->⚡ Performance

- Insert a paste in one splice
- Grow a message in place per delta

### <!-- 5 -->🎨 Styling

- Comments describe the block
- One if for the jail's shared tmp
- Keep comments within the budget
- Say what, not why

### <!-- 6 -->🧪 Testing

- Leave no given dir behind
- Wait out ETXTBSY on the key fake
- One gate-family in all four
- Hold both VMs to an allowlist
- A one-slice chunk meets the ceiling
- A keyed write through handle:call
- A stand-in serve leaves no sleep
- Skip the live probe with its reason
- Wire gate checks the cap and dir rule
- A 9 and a 15 MiB observe end to end
- Wait for a stand-in to finish its exec
- Late stderr neither kills nor blocks
- Let integration tests expect and index
- Wait out ETXTBSY in the refresh fixture
- Run the corpus on the door and magi.lua
- Fork and stop from inside a session
- Wait out a busy tenant script
- Skip stop against an older melchior
- A trace never replaces its entry
- Wait out ETXTBSY before running a stand-in

### <!-- 7 -->⚙️ Miscellaneous Tasks

- Develop into harden-w4
- Develop into harden-w3
- Pin actions by commit
- Publish tagged builds to ai-nerv
- Harden core

### Build

- Enable flakes for the dev shell
- Cargo deny and audit in verify and CI
- Read the version from Cargo.toml
- Nix-build, nix-check, download check
- A static package with its config
- Hold the expect and indexing denials
- Deny expect and indexing outside tests
- Check arithmetic overflow
- Quote shell words, audit offline
- Unwind on panic

## [0.5.5] - 2026-09-29

## [0.5.4] - 2026-09-29

## [0.5.3] - 2026-09-29

### <!-- 1 -->🐛 Bug Fixes

- Enforce reports and refresh models

## [0.5.2] - 2026-09-23

### <!-- 1 -->🐛 Bug Fixes

- Refit on overflow and settle held jobs

## [0.5.1] - 2026-09-23

### <!-- 1 -->🐛 Bug Fixes

- Hold same-model helpers until the turn ends

## [0.5.0] - 2026-09-23

### <!-- 1 -->🐛 Bug Fixes

- Offer tools unlocked mid-prompt
- Let the turn reach the model first

## [0.4.0] - 2026-09-23

### <!-- 0 -->⛰️  Features

- Enforce the request boundary

## [0.3.0] - 2026-09-21

### <!-- 0 -->⛰️  Features

- One main model, a helper for each kind of work
- The dot under the pointer wears its colour
- Melchior and casper get their floats
- Clear what a directory remembers
- Balthasar's float, with tabs
- A tool may put a question to magi
- :rename names a session for good
- Del twice puts a run away, :archives removes it
- Say the model as initials and its name
- Open the history blocks into rules
- Open the boxes into rules
- A role for finding contradictions
- A card for who is asked, and on what terms
- A permission prompt you can read at a glance
- A schema goes as one to a model that decides
- A verdict shape either kind of model can fill
- The mode command and its key are listed
- The judge's view is said plainly
- Ask, edits, auto and locked, with a judge
- Summary, notes and curate fall to memory
- The client can attach from the end
- Say when recording stops and resumes
- A waiting tool says so on its row
- Report by verb, named by role
- Session lifecycle and context fixes
- Ask the upstream that answered last
- --resume-run continues one run by id
- Notes run beside the turn by default
- --logs writes the family's every step
- Notes view, plan fallback, slot split
- Log each layout and helper job
- Layouts and helper jobs in trace, context
- Balthasar lays out every request

### <!-- 1 -->🐛 Bug Fixes

- A fixture the kernel called busy
- Let a job say how much it may reason
- Ask for the roles balthasar now asks about
- Say which roles can actually be run
- A tool row says what was asked for
- Let go of an upstream that failed
- Remember keeps facts, not rules
- Count tokens by kind of character
- The shared tmp is on disk, not in memory
- A lead is told a helper is lost
- A sender is named by role and id
- A cut-off turn ends when the session does
- A permission is always magi's own picker
- Open questions survive a look elsewhere
- The picker offers runs, not subagents
- Leave to write is leave to read
- A snapshot never outgrows its frame
- A helper keeps its own upstream
- Replay in pages; a named run is never lost
- One budget per prompt, awaited on exit
- A resumed run goes on in its transcript
- --attach refuses -p rather than ignore it
- Each session gives its siblings its own
- A wake arrives as melchior's message
- Ask the answer's shape in words
- The recording scribe takes a child's key
- Ask for no reasoning unless configured
- A child is told by its own environment
- Pin stated rules, drop run-bound detail
- Helpers answer without reasoning
- Read every job, report before exit
- Run jobs a layout handed out

### <!-- 6 -->🧪 Testing

- Scripted models keep no notes
- One run, one transcript per agent
- Layouts against a live balthasar

## [0.2.0] - 2026-09-15

### <!-- 0 -->⛰️  Features

- A cost view across models and agents
- A sectioned model card with providers
- Sibling marks rest as a star, light a dot
- Sibling dots flicker like a drive lamp
- Sibling dots rest dim and flash alone
- Draw a change's ground from the palette
- Two bouncing shimmer bands, slower
- Float surfaces, sibling flash, ctrl keys
- Model card, roles, colours and highlighting
- View-only attach and sibling dots
- Deferred tools unlocked by lookup
- Breathing border while a turn runs
- Coordinator model and drivable attach
- Tell a spawned child to report back
- Interactive coordinator wakes on child signal
- Working sweep as separate segments
- Working scan sweeps edges, not the ring
- Magi.may_spawn to pre-authorise spawning
- Crew phase and wake-storm guard
- Headless interrupt and watch reaction
- Phase signals, wake, clickable panel
- --attach <id> opens watching another agent
- The footer crew control opens the tree
- Live status in the agents tree
- A :agents panel drawing the run as a tree
- Give the jail a project-shared /tmp
- Reach casper over its socket door
- Agent and memory reach both doors
- On by default, network kept open
- Landlock walls when bwrap is absent
- Magi.shell gets the seccomp filter too
- A child may be started without leave to spawn
- The two jails mask the same stores
- A reach grant excludes the machine's insides
- A builtin that starts a child, jailed shell
- A tool to start a child agent
- A child's grants narrow to its parent's
- Magi.isolation jails tool commands by grant
- Fill the tools role from magi.tools
- A role says when it cannot be filled
- Look for the memory role by its role name
- The twins agree, and the fake speaks it
- Name the role, not the program
- What a program is for, as a contract
- One typed reply, on every verb
- A comment describes the block
- Every crate takes the workspace denials
- One Lua VM, and it is sandboxed
- A session with no terminal, startable by hand
- Start a child agent of this session
- Move the screen between agents with the arrows
- Learn each peer's id, role and screen
- File scratch under the run and the agent
- Room at the bottom left for the crew control
- Name this session's balthasar, and its own id
- Obey the whole plan, and read history back
- The wheel scrolls the float that has focus
- A click off the float closes it
- One rounded border, scan follows focus, fixed size
- One rounded border, and the scan follows the focus
- A slot that opens, closes and shows it is pressed
- What a session spent, by command or by click
- A permission reaches the memory layer too
- An info pane, with :trace and :graph in it
- Context has suppliers, not one supplier
- Discover, acknowledge and version the surface
- Speak either encoding, read whichever came back
- Tie the memory layer to this process

### <!-- 1 -->🐛 Bug Fixes

- Guess diff colours only for a diff
- Rgb for code and diff colours
- Allow 200 rounds of tool use
- Keep what a tool painted for the screen
- Shimmer one step darker
- Shimmer darkens within the palette
- Wake summary only from inbox, no confabulation
- Keep spawn prompt out of the run grant check
- Tighten the wake prompt
- Resume and keep wait for the store
- Ask the model role's program
- Sessions is core, and a silent resume is not
- A fault names the role, not balthasar
- The memory verbs are magi's to declare
- A served library nobody declared is kept
- A failed read drops the connection
- A slow store is not a refusal
- A write waits, and is not thrown away
- Started means answering, not bound
- A call keeps its own answer
- The schema and the argv agree
- An interrupt ends the ask it stopped
- One profile, and the leaks cwd missed
- Say when a prompt cannot be kept
- The sandbox refuses to half-apply itself
- A prompt is not lost to the hang-up behind it
- A question outranks the surface holding the screen
- A cell is not a square, and a pane wears four
- The arrows moved, then the list was rebuilt
- The spill test raced its siblings for the directory
- Tell a spawn-per-call sibling on every spawn
- A removed package must be forgotten
- A discovered tool must reach the session
- A chained command is not that program
- Guard the grant key a project file can set

### <!-- 2 -->🚜 Refactor

- Cut process/mcp and the peers
- Drop magi.shell, Ops::shell and jail
- Drop magi's read/write/edit floor
- Casper module becomes supplier
- Balthasar decides the cut, magi applies it
- Balthasar holds the session, and nothing else does
- Remove the :graph view

### <!-- 3 -->📚 Documentation

- Casper's socket door, and its jail
- Name casper's file tools accurately
- Magi ships no tools; casper does
- How a tools program is configured
- The roles a configuration may name
- One line for the readiness probe
- The export corpus is not an answer
- The tool door, and the gate that knows it
- Describe the block, drop the argument
- Describe the block, drop the argument
- Two intra-doc links that never resolved
- Describe the block, drop the argument
- Describe the block, drop the argument
- Describe the block, drop the argument
- Cut the argument
- Describe the block, drop the argument
- The gate table names every gate
- Magi keeps no transcript of its own
- Casper's declarations are an installed file
- Link the wiring walkthrough

### <!-- 6 -->🧪 Testing

- Family_live starts its own balthasar
- Scribe_live starts its own balthasar
- A silent balthasar fails, not skips
- A second program fills the tools role
- Pin the role lookup at each site
- A shim fills memory, and a session runs
- The report reads by role
- A corpse socket nothing can inherit
- Drive the desync from both sides
- A call keeps its own answer
- The answer belongs to its own call
- Kill the sleep, not the shell above it
- Bound every read of a sibling's pipe
- The suite leaves no files or processes behind

### <!-- 7 -->⚙️ Miscellaneous Tasks

- Default to deepseek-v4-flash
- Drop gate-deny and unused deps
- Delete the stubs nothing reads
- Ignore balthasar's session stores
- Merge develop to main
- A run can be started by hand
- Merge main to develop

## [0.1.0] - 2026-09-06

### <!-- 1 -->🐛 Bug Fixes

- The dev shell evaluates on aarch64

