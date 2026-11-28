//! The kinds of agent the configuration describes — their roles — under `magi.agents`. A role is
//! what a lead chooses a child by, what that child is told, and optionally its model and whether it
//! may start children of its own. `main` is the session nobody started. Not `magi.roles`: that one
//! names which program fills memory, tools and models.
//!
//! ```lua
//! magi.agents = {
//!   reviewer = {
//!     description = "Reviews a change for bugs; changes nothing.",
//!     prompt      = "You are a reviewer. ...",
//!     model       = "openrouter/...",  -- optional
//!     delegate    = false,             -- may it start children of its own; default true
//!   },
//! }
//! ```

use super::Loaded;
use std::collections::BTreeMap;

/// The role a session nobody started is in.
pub const MAIN: &str = "main";

/// One role, as the configuration describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Role {
    pub name: String,
    pub description: Option<String>,
    pub profile: Option<String>,
    pub prompt: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub helpers: BTreeMap<String, String>,
    pub skills_preload: Vec<String>,
    pub skills_allow: Option<Vec<String>>,
    pub mode: Option<magi_proto::judging::Mode>,
    pub allow: Vec<magi_proto::permit::Grant>,
    pub ask: Vec<magi_proto::permit::Grant>,
    pub deny: Vec<magi_proto::permit::Grant>,
    pub tools: magi_tools::ToolFilter,
    pub delegate: bool,
}

/// Every role the configuration describes, by name. An entry that is not a table is skipped.
#[must_use]
pub fn all(loaded: &Loaded) -> Vec<Role> {
    let Some(table) = loaded.config.get("agents").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    let text = |held: &serde_json::Map<String, serde_json::Value>, key: &str| {
        held.get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|said| !said.is_empty())
            .map(ToOwned::to_owned)
    };
    let mut roles: Vec<Role> = table
        .iter()
        .filter_map(|(name, value)| {
            let held = value.as_object()?;
            let mut model = text(held, "model");
            let mut thinking = text(held, "thinking");
            let helpers =
                super::profiles::parse_models(name, held.get("models"), &mut model, &mut thinking);
            let (skills_preload, skills_allow) = super::profiles::parse_skills(held.get("skills"));
            let (mode, allow, ask, deny) =
                super::profiles::parse_permissions(name, held.get("permissions"));
            let tools = super::profiles::parse_tool_filter(held.get("tools"));
            Some(Role {
                name: name.clone(),
                description: text(held, "description"),
                profile: text(held, "profile"),
                prompt: super::profiles::parse_prompt(name, held.get("prompt")),
                model,
                thinking,
                helpers,
                skills_preload,
                skills_allow,
                mode,
                allow,
                ask,
                deny,
                tools,
                delegate: held
                    .get("delegate")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(true),
            })
        })
        .collect();
    roles.sort_by(|one, two| one.name.cmp(&two.name));
    roles
}

/// The role this session is in: the first line of what melchior wrote in at birth, and `main` for
/// a session nobody started.
#[must_use]
pub fn own_name() -> String {
    std::env::var("MAGI_MELCHIOR_ROLE")
        .ok()
        .and_then(|said| {
            said.lines()
                .next()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(ToOwned::to_owned)
        })
        .unwrap_or_else(|| MAIN.to_owned())
}

/// What the configuration says about this session's own role, when it says anything.
#[must_use]
pub fn own(loaded: &Loaded) -> Option<Role> {
    let name = own_name();
    all(loaded).into_iter().find(|role| role.name == name)
}

/// The roles a child can be given, as `spawn` offers them: every one but `main`.
#[must_use]
pub fn kinds(loaded: &Loaded) -> Vec<magi_tools::builtin::Kind> {
    all(loaded)
        .into_iter()
        .filter(|role| role.name != MAIN)
        .map(|role| magi_tools::builtin::Kind {
            name: role.name,
            description: role.description.unwrap_or_default(),
            delegate: role.delegate,
        })
        .collect()
}

/// Append configured session profiles as spawnable kinds so subagents can use any profile directly.
pub fn append_profile_kinds(
    kinds: &mut Vec<magi_tools::builtin::Kind>,
    profiles: &[magi_host::profiles::Profile],
) {
    for profile in profiles {
        if profile.name == MAIN || kinds.iter().any(|k| k.name == profile.name) {
            continue;
        }
        kinds.push(magi_tools::builtin::Kind {
            name: profile.name.clone(),
            description: profile
                .description
                .clone()
                .unwrap_or_else(|| format!("Run with the `{}` profile.", profile.name)),
            delegate: profile.effective_tool_filter().allows("spawn"),
        });
    }
    kinds.sort_by(|a, b| a.name.cmp(&b.name));
}

/// What each role is for, by name, for the agents view.
#[must_use]
pub fn descriptions(loaded: &Loaded) -> BTreeMap<String, String> {
    all(loaded)
        .into_iter()
        .filter_map(|role| Some((role.name, role.description?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(config: &str) -> Loaded {
        let mut engine = magi_lua::Engine::new();
        engine.run(config, "test").expect("config");
        engine.harvest();
        Loaded {
            config: engine.config(),
            tools: Vec::new(),
            clients: Vec::new(),
        }
    }

    const TWO: &str = r#"magi.agents = {
        reviewer = { description = "reads a change", prompt = "Edit nothing.", delegate = false },
        main = { prompt = "Coordinate." },
    }"#;

    #[test]
    fn a_role_is_what_the_configuration_says_and_the_rest_defaults() {
        let roles = all(&loaded(TWO));
        let reviewer = roles
            .iter()
            .find(|r| r.name == "reviewer")
            .expect("reviewer");
        assert_eq!(reviewer.prompt.as_deref(), Some("Edit nothing."));
        assert!(!reviewer.delegate);
        let main = roles.iter().find(|r| r.name == "main").expect("main");
        assert!(main.delegate, "leave to delegate unless it says otherwise");
        assert_eq!(main.model, None);
    }

    #[test]
    fn main_is_not_a_role_a_child_can_be_given() {
        let offered = kinds(&loaded(TWO));
        let names: Vec<&str> = offered.iter().map(|kind| kind.name.as_str()).collect();
        assert_eq!(names, ["reviewer"]);
    }

    #[test]
    fn only_a_described_role_has_a_description_to_show() {
        let said = descriptions(&loaded(TWO));
        assert_eq!(
            said.get("reviewer").map(String::as_str),
            Some("reads a change")
        );
        assert!(!said.contains_key("main"));
    }

    #[test]
    fn no_table_is_no_roles() {
        assert!(all(&loaded(r#"magi.model = "x""#)).is_empty());
    }

    #[test]
    fn profiles_become_spawnable_subagent_kinds_without_overwriting_roles() {
        let mut list = kinds(&loaded(TWO));
        let profiles = vec![
            magi_host::profiles::Profile {
                name: "explorer".into(),
                description: Some("Read-only codebase scout".into()),
                tools: magi_tools::ToolFilter::All.without("spawn"),
                ..Default::default()
            },
            magi_host::profiles::Profile {
                name: "reviewer".into(),
                description: Some("Should not overwrite magi.agents.reviewer".into()),
                ..Default::default()
            },
        ];
        append_profile_kinds(&mut list, &profiles);
        let explorer = list
            .iter()
            .find(|k| k.name == "explorer")
            .expect("explorer");
        assert_eq!(explorer.description, "Read-only codebase scout");
        assert!(!explorer.delegate, "read-only profile cannot spawn");
        let reviewer = list
            .iter()
            .find(|k| k.name == "reviewer")
            .expect("reviewer");
        assert_eq!(reviewer.description, "reads a change");
    }
}
