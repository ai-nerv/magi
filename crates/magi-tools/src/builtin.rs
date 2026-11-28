//! The one builtin that reaches the harness: `spawn`, which starts a child session.
//!
//! magi runs no tools of its own. Reading, writing, editing and running commands are the tools
//! program's job — casper's — reached over the spawn link per call; see `ROLES.md`. `spawn` is not
//! a tool in that sense: it starts another *magi*, which is the harness's own coordination of its
//! agent tree, so it lives here rather than in casper.

use crate::{Cancel, Ops, Output, Tool};
pub mod observing;
use serde_json::{Value, json};

/// Register the one builtin that reaches the harness: `spawn`, which starts a child session.
/// `environ` is what a child process is told (`MAGI_MELCHIOR_*`, `MAGI_SESSION_PID`); without it a
/// root could not name itself to melchior. `kinds` are the roles the configuration describes.
pub fn install_spawn(
    registry: &mut crate::Registry,
    environ: &std::collections::BTreeMap<String, String>,
    kinds: &[Kind],
) {
    install_spawn_with(registry, environ, kinds, false);
}

/// Same as [`install_spawn`], optionally restricting spawned roles to those listed in `kinds`.
pub fn install_spawn_with(
    registry: &mut crate::Registry,
    environ: &std::collections::BTreeMap<String, String>,
    kinds: &[Kind],
    strict_kinds: bool,
) {
    let may_spawn = std::env::var(NO_SPAWN).is_err();
    let mut spawn = Spawn::new(environ.clone(), may_spawn, kinds.to_vec());
    spawn.strict_kinds = strict_kinds;
    registry.register(Box::new(spawn));
}

/// A role the configuration describes, as `spawn` offers it: what it is called, what it is for, and
/// whether a child in it may start children of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kind {
    pub name: String,
    pub description: String,
    pub delegate: bool,
}

/// The most of a role's description melchior will file with a child's name.
const DESCRIBED: usize = 280;

/// Set on a child started without leave to spawn its own; the child's `spawn` refuses while it is
/// there. Inherited, and only ever added going down the tree, so `delegate` narrows like a grant.
pub const NO_SPAWN: &str = "MAGI_NO_SPAWN";

/// The grants of the session that started a child, as JSON. The child intersects them with its own
/// configuration's, so it may do no more than its parent. Read once, when the child starts.
pub const GRANTS: &str = "MAGI_GRANTS";

/// Start a child agent of this session. The one builtin that reaches the harness: it runs the very
/// binary this session is — [`std::env::current_exe`], never `magi` off `$PATH`, which could be a
/// stale install — with `fork`, so melchior names the child and caps the tree and magi spawns it.
pub struct Spawn {
    /// What the child is told: the `MAGI_MELCHIOR_*` names and `MAGI_SESSION_PID`, so it can name
    /// itself to melchior and watch the session it belongs to.
    environ: std::collections::BTreeMap<String, String>,
    /// Whether this session was given leave to start children — see [`NO_SPAWN`].
    may_spawn: bool,
    /// The roles a child can be given by name, and the description that lists them for the model.
    kinds: Vec<Kind>,
    strict_kinds: bool,
    described: String,
}

/// What the model is told `spawn` does, before the configured roles are listed.
const DESCRIPTION: &str = "Start a child agent in this project to do one part of a larger task, \
alongside others. It sees none of your conversation, so `prompt` must be a complete brief. Returns \
the child's agent id, NOT an ask task handle. Check it with `agent` verb `status`, `who` set to \
that id, or `crew`; do not pass the id to `task`. You are woken when its turn finishes, and its \
report is delivered into your conversation automatically. The harness supplies a report even \
for an empty answer, interruption, or failure. A report alone does not mean delegated work is done. \
The tree has a depth and a breadth limit, and starting one past either is refused.";

impl Spawn {
    #[must_use]
    pub fn new(
        environ: std::collections::BTreeMap<String, String>,
        may_spawn: bool,
        kinds: Vec<Kind>,
    ) -> Self {
        let mut described = DESCRIPTION.to_owned();
        if !kinds.is_empty() {
            described.push_str(
                "\n\nRoles a child can be given as `role`, each with instructions of its own:",
            );
            for kind in &kinds {
                described.push_str(&format!("\n- `{}`: {}", kind.name, kind.description));
            }
        }
        Self {
            environ,
            may_spawn,
            kinds,
            strict_kinds: false,
            described,
        }
    }
}

impl Spawn {
    /// The `magi fork` argv for one child: its role, what the role is for, and after `--` the
    /// brief, so a brief that begins with a dash is never read as a flag.
    #[cfg(test)]
    fn argv(&self, role: Option<&str>, kind: Option<&Kind>, prompt: Option<&str>) -> Vec<String> {
        self.argv_with(role, kind, None, None, false, prompt)
    }

    fn argv_with(
        &self,
        role: Option<&str>,
        kind: Option<&Kind>,
        profile: Option<&str>,
        cwd: Option<&str>,
        worktree: bool,
        prompt: Option<&str>,
    ) -> Vec<String> {
        let mut argv = vec!["fork".to_owned()];
        if let Some(role) = role {
            argv.push(format!("--role={role}"));
        }
        // Filed by melchior with the child's name. Free text, so it is kept out of what the grant
        // sees, as the prompt is.
        if let Some(kind) = kind.filter(|kind| !kind.description.is_empty()) {
            let about: String = kind.description.chars().take(DESCRIBED).collect();
            argv.push(format!("--role-description={about}"));
        }
        if let Some(profile) = profile.map(str::trim).filter(|s| !s.is_empty()) {
            argv.push(format!("--profile={profile}"));
        }
        if let Some(cwd) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
            argv.push(format!("--cwd={cwd}"));
        }
        if worktree {
            argv.push("--worktree".to_owned());
        }
        // A task carries a closing line telling the child to report back to this session.
        if let Some(prompt) = prompt {
            argv.push("--".to_owned());
            argv.push(report_back(
                prompt,
                self.environ.get("MAGI_MELCHIOR_ID").map(String::as_str),
            ));
        }
        argv
    }
}

/// A child's task with mandatory final-report instructions.
fn report_back(prompt: &str, parent: Option<&str>) -> String {
    let tail = match parent {
        Some(who) => format!(
            "When you finish, you MUST hand in a report with the agent tool, verb `report`, \
             with the whole report in `message`. The harness notifies `{who}` automatically. \
             Report even if you found nothing, failed, or were blocked; state that explicitly. \
             Never send the report with `send`."
        ),
        None => "When you finish, you MUST hand in a report with the agent tool, verb `report`, \
                 with the whole report in `message`, even if there are no findings or work failed. \
                 The harness notifies your parent (`whoami` names it). Never use `send` for reports."
            .to_owned(),
    };
    format!("{prompt}\n\n{tail}")
}

impl Tool for Spawn {
    fn name(&self) -> &str {
        "spawn"
    }

    fn description(&self) -> &str {
        &self.described
    }

    fn parameters(&self) -> Value {
        let (role_schema, required) = if self.strict_kinds && !self.kinds.is_empty() {
            let allowed: Vec<&str> = self.kinds.iter().map(|k| k.name.as_str()).collect();
            (
                json!({
                    "type": "string",
                    "enum": allowed,
                    "description": "Required: one of the allowed roles listed above.",
                }),
                json!(["role", "prompt"]),
            )
        } else {
            (
                json!({
                    "type": "string",
                    "description": "What the child is for: one of the roles listed above, or any \
                                    one word like `backend` or `tests`.",
                }),
                json!(["prompt"]),
            )
        };
        json!({
            "type": "object",
            "properties": {
                "role": role_schema,
                "profile": {
                    "type": "string",
                    "description": "Optional session profile (`magi.profiles` or `profiles/*.md`) to run \
                                    this subagent with, e.g. `explorer` or `reviewer`. If omitted and \
                                    `role` matches a profile name, that profile is used automatically.",
                },
                "cwd": {
                    "type": "string",
                    "description": "Optional working directory for the subagent.",
                },
                "worktree": {
                    "type": "boolean",
                    "description": "If true, create an isolated git worktree at HEAD for this subagent so \
                                    parallel editors never collide on the same working tree.",
                },
                "prompt": {
                    "type": "string",
                    "description": "The complete brief: the goal, the files it owns and must stay \
                                    within, the interfaces or contract it must follow, constraints, \
                                    how to check its own work, and what to report back.",
                },
                "delegate": {
                    "type": "boolean",
                    "description": "Whether the child may start children of its own. Default true.",
                }
            },
            "required": required,
        })
    }

    fn run(&self, arguments: &Value, ops: &dyn Ops, cancel: &dyn Cancel) -> Output {
        if cancel.is_cancelled() {
            return Output::error("cancelled before this child was started");
        }
        // A session started without leave to spawn may not, however it was granted `run`.
        if !self.may_spawn {
            return Output::error(
                "this agent was started without leave to start its own children".to_owned(),
            );
        }
        let Ok(exe) = std::env::current_exe() else {
            return Output::error(
                "magi cannot find its own binary to start a child with".to_owned(),
            );
        };
        let role = arguments["role"].as_str();
        let profile = arguments["profile"].as_str();
        let cwd = arguments["cwd"].as_str();
        let worktree = arguments["worktree"].as_bool().unwrap_or(false);
        let prompt = arguments["prompt"].as_str();
        let effective_role = role.or(profile);
        let kind = effective_role.and_then(|r| self.kinds.iter().find(|kind| kind.name == r));
        if self.strict_kinds && kind.is_none() {
            let allowed: Vec<&str> = self.kinds.iter().map(|k| k.name.as_str()).collect();
            return Output::error(format!(
                "role {:?} is not allowed by the active profile; allowed agents: {}",
                effective_role.unwrap_or(""),
                allowed.join(", ")
            ));
        }
        // A child started with `delegate: false`, or in a role that may not, may not spawn in turn.
        let delegate = arguments["delegate"].as_bool().unwrap_or(true)
            && kind.is_none_or(|kind| kind.delegate);
        // What the `run` grant sees: binary, role, profile, and worktree — never the free-text prompt.
        let asked = format!(
            "{} {}",
            exe.display(),
            self.argv_with(effective_role, None, profile, None, worktree, None)
                .join(" ")
        );
        let mut shown = self.argv_with(effective_role, kind, profile, cwd, worktree, prompt);
        if let Err(why) = ops.allow(
            "spawn",
            &magi_proto::permit::Action::Run {
                command: asked,
                program: exe.display().to_string(),
            },
        ) {
            return Output::error(why);
        }
        let bootstrap = if cancel.is_cancelled() {
            None
        } else {
            observing::prepare()
        };
        if bootstrap.is_some() {
            shown.insert(0, "--agent-event-bootstrap".into());
        }
        let mut command = self.starting(&exe, &shown, ops, delegate);
        command
            .stdin(bootstrap.map_or_else(std::process::Stdio::null, std::process::Stdio::from))
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        match crate::command::capture(
            &mut command,
            "magi fork",
            std::time::Duration::from_secs(30),
            cancel,
        ) {
            Ok(out) if out.code == Some(0) => Output {
                content: out.out.trim().to_owned(),
                ..Output::default()
            },
            Ok(out) => Output::error(format!(
                "the child could not be started: {}",
                out.err.trim()
            )),
            Err(why) => Output::error(format!("magi fork could not be run: {why}")),
        }
    }
}

impl Spawn {
    fn starting(
        &self,
        exe: &std::path::Path,
        shown: &[String],
        ops: &dyn Ops,
        delegate: bool,
    ) -> std::process::Command {
        let mut command = std::process::Command::new(exe);
        command.args(shown).envs(&self.environ);
        if let Some(socket) = self.environ.get("MAGI_HOST_SOCKET") {
            command.env("MAGI_PARENT_HOST_SOCKET", socket);
        }
        if let Ok(held) = serde_json::to_string(&ops.held()) {
            command.env(GRANTS, held);
        }
        if !delegate {
            command.env(NO_SPAWN, "1");
        }
        command
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magi_model::scratch::Scratch;

    #[test]
    fn a_child_inherits_grants_and_routes_questions_to_its_immediate_parent() {
        let dir = scratch("inherit-parent");
        let grants = vec![magi_proto::permit::Grant {
            verb: "read".into(),
            scope: magi_proto::permit::Scope::Directory {
                path: dir.display().to_string(),
            },
        }];
        let ops = crate::ops::Real::gated(
            dir.to_path_buf(),
            crate::permit::Ledger::with(grants.clone()),
            std::sync::Arc::new(crate::approve::DenyAll),
        );
        let spawn = Spawn::new(
            std::collections::BTreeMap::from([
                ("MAGI_HOST_SOCKET".into(), "/parent.host".into()),
                ("MAGI_PARENT_HOST_SOCKET".into(), "/grandparent.host".into()),
            ]),
            true,
            Vec::new(),
        );
        let command = spawn.starting(std::path::Path::new("magi"), &["fork".into()], &ops, false);
        let env: std::collections::BTreeMap<_, _> = command
            .get_envs()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.expect("value").to_string_lossy().into_owned(),
                )
            })
            .collect();
        assert_eq!(env["MAGI_PARENT_HOST_SOCKET"], "/parent.host");
        assert_eq!(
            serde_json::from_str::<Vec<magi_proto::permit::Grant>>(&env[GRANTS]).expect("grants"),
            grants
        );
        assert_eq!(env[NO_SPAWN], "1");
    }

    fn scratch(name: &str) -> Scratch {
        Scratch::new("magi-spawn", name)
    }

    #[test]
    fn magi_has_no_floor_and_install_spawn_adds_only_spawn() {
        // magi registers no tools of its own — the floor comes from casper now. The one builtin is
        // spawn, and it is not there until install_spawn adds it.
        let mut registry = crate::Registry::new();
        assert_eq!(registry.len(), 0, "magi's registry starts empty");
        install_spawn(&mut registry, &std::collections::BTreeMap::new(), &[]);
        assert_eq!(registry.len(), 1);
        assert!(
            registry.get("spawn").is_some(),
            "install_spawn did not register spawn"
        );
    }

    #[test]
    fn spawn_describes_agent_status_not_task_handle_polling() {
        let spawn = Spawn::new(std::collections::BTreeMap::new(), true, Vec::new());
        let description = spawn.description();
        assert!(
            description.contains("NOT an ask task handle"),
            "{description}"
        );
        assert!(description.contains("`status`"), "{description}");
        assert!(description.contains("report alone"), "{description}");
    }

    #[test]
    fn a_child_cannot_be_started_without_a_brief() {
        // A child with no prompt comes up with nothing to do and nothing to report, so the schema
        // refuses the call before the tool runs.
        let spawn = Spawn::new(std::collections::BTreeMap::new(), true, Vec::new());
        let refused = crate::schema::check(&json!({ "role": "backend" }), &spawn.parameters());
        assert!(refused.is_err(), "a spawn with no prompt was accepted");
        let taken = crate::schema::check(&json!({ "prompt": "build it" }), &spawn.parameters());
        assert!(
            taken.is_ok(),
            "a spawn with a prompt was refused: {taken:?}"
        );
    }

    #[test]
    fn spawn_asks_before_it_starts_a_child_and_starts_none_when_refused() {
        // A denying gate refuses the run before any process is started: the result is an error and
        // no child was forked.
        let dir = scratch("denied");
        let ops = crate::ops::Real::gated(
            dir.to_path_buf(),
            crate::permit::Ledger::new(),
            std::sync::Arc::new(crate::approve::DenyAll),
        );
        let out = Spawn::new(std::collections::BTreeMap::new(), true, Vec::new()).run(
            &json!({ "prompt": "do a thing" }),
            &ops,
            &crate::Uncancelled,
        );
        assert!(
            out.is_error,
            "a refused spawn must be an error: {}",
            out.content
        );
    }

    #[test]
    fn a_standing_run_grant_covers_a_spawn_whose_prompt_has_metacharacters() {
        // The gate is asked about the binary and role, not the child's prompt, so a `(` in the
        // prompt does not trip the chain guard and defeat a `run` grant that should stop the asking.
        use magi_proto::permit::{Decision, Grant, Scope};
        use std::sync::atomic::{AtomicBool, Ordering};

        struct Records(std::sync::Arc<AtomicBool>);
        impl crate::approve::Approver for Records {
            fn ask(&self, _tool: &str, _action: &magi_proto::permit::Action) -> Decision {
                self.0.store(true, Ordering::SeqCst);
                Decision::Deny
            }
        }

        let exe = std::env::current_exe().expect("a test binary path");
        let mut ledger = crate::permit::Ledger::new();
        ledger.take_on(vec![Grant {
            verb: "run".to_owned(),
            scope: Scope::Program {
                program: exe.display().to_string(),
            },
        }]);
        let asked = std::sync::Arc::new(AtomicBool::new(false));
        let dir = scratch("standing-grant");
        let ops = crate::ops::Real::gated(
            dir.to_path_buf(),
            ledger,
            std::sync::Arc::new(Records(std::sync::Arc::clone(&asked))),
        );
        Spawn::new(std::collections::BTreeMap::new(), true, Vec::new()).run(
            &json!({ "role": "scanner", "prompt": "look at the magi crate (the nerv repo)" }),
            &ops,
            &crate::Uncancelled,
        );
        assert!(
            !asked.load(Ordering::SeqCst),
            "a standing run grant should have covered the spawn without asking"
        );
    }

    #[test]
    fn a_task_tells_the_child_to_report_back_to_the_session_that_started_it() {
        let told = report_back("scan the magi crate", Some("alpha-mu"));
        assert!(
            told.starts_with("scan the magi crate"),
            "the task is kept: {told}"
        );
        assert!(
            told.contains("verb `report`"),
            "no reporting instruction: {told}"
        );
        assert!(told.contains("MUST"), "{told}");
        assert!(
            told.contains("`alpha-mu`"),
            "the parent is not named: {told}"
        );
        // Without a known parent it still says to report, by way of `whoami`.
        let rootless = report_back("do a thing", None);
        assert!(
            rootless.contains("whoami"),
            "no fallback recipient: {rootless}"
        );
    }

    #[test]
    fn a_child_without_leave_may_not_spawn() {
        // Started with `delegate: false` upstream, this session cannot start children whatever it
        // was granted — the refusal is before the gate is even consulted.
        let dir = scratch("no-leave");
        let ops = crate::ops::Real::new(dir.to_path_buf());
        let out = Spawn::new(std::collections::BTreeMap::new(), false, Vec::new()).run(
            &json!({ "prompt": "x" }),
            &ops,
            &crate::Uncancelled,
        );
        assert!(
            out.is_error,
            "a child without leave spawned anyway: {}",
            out.content
        );
        assert!(out.content.contains("without leave"), "{}", out.content);
    }

    #[test]
    fn the_configured_roles_are_offered_by_name_and_what_they_are_for() {
        let reviewer = Kind {
            name: "reviewer".to_owned(),
            description: "reads a change".to_owned(),
            delegate: false,
        };
        let offered = Spawn::new(std::collections::BTreeMap::new(), true, vec![reviewer]);
        assert!(
            offered.description().contains("`reviewer`: reads a change"),
            "{}",
            offered.description()
        );
        let bare = Spawn::new(std::collections::BTreeMap::new(), true, Vec::new());
        assert!(!bare.description().contains("Roles"), "no roles, no list");
    }

    #[test]
    fn strict_kinds_refuses_roles_not_allowed_by_active_profile() {
        let dir = scratch("strict-kinds");
        let ops = crate::ops::Real::new(dir.to_path_buf());
        let mut spawn = Spawn::new(
            std::collections::BTreeMap::new(),
            true,
            vec![Kind {
                name: "explorer".to_owned(),
                description: "reads only".to_owned(),
                delegate: false,
            }],
        );
        spawn.strict_kinds = true;
        let schema = spawn.parameters();
        assert_eq!(schema["properties"]["role"]["enum"], json!(["explorer"]));
        assert_eq!(schema["required"], json!(["role", "prompt"]));
        let refused = spawn.run(
            &json!({ "role": "builder", "prompt": "edit everything" }),
            &ops,
            &crate::Uncancelled,
        );
        assert!(refused.is_error);
        assert!(
            refused
                .content
                .contains("not allowed by the active profile"),
            "{}",
            refused.content
        );
    }

    #[test]
    fn a_brief_that_begins_with_a_dash_is_still_the_brief() {
        let spawn = Spawn::new(std::collections::BTreeMap::new(), true, Vec::new());
        let argv = spawn.argv(Some("tests"), None, Some("--yes do it"));
        let ended = argv
            .iter()
            .position(|arg| arg == "--")
            .expect("options end");
        assert_eq!(argv.len(), ended + 2, "the brief alone follows: {argv:?}");
        assert!(argv[ended + 1].starts_with("--yes do it"), "{argv:?}");
        assert!(argv[..ended].iter().all(|arg| !arg.contains("do it")));
    }

    #[test]
    fn profile_cwd_and_worktree_flags_precede_prompt() {
        let spawn = Spawn::new(std::collections::BTreeMap::new(), true, Vec::new());
        let argv = spawn.argv_with(
            Some("explorer"),
            None,
            Some("explorer"),
            Some("/tmp/repo"),
            true,
            Some("inspect crate"),
        );
        let ended = argv.iter().position(|arg| arg == "--").expect("--");
        assert!(argv[..ended].contains(&"--role=explorer".to_owned()));
        assert!(argv[..ended].contains(&"--profile=explorer".to_owned()));
        assert!(argv[..ended].contains(&"--cwd=/tmp/repo".to_owned()));
        assert!(argv[..ended].contains(&"--worktree".to_owned()));
        assert!(argv[ended + 1].starts_with("inspect crate"));
    }
}
