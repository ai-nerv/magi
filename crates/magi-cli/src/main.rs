//! The magi UI process: one multi-call binary, so out-of-process pieces ship as a single artifact.

mod acp;
mod agent_events;
mod app;
mod attachments;
mod balthasar;
mod child;
mod clipboard;
mod config;
mod details;
mod doctor;
mod driver;
mod driving;
mod external_editor;
mod forking;
mod help;
mod history;
mod host;
mod keying;
mod keys;
mod logging;
mod melchior;
mod models;
mod offered;
mod opening;
mod paths;
mod print;
mod rules;
mod session;
mod terminal;
mod tools;
mod ui;
mod verbs;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Parser)]
#[command(name = "magi", about = "A coding agent for Linux", version)]
struct Cli {
    /// Socket to connect to; defaults to one named for the working directory.
    #[arg(long, global = true)]
    socket: Option<PathBuf>,

    /// Continue this directory's most recent session instead of starting one.
    #[arg(short, long, global = true)]
    resume: bool,

    /// Continue one run by its id, as `--resume` continues the newest.
    #[arg(long, global = true, value_name = "RUN")]
    resume_run: Option<String>,

    /// Open on another agent in this project, by its id — e.g. a `--headless` one — and drive it:
    /// what you type goes to it. `alt+.` / the agents panel move on. Same as starting here and
    /// stepping onto it.
    /// Not with `-p`, which would start a session of its own rather than drive this one.
    #[arg(long, value_name = "ID", conflicts_with = "print")]
    attach: Option<String>,

    /// With `--attach`: watch only. Nothing typed or clicked changes a session, so the agents are
    /// driven some other way — by their own prompts, the API, or another screen.
    #[arg(long, requires = "attach")]
    view_only: bool,

    /// Print the answer and exit, instead of opening the UI.
    #[arg(short, long)]
    print: bool,

    /// Serve this session with no terminal, and stay reachable until something ends it.
    #[arg(long)]
    headless: bool,

    /// Unattended approval policy for headless sessions: `judge` (default), `park`, or `deny`.
    #[arg(long, value_name = "POLICY")]
    on_unattended: Option<String>,

    /// Which process this session must not outlive. `magi fork` sets it; implies `--headless`.
    #[arg(long, hide = true, value_name = "PID")]
    tied: Option<u32>,

    #[arg(long, hide = true, requires_all = ["headless", "tied"])]
    acp_config: bool,

    #[arg(long, hide = true)]
    agent_event_bootstrap: bool,

    #[arg(long, hide = true)]
    event_child: bool,

    /// What this session is for, in one word. `main` when nothing says. Written in at birth.
    #[arg(long, value_name = "NAME")]
    role: Option<String>,

    /// Higher-level session profile from `magi.profiles` or `~/.config/magi/profiles/*.md`.
    #[arg(long, value_name = "NAME")]
    profile: Option<String>,

    /// What that role means, in a sentence a coordinator can route by.
    #[arg(long, value_name = "TEXT")]
    role_description: Option<String>,

    /// Answer in JSON. The default, and taken on every verb so a sibling may pass it blind.
    #[arg(long, global = true)]
    json: bool,

    /// Answer in CBOR rather than JSON.
    #[arg(long, global = true)]
    cbor: bool,

    /// Write every step this session and every sibling it starts take into one file. Named, that
    /// file; alone, one under `$XDG_STATE_HOME/nerv/logs`, said on start.
    #[arg(long, global = true, value_name = "FILE", num_args = 0..=1, default_missing_value = "")]
    logs: Option<PathBuf>,

    /// The same as `--logs` with no file named.
    #[arg(short, long, global = true)]
    verbose: bool,

    /// What to ask. Submitted on start; without it the UI opens empty.
    prompt: Option<String>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Serve the multi-transport headless gateway (HTTP/WebSocket JSON + Unix NDJSON).
    Serve {
        /// TCP address for HTTP/WebSocket API (default `127.0.0.1:7780`).
        #[arg(long, value_name = "ADDR")]
        bind: Option<std::net::SocketAddr>,
        /// Disable the HTTP/WebSocket TCP listener.
        #[arg(long)]
        no_http: bool,
        /// Path for the Unix socket NDJSON listener (default `$XDG_RUNTIME_DIR/magi/gateway.sock`).
        #[arg(long, value_name = "PATH")]
        unix: Option<PathBuf>,
        /// Disable the Unix socket NDJSON listener.
        #[arg(long)]
        no_unix: bool,
        /// Path to the `0600` bearer token file (auto-generated if absent).
        #[arg(long, value_name = "PATH")]
        token_file: Option<PathBuf>,
        /// Extra allowed CORS/WebSocket `Origin` headers (repeatable; localhost allowed by default).
        #[arg(long = "allow-origin", value_name = "ORIGIN")]
        allow_origin: Vec<String>,
    },
    /// Serve the experimental ACP transport over stdio pipes.
    #[command(hide = true)]
    Acp,
    /// Print the Lua client library for magi's own surface, as one plain-Lua file to `require`.
    #[command(alias = "client")]
    LuaApi,
    /// Every verb this program answers, on each of its doors.
    Verbs,
    /// Start a child session of this one, and print what it is called.
    ///
    /// melchior names it and mints the secret that makes it stoppable; magi starts the process.
    Fork {
        /// What the child is for, in one word. `main` when nothing says. Given at birth.
        #[arg(long)]
        role: Option<String>,
        /// What that role means, in a sentence a coordinator can route by.
        #[arg(long)]
        role_description: Option<String>,
        /// What the child should get on with. Without it, it comes up idle and waits to be told.
        prompt: Option<String>,
    },
    /// List the tools the model can call, and how each is reached.
    Tools,
    /// Acknowledge the installed packages, so they may run.
    ///
    /// A package under `site/pack/` runs once you have said it may, and stops when it changes.
    Acknowledge,
    /// Compile rules in AGENTS.md / CLAUDE.md into enforced magi.deny and magi.ask grants.
    Rules {
        /// Persist the compiled rules for this project under your configuration directory.
        #[arg(long, conflicts_with_all = ["clear", "lua"])]
        apply: bool,
        /// Remove previously applied rules for this project.
        #[arg(long, conflicts_with_all = ["apply", "lua"])]
        clear: bool,
        /// Print compiled rules as a Lua snippet for init.lua instead of applying them.
        #[arg(long, conflicts_with_all = ["apply", "clear"])]
        lua: bool,
    },
    /// Say what a session here would be made of, without starting one.
    Doctor,
    /// List the providers and models magi knows about.
    Models {
        /// Include providers with no credential set.
        #[arg(long)]
        all: bool,
    },
    /// Serve a recorded session so the UI can be developed without a model.
    FakeHost {
        /// JSONL recording to replay.
        #[arg(long)]
        replay: PathBuf,
        /// Milliseconds between events.
        #[arg(long, default_value_t = 60)]
        pace_ms: u64,
    },
}

/// Not `#[tokio::main]`: melchior names this session in the prologue, and the run and agent are
/// taken from that name, so it is settled before balthasar is spawned.
fn main() -> std::process::ExitCode {
    match execute() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(why) => {
            if !why.is::<ReportedFailure>() {
                eprintln!("Error: {why:?}");
            }
            std::process::ExitCode::FAILURE
        }
    }
}

#[derive(Debug)]
struct ReportedFailure;
impl std::fmt::Display for ReportedFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("reported failure")
    }
}
impl std::error::Error for ReportedFailure {}

struct Execution {
    opening: Option<opening::Opening>,
    _events: Option<magi_host::events::collection::runtime::Scope>,
}
impl Drop for Execution {
    fn drop(&mut self) {
        magi_tools::supplier::shutdown();
        balthasar::stop();
    }
}

fn execute() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    if args
        .next()
        .is_some_and(|arg| arg == magi_host::images::WORKER_ARG)
    {
        anyhow::ensure!(
            args.next().is_none(),
            "image worker takes only a bounded stdin request"
        );
        return magi_host::images::worker().map_err(anyhow::Error::msg);
    }
    let cli = Cli::parse();
    if cli.agent_event_bootstrap {
        if !(matches!(cli.command, Some(Command::Fork { .. }))
            || cli.command.is_none() && cli.headless && cli.event_child)
        {
            anyhow::bail!("child event bootstrap requires a native child launch");
        }
        agent_events::receive()?;
    }
    if matches!(cli.command, Some(Command::Acp))
        && (cli.socket.is_some()
            || cli.resume
            || cli.resume_run.is_some()
            || cli.json
            || cli.cbor
            || cli.print
            || cli.headless
            || cli.tied.is_some()
            || cli.acp_config
            || cli.agent_event_bootstrap
            || cli.event_child
            || cli.role.is_some()
            || cli.profile.is_some()
            || cli.role_description.is_some()
            || cli.attach.is_some()
            || cli.view_only
            || cli.prompt.is_some())
    {
        anyhow::bail!("ACP does not accept native session or output-format flags");
    }
    logging::begin(cli.logs.as_deref(), cli.verbose)?;
    // A verb this program does not have is a refusal like any other: on stdout, in the reply
    // shape, at exit 0, naming what was asked for. See FAMILY.md.
    if let Some(word) = unknown_verb(&cli) {
        verbs::say(
            &magi_ipc::family::Reply::refused(format!(
                "no such call: {word}; `magi -p {word}` sends it as a prompt instead"
            )),
            verbs::As::asked(cli.json, cli.cbor),
        );
        return Ok(());
    }
    // Only a session has a prologue, so an argument error arrives without a layer being started.
    let mut opening =
        match (cli.command.is_none() && !(cli.print && cli.prompt.is_none())).then(|| {
            opening::Opening::begin(
                cli.socket.clone(),
                cli.tied.filter(|_| cli.acp_config),
                cli.event_child,
                melchior::Role {
                    name: cli.role.as_deref(),
                    description: cli.role_description.as_deref(),
                },
            )
        }) {
            Some(Err(why)) => {
                eprintln!("magi: {why}");
                return Err(ReportedFailure.into());
            }
            Some(Ok(opening)) => Some(opening),
            None => None,
        };
    let mut execution = Execution {
        _events: opening.as_mut().and_then(|opening| opening.events.take()),
        opening,
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let outcome = runtime.block_on(run(cli, execution.opening.take()));
    drop(runtime);
    outcome
}

async fn run(cli: Cli, opening: Option<opening::Opening>) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let how = verbs::As::asked(cli.json, cli.cbor);
    // Only for the replay host and a socket named by hand; every real session names its own.
    let socket = cli
        .socket
        .clone()
        .unwrap_or_else(|| magi_ipc::socket_for(&cwd));

    match cli.command {
        Some(Command::Serve {
            bind,
            no_http,
            unix,
            no_unix,
            token_file,
            allow_origin,
        }) => {
            let bin = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("magi"));
            let mut cfg = magi_gateway::Config::defaults(bin);
            if no_http {
                cfg.bind = None;
            } else if let Some(addr) = bind {
                cfg.bind = Some(addr);
            }
            if no_unix {
                cfg.unix = None;
            } else if let Some(path) = unix {
                cfg.unix = Some(path);
            }
            if let Some(path) = token_file {
                cfg.token_file = path;
            }
            cfg.allow_origins = allow_origin;
            magi_gateway::serve(cfg).await?;
            Ok(())
        }
        Some(Command::Acp) => acp::stdio().await,
        // Bare, the library as source, because that is what a person redirecting it into a file
        // wants; framed when an encoding is named, with the source as the single value.
        Some(Command::LuaApi) => {
            if how.framed() {
                verbs::say(
                    &magi_ipc::family::Reply::of(magi_lua::client::CLIENT.into()),
                    how,
                );
            } else {
                print!("{}", magi_lua::client::CLIENT);
            }
            Ok(())
        }
        Some(Command::Verbs) => {
            verbs::print(how);
            Ok(())
        }
        Some(Command::Acknowledge) => {
            config::acknowledge(how);
            Ok(())
        }
        Some(Command::Rules { apply, clear, lua }) => {
            rules::run(apply, clear, lua, how);
            Ok(())
        }
        Some(Command::Fork {
            role,
            role_description,
            prompt,
        }) => forking::fork(
            role.as_deref(),
            role_description.as_deref(),
            prompt.as_deref(),
        ),
        Some(Command::Tools) => {
            tools::print(how)?;
            Ok(())
        }
        Some(Command::Doctor) => {
            doctor::print(how);
            Ok(())
        }
        Some(Command::Models { all }) => {
            models::print(all, how).await;
            Ok(())
        }
        Some(Command::FakeHost { replay, pace_ms }) => {
            let recording = magi_testkit::Recording::load(&replay).await?;
            eprintln!(
                "magi fake-host: {} events on {}",
                recording.len(),
                socket.display()
            );
            let listener = magi_ipc::bind(&socket).await?;
            let harness = magi_testkit::FakeHarness::new(recording, Duration::from_millis(pace_ms));
            harness.serve(listener).await?;
            Ok(())
        }
        // Journalled like any other session, so a `-p` answer is resumable.
        None if cli.print => {
            let Some(prompt) = cli.prompt else {
                anyhow::bail!("`-p` needs a prompt: magi -p \"…\"");
            };
            let Some(opening) = opening else {
                anyhow::bail!("a session's prologue did not run before the runtime");
            };
            let loaded = opening.loaded;
            // Held for the run, so its socket is up while the turn is.
            let _layer = opening.started;
            let environ = inherited(loaded.as_ref(), &opening.named);
            // Named in the prologue, because melchior publishes it there — see [`opening`].
            let key = opening.key;
            let socket = opening.socket;
            // Reaped even when it will not serve: `start` refuses after convening balthasar.
            let _phase = match host::start(
                &socket,
                resuming(cli.resume, cli.resume_run.clone()),
                &cwd,
                loaded.as_ref(),
                &environ,
                host::Named {
                    key: &key,
                    run: opening.run.as_deref(),
                    agent: opening.agent.as_deref(),
                    load: opening.load.as_deref(),
                    profile: cli.profile.as_deref(),
                    unattended: magi_host::catalog::Unattended::Deny,
                },
            )
            .await
            {
                Ok(phase) => phase,
                Err(why) => {
                    balthasar::stop();
                    return Err(why);
                }
            };
            let reader = attachments::Reader::of(
                loaded
                    .as_ref()
                    .map(crate::config::tooling)
                    .unwrap_or_default(),
            );
            let outcome = print::run(&socket, prompt, &reader).await;
            // Before the socket goes: the turn's own flush runs on a task this exit can outrun.
            magi_host::drain().await;
            balthasar::stop();
            host::done(&socket);
            let outcome = outcome?;
            print::report(&outcome);
            if outcome.failed() {
                return Err(ReportedFailure.into());
            }
            Ok(())
        }
        None => {
            // The configuration, the layer and this session's name, settled before the runtime.
            let Some(opening) = opening else {
                anyhow::bail!("a session's prologue did not run before the runtime");
            };
            let loaded = opening.loaded;
            let project = opening.project;
            let started = opening.started;
            let environ = inherited(loaded.as_ref(), &opening.named);

            // Named after a key nothing else shares; named after the directory, a second `magi` in
            // the same place joined the first. Settled in the prologue — see [`opening`].
            let key = opening.key;
            let socket = opening.socket;
            // Reaped even when it will not serve: `start` refuses after convening balthasar.
            let (phase_watch, spent_watch) = match host::start(
                &socket,
                resuming(cli.resume, cli.resume_run.clone()),
                &cwd,
                loaded.as_ref(),
                &environ,
                host::Named {
                    key: &key,
                    run: opening.run.as_deref(),
                    agent: opening.agent.as_deref(),
                    load: opening.load.as_deref(),
                    profile: cli.profile.as_deref(),
                    unattended: resolve_unattended(&cli)?,
                },
            )
            .await
            {
                Ok(phase) => phase,
                Err(why) => {
                    balthasar::stop();
                    return Err(why);
                }
            };
            // The same session either way: bound, announced and recorded before anything looks.
            let ran = if headless(&cli) {
                child::run(
                    &socket,
                    cli.prompt,
                    started,
                    cli.tied,
                    phase_watch,
                    spent_watch,
                    cli.acp_config,
                )
                .await
            } else {
                driver::run(
                    &socket,
                    cli.prompt,
                    loaded,
                    &project,
                    started,
                    driver::Launch {
                        attach: cli.attach,
                        view_only: cli.view_only,
                        profile: cli.profile,
                    },
                )
                .await
            };
            // Not on a signal: the session is this process, so only this process ending ends it.
            magi_host::drain().await;
            balthasar::stop();
            host::done(&socket);
            ran
        }
    }
}

/// Everything this session starts inherits this, under melchior's own names for the variables.
/// Empty when there is no name, because a tool that invented one would sign as a session that does
/// not exist. The agent variables are deliberately absent: the memory layer reads the agent out of
/// the *connecting* process's environment, and the memory tools run in this process's own Lua VM.
fn inherited(
    loaded: Option<&crate::config::Loaded>,
    named: &str,
) -> std::collections::BTreeMap<String, String> {
    let mut environ = loaded.map(crate::config::environ).unwrap_or_default();
    if let Ok(value) = std::env::var("MAGI_MELCHIOR_PARENT") {
        environ.insert("MAGI_MELCHIOR_PARENT".to_owned(), value);
    }
    // The stop secret is taken out of its file now and kept here, never handed on.
    let _ = melchior::stop_token();
    environ.remove(melchior::TOKEN_VAR);
    environ.remove(melchior::TOKEN_FILE);
    let mut parts = named.split('/');
    if let (Some(project), Some(role), Some(id)) = (parts.next(), parts.next(), parts.next()) {
        environ.insert("MAGI_MELCHIOR_PROJECT".to_owned(), project.to_owned());
        environ.insert("MAGI_MELCHIOR_ROLE".to_owned(), role.to_owned());
        environ.insert("MAGI_MELCHIOR_ID".to_owned(), id.to_owned());
    }
    // The `agent` tool is a separate process from the one holding the socket, and both must agree.
    if let Some(talk) = talk(loaded) {
        environ.insert(melchior::TALK.to_owned(), talk.to_owned());
    }
    // Which process this session *is*: `magi fork` runs a shell or two below it and cannot tell.
    environ.insert(
        crate::forking::SESSION_PID.to_owned(),
        std::process::id().to_string(),
    );
    environ
}

fn resuming(resume: bool, run: Option<String>) -> Option<Option<String>> {
    run.map(Some).or(resume.then_some(None))
}

fn resolve_unattended(cli: &Cli) -> Result<magi_host::catalog::Unattended> {
    if let Some(raw) = cli.on_unattended.as_deref() {
        return magi_host::catalog::Unattended::parse(raw).ok_or_else(|| {
            anyhow::anyhow!("unknown --on-unattended {raw:?}; use judge, park, or deny")
        });
    }
    Ok(if cli.headless && cli.tied.is_none() {
        magi_host::catalog::Unattended::JudgeThenPark
    } else {
        magi_host::catalog::Unattended::Deny
    })
}

fn unknown_verb(cli: &Cli) -> Option<&str> {
    let word = cli.prompt.as_deref()?;
    let bare = cli.command.is_none()
        && !cli.print
        && !cli.resume
        && cli.resume_run.is_none()
        && !cli.headless
        && cli.on_unattended.is_none()
        && cli.tied.is_none()
        && cli.role.is_none()
        && cli.profile.is_none()
        && cli.role_description.is_none()
        && cli.socket.is_none();
    (bare && verb_shaped(word)).then_some(word)
}

/// Whether a word is shaped like a verb: lowercase, digits, and single inner hyphens.
fn verb_shaped(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_lowercase())
        && !word.ends_with('-')
        && !word.contains("--")
        && word
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Whether this session comes up without a terminal. `--tied` implies `--headless`.
fn headless(cli: &Cli) -> bool {
    cli.headless || cli.tied.is_some()
}

/// How far this session may reach: passed through unparsed, since the levels are the layer's.
fn talk(loaded: Option<&crate::config::Loaded>) -> Option<&str> {
    loaded.and_then(|l| l.config.string("agent_talk"))
}

/// Which lone words are verbs and which are prompts.
#[cfg(test)]
mod naming {
    use super::{Cli, unknown_verb, verb_shaped};
    use clap::Parser;

    fn asked(args: &[&str]) -> Option<String> {
        let mut line = vec!["magi"];
        line.extend_from_slice(args);
        let cli = Cli::try_parse_from(line).expect("parses");
        unknown_verb(&cli).map(str::to_owned)
    }

    #[test]
    fn a_bare_verb_shaped_word_is_a_verb() {
        assert_eq!(asked(&["no-such-verb"]).as_deref(), Some("no-such-verb"));
    }

    /// The probe a sibling makes must not start a session, and must not cost a turn.
    #[test]
    fn the_encoding_flags_do_not_make_it_a_prompt() {
        assert_eq!(asked(&["nope", "--json"]).as_deref(), Some("nope"));
        assert_eq!(asked(&["nope", "--cbor"]).as_deref(), Some("nope"));
    }

    /// `-p` opens a session of its own, so pointing it at another agent is refused, not ignored.
    #[test]
    fn attach_and_print_do_not_go_together() {
        assert!(Cli::try_parse_from(["magi", "--attach", "psi", "-p", "hi"]).is_err());
        assert!(Cli::try_parse_from(["magi", "--attach", "psi"]).is_ok());
    }

    #[test]
    fn a_named_run_is_resumed_over_the_newest() {
        assert_eq!(super::resuming(false, None), None);
        assert_eq!(super::resuming(true, None), Some(None));
        let named = Some("delta-rho-1".to_owned());
        assert_eq!(super::resuming(true, named.clone()), Some(named));
    }

    #[test]
    fn a_sentence_is_a_prompt() {
        assert_eq!(asked(&["fix the bug"]), None);
        assert_eq!(asked(&["Refactor"]), None, "a capital is prose");
        assert_eq!(asked(&["why?"]), None, "punctuation is prose");
    }

    /// `-p` says outright that the word is a prompt, and is the way to send a verb-shaped one.
    #[test]
    fn naming_a_prompt_keeps_it_a_prompt() {
        assert_eq!(asked(&["-p", "refactor"]), None);
    }

    /// Anything that shapes a session was typed by a person who meant a session.
    #[test]
    fn a_word_beside_a_session_flag_is_a_prompt() {
        assert_eq!(asked(&["-r", "continue"]), None);
        assert_eq!(asked(&["--role", "scout", "look"]), None);
        assert_eq!(asked(&["--headless", "go"]), None);
    }

    #[test]
    fn nothing_at_all_is_a_session_rather_than_a_verb() {
        assert_eq!(asked(&[]), None);
    }

    #[test]
    fn a_verb_is_lowercase_with_single_inner_hyphens() {
        assert!(verb_shaped("verbs") && verb_shaped("fake-host") && verb_shaped("sha256"));
        assert!(!verb_shaped("-lead") && !verb_shaped("trail-"));
        assert!(!verb_shaped("two--hyphens") && !verb_shaped("has space"));
    }
}

/// What a session hands its children, and what it must keep for itself.
#[cfg(test)]
mod inheriting {
    use super::*;

    #[test]
    fn the_three_melchior_names_go_to_everything_this_session_starts() {
        let environ = inherited(None, "magi/main/alpha-rho");
        assert_eq!(
            environ.get("MAGI_MELCHIOR_PROJECT").map(String::as_str),
            Some("magi")
        );
        assert_eq!(
            environ.get("MAGI_MELCHIOR_ROLE").map(String::as_str),
            Some("main")
        );
        assert_eq!(
            environ.get("MAGI_MELCHIOR_ID").map(String::as_str),
            Some("alpha-rho")
        );
    }

    /// A child that inherited its parent's agent would file its scratch in the parent's directory.
    #[test]
    fn the_agent_is_not_something_a_session_hands_its_children() {
        let environ = inherited(None, "magi/main/alpha-rho");
        assert!(
            !crate::balthasar::AGENT
                .iter()
                .any(|named| environ.contains_key(*named)),
            "a child inherited its parent's agent and would file scratch in its directory"
        );
    }

    /// What a child needs is the pid of the *session*, not of whichever shell is between them.
    #[test]
    fn the_process_this_session_is_goes_to_everything_it_starts() {
        let environ = inherited(None, "magi/main/alpha-rho");
        assert_eq!(
            environ.get(crate::forking::SESSION_PID).map(String::as_str),
            Some(std::process::id().to_string().as_str()),
            "a fork could not tell a child what to outlive"
        );
    }

    #[test]
    fn a_session_with_no_name_hands_down_none_of_them() {
        // A tool that invented a name would sign messages as a session that does not exist.
        let environ = inherited(None, "");
        assert!(!environ.contains_key("MAGI_MELCHIOR_ID"));
        assert!(
            !crate::balthasar::AGENT
                .iter()
                .any(|named| environ.contains_key(*named))
        );
    }

    /// The stop secret never goes to anything a session starts, from whichever variable it came.
    #[test]
    fn the_stop_secret_is_not_handed_down() {
        if std::env::var_os("MAGI_INHERIT_PROBE").is_some() {
            let environ = inherited(None, "magi/main/alpha-rho");
            assert!(!environ.contains_key(melchior::TOKEN_VAR), "{environ:?}");
            assert!(environ.values().all(|value| value != "deadbeef"));
            return;
        }
        let ran = std::process::Command::new(std::env::current_exe().expect("test binary"))
            .args(["--exact", "inheriting::the_stop_secret_is_not_handed_down"])
            .env("MAGI_INHERIT_PROBE", "1")
            .env(melchior::TOKEN_VAR, "deadbeef")
            .output()
            .expect("probe");
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stdout)
        );
    }
}
