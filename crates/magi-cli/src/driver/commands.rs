//! The colon commands, and what running one does to the UI. Everything the UI can do without the
//! session is one arm here; anything that needs the session leaves as a [`UiCommand`] instead.

use crate::app::App;
use magi_proto::UiCommand;

/// Whether a colon command asked the UI to detach, close, stop the session, or send a command.
#[derive(Debug, PartialEq)]
pub(super) enum Control {
    Continue,
    Detach,
    Quit,
    Stop,
    /// Something only the session can do.
    Send(UiCommand),
}

/// Run a colon command locally, or turn it into a [`UiCommand`] for the session.
pub(super) fn run_command(input: &str, app: &mut App) -> Control {
    match input.split_whitespace().next().unwrap_or_default() {
        ":detach" | ":d" => Control::Detach,
        ":quit" | ":q" => Control::Quit,
        ":stop" | ":kill" | ":quitall" | ":qa" => Control::Stop,
        // Clears both the view and what the model is shown, on whichever session is on screen; the
        // branch is journalled, so the record survives.
        ":clear" => {
            app.clear_view();
            Control::Send(UiCommand::Branch { keeps: Some(0) })
        }
        // Neither asks the daemon: the trace has been recorded since the session started, and what a
        // turn spent is on the entries already here.
        ":trace" => {
            app.show_trace();
            Control::Continue
        }
        ":cost" => {
            app.show_cost();
            Control::Continue
        }
        ":login" => app.open_logins().map_or(Control::Continue, Control::Send),
        // As the session last reported it: balthasar lays each request out, and says so.
        ":context" => {
            app.show_context();
            Control::Continue
        }
        // balthasar's float, which the footer dot also opens: a control only the pointer can reach
        // is one nobody finds twice.
        ":memory" | ":balthasar" => {
            app.show_memory(0);
            match app.memory_opened() {
                Some(ask) => Control::Send(ask),
                None => Control::Continue,
            }
        }
        ":crew" | ":melchior" => {
            app.show_crew(0);
            Control::Continue
        }
        ":tools" | ":casper" => {
            app.show_tooling(0);
            Control::Continue
        }
        // Opened at once and filled when the memory layer answers; the notes are the session's to ask.
        ":notes" => {
            app.show_notes();
            Control::Send(UiCommand::Memory {
                verb: "notes".to_owned(),
                arg: serde_json::json!({}),
            })
        }
        // The session's to change: the gate is there, and every screen is told.
        ":mode" => Control::Send(UiCommand::SetMode {
            mode: input.split_whitespace().nth(1).unwrap_or("next").to_owned(),
        }),
        ":profile" | ":profiles" => match input.split_whitespace().nth(1) {
            None => {
                app.open_profile_picker();
                Control::Continue
            }
            Some("next") => match app.next_profile() {
                Some(name) => Control::Send(UiCommand::SetProfile { name }),
                None => {
                    app.show_notice(
                        "No profiles configured. Add `magi.profiles` in init.lua or `~/.config/magi/profiles/*.md`."
                            .to_owned(),
                    );
                    Control::Continue
                }
            },
            Some(name) => Control::Send(UiCommand::SetProfile {
                name: name.to_owned(),
            }),
        },
        // What it shows is the session's, and arrives with every snapshot: opened here.
        ":permission" | ":perm" => {
            app.show_permission();
            Control::Continue
        }
        ":agents" => {
            app.show_agents();
            Control::Continue
        }
        ":help" => {
            app.show_help();
            Control::Continue
        }
        ":skills" => Control::Send(app.refresh_workflows()),
        ":env" | ":source" => Control::Send(UiCommand::Environment(magi_proto::Environment {
            source: input.split_whitespace().next() == Some(":source"),
            input: input
                .trim_start()
                .split_once(char::is_whitespace)
                .map_or("", |(_, rest)| rest.trim())
                .to_owned(),
        })),
        // With a name it is the session's to do: only it knows the catalog and whether the name
        // reaches anything.
        ":model" => match input.split_whitespace().nth(1) {
            Some(name) => Control::Send(UiCommand::SetModel {
                name: name.to_owned(),
            }),
            None => {
                app.open_model_picker_refreshing();
                Control::Send(UiCommand::RefreshModels)
            }
        },
        ":think" => match input.split_whitespace().nth(1) {
            Some(level) => Control::Send(UiCommand::SetThinking {
                level: level.to_owned(),
            }),
            None => {
                app.open_thinking_picker();
                Control::Continue
            }
        },
        // Named, it asks about that one; alone, it offers the list. Nothing goes without an answer.
        ":reset" => {
            app.open_reset_picker(input.split_whitespace().nth(1));
            Control::Continue
        }
        ":permissions" => Control::Send(UiCommand::DeclareNeeds),
        ":resume" => {
            app.open_session_picker();
            Control::Continue
        }
        ":archives" | ":archive" => {
            app.open_archive_picker();
            Control::Continue
        }
        _ if input.split_whitespace().next() == Some(":rename") => {
            let name = input.trim_start()[":rename".len()..].trim();
            app.rename_session(name);
            Control::Continue
        }
        ":rewind" => match input.split_whitespace().nth(1) {
            None => Control::Send(UiCommand::Branch { keeps: None }),
            Some(n) => match n.parse() {
                Ok(keeps) => Control::Send(UiCommand::Branch { keeps: Some(keeps) }),
                Err(_) => {
                    app.show_notice(format!(":rewind takes a number, not {n:?}"));
                    Control::Continue
                }
            },
        },
        _ => {
            app.show_notice(format!("unknown command: {input}"));
            Control::Continue
        }
    }
}

/// Leaving, in both of vim's spellings.
#[cfg(test)]
mod quitting {
    use super::{Control, run_command};
    use crate::app::App;

    #[test]
    fn environment_commands_keep_expansions_for_the_session_host() {
        for (text, source, input) in [
            (":env KEY=new_val:$KEY", false, "KEY=new_val:$KEY"),
            (":source \"/some/weird file\"", true, "\"/some/weird file\""),
        ] {
            let command = run_command(text, &mut App::new());
            assert_eq!(
                command,
                Control::Send(magi_proto::UiCommand::Environment(
                    magi_proto::Environment {
                        source,
                        input: input.into()
                    }
                ))
            );
        }
    }

    fn leaves(input: &str) -> bool {
        matches!(
            run_command(input, &mut App::new()),
            Control::Quit | Control::Stop | Control::Detach
        )
    }

    #[test]
    fn opening_models_always_requests_refresh_even_when_empty() {
        let mut app = App::new();
        for _ in 0..2 {
            assert_eq!(
                run_command(":model", &mut app),
                Control::Send(magi_proto::UiCommand::RefreshModels)
            );
            assert!(app.overlay.is_some());
        }
        assert_eq!(
            run_command(":model ollama/new", &mut app),
            Control::Send(magi_proto::UiCommand::SetModel {
                name: "ollama/new".into()
            })
        );
    }

    #[test]
    fn detach_quit_and_stop_spellings() {
        for said in [":d", ":detach"] {
            assert_eq!(run_command(said, &mut App::new()), Control::Detach);
        }
        for said in [":q", ":quit"] {
            assert_eq!(run_command(said, &mut App::new()), Control::Quit);
        }
        for said in [":qa", ":quitall", ":stop", ":kill"] {
            assert_eq!(run_command(said, &mut App::new()), Control::Stop);
        }
    }

    #[test]
    fn nothing_else_does() {
        for said in [":quite", ":qq", ":quitter", ":clear", "q", "quit", ""] {
            assert!(!leaves(said), "{said:?} left");
        }
    }

    #[test]
    fn the_popup_offers_both() {
        // The help is built from this list, so a command offered here is a command documented there.
        let offered: Vec<String> = magi_tui::complete::commands()
            .into_iter()
            .map(|c| c.value)
            .collect();
        assert!(offered.iter().any(|c| c == ":detach"), "{offered:?}");
        assert!(offered.iter().any(|c| c == ":stop"), "{offered:?}");
        assert!(offered.iter().any(|c| c == ":quit"), "{offered:?}");
        assert!(offered.iter().any(|c| c == ":quitall"), "{offered:?}");
    }
}
