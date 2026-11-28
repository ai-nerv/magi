# Extending any of them

One page. It is the same shape in all four programs, so what you learn adding a tool to magi is
what you already know when you add a wire protocol to melchior.

The rule underneath everything here: **the last declaration of a name wins.** Every registrar
replaces by identity, so the load order *is* the precedence, and `after/plugin/` is how you
override something you did not write.

---

## 1. Where the file goes

```
~/.config/<program>/plugin/yours.lua                          alphabetical, each on its own
~/.local/share/<program>/site/pack/*/start/*/plugin/*.lua      installed packages
~/.config/<program>/after/plugin/yours.lua                     the last word
```

For `magi`, an installed package under `~/.local/share/magi/site/pack/*/start/*/` may also bundle
`profiles/*.md` and `skills/<name>/SKILL.md` alongside `plugin/*.lua`. All three are hashed and
gated by `magi acknowledge`, and load beneath your own `~/.config/magi/` files so local overrides win.

`<program>` is `magi`, `casper`, `melchior` or `balthasar`. Make the directory if it is not
there. Nothing else needs telling: there is no registration and no entry point to edit.

**A file under `site/pack/` is one exception.** Your own `plugin/` files run on sight; a package
you fetched runs once you have said it may:

```
<program> acknowledge
```

That records the SHA-256 of every installed file in `<config>/installed.json`. One that is not in
the manifest, or whose digest no longer matches, does not run -- and the program says which and
what to type. Run it after installing or updating anything.

That last part is the point. Requiring an edit to your own `init.lua` to enable somebody's
package makes every package a merge conflict with your configuration.

Working examples live in each repository under `examples/plugin/`. They are run by that
repository's test suite, so an example that does not load fails the build rather than wasting
your afternoon.

**casper's thirteen live in `~/.config/casper/tools.lua`**, like every other sibling's
declarations. `oslo make install` puts them there and overwrites them on every install, so keep
your own in `plugin/` or `after/plugin/`, which it never touches. Editing `tools.lua` changes the
tools on the next call — no rebuild.

To switch one off without writing any Lua, tell casper from magi's config:

```lua
magi.casper = { tools = { dino = { off = true }, birdy = { hidden = true } } }
```

`off` removes it entirely; `hidden` keeps it runnable and takes it out of what the model is shown.
magi passes this on every casper spawn, because casper is one process per call — see `FAMILY.md`.

The table is keyed by the name of whatever fills the `tools` role, so with `magi.tools =
"workbench"` it is `magi.workbench = { … }`. It arrives in `MAGI_TOOLS_CONFIGURE`, and in
`CASPER_CONFIGURE` as well for the casper that predates the role.

---

## 2. What you may do in one

A plugin runs in the program's own Lua VM, with the sandbox on. `os.execute` and `io.popen` are
gone; so is `io` entirely, along with `require`, `dofile` and `loadfile`. That is not "a config
must never run anything" — it is that spawning outside the seam happens with nothing checking the
path, nothing asking the person, and nothing bounding what comes back.

What you use instead:

| program | to run something | to touch a file |
|---|---|---|
| magi | — it runs nothing; a tool that runs a command belongs in casper | `magi.fs.write(path, text)`, `magi.fs.ls(dir)` |
| casper | `casper.exec(program, { args })` — a list, so there is no shell in between | its declared tools |
| melchior | — | `melchior.fs` |
| balthasar | — | `balthasar.fs` |

**magi runs no commands.** Reading, writing, editing and running are the tools program's — casper's
— so a tool that does something to the machine is declared there, not in magi (see `ROLES.md`). magi
keeps `magi.fs.write`/`magi.fs.ls` only so a config can find a sibling's socket and record a small
file; `magi.fs.write` goes through the permission gate and answers `nil, why` rather than raising.

magi refuses a few more things, as casper, melchior and balthasar do. `debug` is gone, because it
reaches past every other refusal. A precompiled chunk is refused, as a file or as a string handed
to `load`: only source is loaded. `setmetatable` refuses a metatable carrying `__gc`, and
`getmetatable` answers `nil` for a userdata, because no finalizer ever runs. A chunk is stopped
once the VM holds more than 512 MiB, the way it is stopped once it runs too long. A value handed
back as JSON may not contain itself, nest more than 32 tables deep or grow past a size limit, and
each of those is an error that says which. `print` and `warn` write to magi's log
(`MAGI_DEBUG_LOG`, or `NERV_LOG` under `magi --logs`), never to the screen the session is drawn
on.

A file that raises costs itself and nothing else. Your package failing is reported on stderr and
skipped; the program's own configuration failing is fatal, because a config that will not parse
has not expressed an intention.

What magi tells a file about itself:

| | |
|---|---|
| `magi.self` | the path of the running binary, so a config can name a peer magi ships rather than hope the right one is on `PATH` |
| `magi.session` | which session this is, for a tool that has to name one — balthasar's `scroll` reads part of *a* session's history and there is more than one |
| `magi.balthasar_at` | where this session's balthasar listens |

**`magi.session` is absent outside a session**, and that is the useful part: `magi tools` builds a
VM to list what is declared, and so does every config test. A tool that needs the id should be
declared inside `if magi.session then` rather than invent one — that is what the shipped `history`
tool does.

**Pass `magi.balthasar_at` to anything that talks to balthasar.** Its client falls back to the
newest socket in the runtime directory when nobody says which, and the newest is a neighbour's as
often as not the moment a project has two windows open. magi starts its own balthasar and knows
where it put it:

```lua
balthasar.fetch({ tool = "balthasar", path = magi.balthasar_at }, "recall", "the deploy command")
```

---

## 3. The registrars

### magi — a tool

```lua
magi.tool("name", {
  description = "what it does, in the model's terms",
  parameters = { type = "object", properties = { … }, required = { … } },
  transport = { kind = "lua" },       -- the body is the `run` below, in this VM
  needs = "run",                      -- read | write | run | reach; omit if it touches nothing
  run = function(args)                -- return { content = … } or { content = …, is_error = true }
    …
  end,
})
```

A result may also carry `images = { { data = "<base64>", media_type = "image/png" } }`: at most
four, each PNG, JPEG, GIF, WebP or BMP and at most 128 KiB before encoding. A result that breaks
those limits loses its images and is marked failed, with the reason appended to its content.

`transport` is not optional and there is no default: a tool with a `run` and no transport is
refused at load with "missing field `transport`", because the registry has no way to guess that
the function is the point. The other kinds are declarations rather than code — `command` spawns
one program per call with the arguments in argv, `casper` hands the call to casper.

Lua and command tool declarations may set `strict = "prefer"` or `strict = "require"`
to request provider-side constrained arguments. Omit it for legacy sampling. A required
policy needs an explicit `capabilities.strict_tools = true` from the selected model role;
Magi refuses before forwarding an ask if the role does not confirm it. Melchior separately
checks the schema and protocol before credentials or inference networking. A preferred
policy can fall back without changing the original tool schema.

Strict conversion represents optional properties as nullable required fields. For opted-in
tools, both execution paths restore optional nulls to omissions/defaults during validation.
Required fields, explicitly nullable values, original transcript arguments and permission
checks retain their meaning. The structured-answer schema is a separate setting.

### magi — a watcher

```lua
magi.watch("name", { run = function(event) … end })
```

### magi — a hook (tools & turns)

```lua
magi.hook("name", {
  tools = { "shell", "edit" },           -- optional filter for tool hooks; omit for all tools
  before = function(tool, args)          -- return { deny = "reason" } or { args = rewritten }
    …
  end,
  after = function(tool, args, out)      -- return string or { content = …, is_error = … }
    …
  end,
  before_turn = function(ctx)            -- ctx = { model, profile, iteration, prompt }
    return { system = "extra prompt", notice = "optional notice", status = "tag" }
  end,
  after_turn = function(ctx)             -- ctx = { model, profile, iteration, text, ok, cancelled }
    return { continue = "follow-up prompt", aside = "…", notice = "…", status = false }
  end,
})
```

### magi — an inline `/command`

```lua
magi.command("goal", {
  description = "Keep working autonomously until complete",
  run = function(ctx)                    -- ctx = { name, args, prompt, cleaned, aside, profile, model }
    return {
      prompt = ctx.cleaned,              -- optional rewritten prompt (defaults to ctx.cleaned)
      aside = "…",                       -- optional turn instructions beside the prompt
      notice = "…",                      -- optional UI notice
      status = "goal 1/12",              -- optional footer status pill (string sets, false/"" clears)
      handled = false,                   -- true handles locally without calling the model
    }
  end,
})
```

Inline `/command` tokens work anywhere inside a prompt in insert mode (e.g. `"fix tests /goal"` or `"/goal stop"`), complete on `/`, and share VM state with `magi.hook`. See `examples/plugin/goal.lua`.

Told after the fact, answered with nothing: a watcher cannot change a result and cannot fail one.
Branch on `event.kind` and nothing else — a watcher written when there was one kind of event
assumed every event had a `tool` field, and that is now wrong.

| `kind` | carries |
|---|---|
| `session.opened` | `id`, `resumed` |
| `turn.began` | `model` |
| `turn.ended` | `model`, `took_ms`, `ok` |
| `tool.finished` | `tool`, `arguments`, `is_error` |
| `permission.asked` | `verb`, `about` |
| `permission.answered` | `verb`, `about`, `allowed` |
| `context.compacted` | `dropped`, `kept` |
| `provider.retried` | `mind`, `attempt`, `of`, `delay_ms` |

### casper — a tool

```lua
casper.tool("name", {
  description = "…",
  parameters = { … },
  needs = "read",
  run = function(args)                -- { said = … } or { said = …, failed = true }
    local done = casper.exec("jq", { args.filter, args.path })
    …
  end,
})
```

`said` is what the model reads and should be plain. `shown` is what the person sees and may carry
colour — and a tool never names a colour, it names what its output *means* (`added`, `keyword`,
`path`) and the harness resolves that against its own palette.

### melchior — a provider or a wire protocol

```lua
melchior.provider("id", { name = …, api = …, base_url = …, auth = …, models = { … } })
melchior.api("id", { endpoint = …, headers = …, request = …, on_event = … })
```

`api` names a protocol, not a vendor. `melchior.apis` is the registry and is readable, so a
dialect that differs from a shipped one in one function borrows the other three rather than
forking eight hundred lines.

### balthasar — a source or a section

```lua
balthasar.source("id", { sessions = …, meta = …, line = … })
balthasar.section("id", { weight = …, order = …, tiers = …, where = …, render = … })
```

A source answering `nil` means "not one of ours", which is what keeps a glob that catches a
neighbouring program's file harmless.

---

## 4. What a project file may not do

A `.magi.lua` or `.balthasar.lua` arrives with a checkout, and cloning a repository must not be a
way to run code. Those files run in a VM of their own with no socket, no filesystem, no
environment and no `load`, under an instruction budget and a memory ceiling (16 MiB in magi),
and may *choose* among what your own configuration offers. In magi that is `magi.model` (but not
the `safety` helper), `magi.thinking` and `magi.ui`. Any other setting, a tool, a watcher or a `magi.load` is refused by name, and the
session does not start.

`magi.trusted = { "/home/you/work" }` in your own configuration lifts that for directories you
vouch for, ancestors included. It is a decision that belongs to a person, made once, in the file
only they can edit.

---

## 5. Talking to another one of them

Every program prints its own client library:

```
balthasar client > /dev/null       # plain Lua, ready to load
melchior client
magi client                        # `lua-api` is the older name for the same thing
casper client                      # a refusal: casper is reached by spawning it with a call
```

Do not keep a copy. The library and the surface it talks to ship together, and a copy that has
fallen behind fails quietly — magi kept 631 lines of balthasar's, and a stale one removed every
memory tool from every session on a machine without saying anything.

Inside magi the siblings' libraries are already loaded and available to a tool as it declares
itself, so this is only for programs outside the family.

---

## 6. Checking it

```
<program> verbs            what it answers, on each of its doors
<program> needs            what a coordinator may set
<program> acknowledge      clear the installed packages, and list what it took
magi doctor                what a session actually composed, without starting one
```

`FAMILY.md` is the contract these implement, and `gate-family.sh` is what holds them to it.

## 7. What is stable

`<program> verbs` reports `surface`, which is the version of everything in section 3. It is **1**
in all four.

It goes up only when something already published stops working. Adding a registrar, a field or an
event does not move it — a file written against 1 keeps running. Renaming one, removing one, or
changing what a field means does. If your plugin cares, read it and refuse rather than failing
halfway:

```lua
-- at the top of your file
local surface = 1  -- what this was written against
```

Stable at surface 1:

| | |
|---|---|
| magi | `magi.tool`, `magi.watch`, `magi.load`, `magi.fs`, `magi.json`, `magi.stream`, and the eight event kinds |
| casper | `casper.tool`, `casper.exec`, `casper.paint`, `casper.theme`, and `said` / `shown` / `failed` |
| melchior | `melchior.provider`, `melchior.api`, `melchior.apis`, `melchior.json`, `melchior.fs`, and the four functions a protocol owes |
| balthasar | `balthasar.source`, `balthasar.section`, `balthasar.json`, `balthasar.fs`, `balthasar.load`, and the three functions a source owes |

Not stable, and will change without the number moving: anything not named above, the exact wording
of a description, and the contents of the shipped configuration.

## 8. Unified sessions, detach/attach, and `magi serve`

Every `magi` session runs as an independent headless host process — there is no split between TUI
and headless sessions. The TUI (`magi`), `magi attach [id]`, `magi serve` (Web UI / Quickshell), and
multiple concurrent UIs (up to 64 per session) all attach to the same live `.host` Unix socket:

- `magi` — spawns a detached session host and attaches the TUI as a client.
- `magi --headless` — starts the exact same session host without opening a TUI.
- `magi sessions` (`magi ls`) — lists all live sessions on this machine.
- `magi attach [id]` (`magi --attach <id>`) — attaches a TUI to an existing session (`--view-only`
  for a read-only mirror that never counts as an approver).
- `magi stop <id>` — gracefully stops a live session.
- `magi fork --role <r> --profile <p> --cwd <dir> --worktree "<prompt>"` (and the `spawn` tool) —
  starts a full subagent session with any configured profile (matching profile names activate
  automatically), optional working directory or isolated git worktree, barrier-coalesced parent
  wakeups, and labeled permission forwarding (`role/id: tool`, or local prompts whenever a UI is
  attached directly to that subagent).
- Inside the TUI:
  - `:detach` / `:d` (or closing the terminal / `SIGHUP`) — disconnects the TUI while the session
    keeps running.
  - `:quit` / `:q` — detaches if another UI is attached (or `--view-only`); stops the session when
    you are the last UI.
  - `:stop` / `:kill` / `:qa` — stops the session for all UIs.

Sessions default to `--on-unattended judge` (consult the configured second-model judge when no
approving UI is attached, falling back to parking `PermissionAsked` in `Pending` until any UI
attaches and answers). Pass `--on-unattended park` to always hold approvals for a UI, or
`--on-unattended deny` to refuse immediately.

Run `magi serve` to expose all live sessions to external UIs such as a Web UI, Quickshell
(Wayland/QML), or scripts over two local transports simultaneously:

- **HTTP/1.1 + WebSocket JSON** (`--bind 127.0.0.1:7780`, Bearer token auto-generated in
  `$XDG_RUNTIME_DIR/magi/gateway.token` mode `0600`, `--allow-origin` for extra CORS origins):
  - `GET /v1/health`
  - `GET /v1/sessions`, `POST /v1/sessions`, `GET /v1/sessions/:id`, `DELETE /v1/sessions/:id`
  - `POST /v1/sessions/:id/command`, `GET /v1/sessions/:id/files?q=...`, `GET /v1/sessions/:id/history`
  - `WS /v1/sessions/:id/stream?from_cursor=0&watch=false&draws=false` (1:1 `UiCommand` ↔ `HarnessEvent` JSON)
  - `WS /v1/events?deltas=false` (global multiplexed feed across all running sessions)
- **Unix socket NDJSON** (`--unix $XDG_RUNTIME_DIR/magi/gateway.sock`, `SO_PEERCRED` same-user auth):
  - Line-delimited JSON commands (`{"req":1,"command":"..."}`): `ping`, `list_sessions`, `inspect`,
    `spawn_session`, `stop_session`, `send` (`body: <UiCommand>`), `subscribe_all`, and bidirectional
    `attach`.
