//! The launch command that a user can set, such as `gamemoderun %command%`.
//! Lodestone starts the program itself: no shell reads the text.

use std::process::Command;

use super::Client;
use crate::graphics::Graphics;
use crate::platform;

/// Stands for the game, as in Steam.
pub const GAME: &str = "%command%";

/// Without anything in it, the game starts as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wrapper {
    /// Not from the text: a choice of its own in the settings.
    graphics: Graphics,
    vars: Vec<(String, String)>,
    before: Vec<String>,
    after: Vec<String>,
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum WrapperError {
    #[error("Add %command% where the game must start")]
    NoGame,
    #[error("Use %command% only once")]
    Twice,
    #[error("Put a space before and after %command%")]
    NotAWord,
    #[error("A quote (\") isn’t closed")]
    OpenQuote,
    #[error("{0} can’t be changed here, because Lodestone uses it itself")]
    Reserved(String),
}

impl Wrapper {
    pub const NONE: Self = Self {
        graphics: Graphics::Any,
        vars: vec![],
        before: vec![],
        after: vec![],
    };

    /// `NAME=value` in front sets a variable. Double quotes keep words together.
    pub fn parse(text: &str) -> Result<Self, WrapperError> {
        let mut words = words(text)?;
        if words.is_empty() {
            return Ok(Self::default());
        }
        let is_game = |w: &String| w == GAME;
        if words.iter().any(|w| w.contains(GAME) && !is_game(w)) {
            return Err(WrapperError::NotAWord);
        }
        let at = words.iter().position(is_game).ok_or(WrapperError::NoGame)?;
        let after = words.split_off(at + 1);
        if after.iter().any(is_game) {
            return Err(WrapperError::Twice);
        }
        words.pop();
        let count = words.iter().take_while(|w| variable(w).is_some()).count();
        let before = words.split_off(count);
        let vars: Vec<_> = words.iter().filter_map(|w| variable(w)).collect();
        match vars.iter().find(|(name, _)| is_reserved(name)) {
            Some((name, _)) => Err(WrapperError::Reserved(name.clone())),
            None => Ok(Self {
                graphics: Graphics::Any,
                vars,
                before,
                after,
            }),
        }
    }

    /// The same with a choice of graphics card.
    pub fn on(self, graphics: Graphics) -> Self {
        Self { graphics, ..self }
    }

    pub fn graphics(&self) -> Graphics {
        self.graphics
    }

    /// Whether another program than the game starts first.
    pub fn has_program(&self) -> bool {
        !self.before.is_empty()
    }

    /// The same for the launch command of this client. Lodestone sets Java's
    /// options itself for HDOS, and on macOS for RuneLite.
    pub fn parse_for(client: Client, text: &str) -> Result<Self, WrapperError> {
        let parsed = Self::parse(text)?;
        let is_set = match client {
            Client::Hdos => true,
            Client::RuneLite => platform::CHOOSES_RUNELITE,
            _ => false,
        };
        let is_options = |name: &str| name.eq_ignore_ascii_case("_JAVA_OPTIONS");
        match parsed.vars.iter().find(|(name, _)| is_options(name)) {
            Some((name, _)) if is_set => Err(WrapperError::Reserved(name.clone())),
            _ => Ok(parsed),
        }
    }

    /// Whether the user gives this option to the game, as `--name value` or
    /// `--name=value`.
    #[cfg(target_os = "macos")]
    pub fn gives(&self, name: &str) -> bool {
        let mut words = self.after.iter().take_while(|word| *word != "--");
        words.any(|word| {
            let option = word.split('=').next().unwrap_or_default();
            option.starts_with('-') && option.trim_start_matches('-') == name
        })
    }

    /// The program that is started instead of the game, if any.
    pub fn program(&self) -> Option<&str> {
        self.before.first().map(String::as_str)
    }

    /// The same start of `game`, with this around it.
    pub fn around(&self, mut game: Command) -> Command {
        let mut cmd = match self.before.split_first() {
            None => {
                game.args(&self.after);
                game
            }
            Some((program, args)) => {
                let mut cmd = Command::new(program);
                cmd.args(args).arg(game.get_program());
                cmd.args(game.get_args()).args(&self.after);
                for (name, value) in game.get_envs() {
                    match value {
                        Some(value) => cmd.env(name, value),
                        None => cmd.env_remove(name),
                    };
                }
                if let Some(dir) = game.get_current_dir() {
                    cmd.current_dir(dir);
                }
                cmd
            }
        };
        cmd.envs(self.vars.iter().map(|(name, value)| (name, value)));
        cmd
    }
}

/// What Lodestone sets for a game: who logs in, Java's options, and where
/// RuneScape unpacks itself on Linux.
fn is_reserved(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    let ours = [
        "JAVA_TOOL_OPTIONS",
        "TMPDIR",
        "APPIMAGE_EXTRACT_AND_RUN",
        "HOME",
        "CFFIXED_USER_HOME",
    ];
    name.starts_with("JX_") || ours.contains(&name.as_str())
}

fn variable(word: &str) -> Option<(String, String)> {
    let (name, value) = word.split_once('=')?;
    let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    is_name.then(|| (name.to_owned(), value.to_owned()))
}

fn words(text: &str) -> Result<Vec<String>, WrapperError> {
    let mut words = vec![];
    let mut word: Option<String> = None;
    let mut is_quoted = false;
    for c in text.chars() {
        if c == '"' {
            is_quoted = !is_quoted;
            // Also for "", an empty word.
            word.get_or_insert_default();
        } else if c.is_whitespace() && !is_quoted {
            words.extend(word.take());
        } else {
            word.get_or_insert_default().push(c);
        }
    }
    if is_quoted {
        return Err(WrapperError::OpenQuote);
    }
    words.extend(word);
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clients::launch::tests::env_of;

    fn game() -> Command {
        let mut game = Command::new("/games/java");
        game.args(["-jar", "a b.jar"])
            .env("JX_SESSION_ID", "s")
            .env_remove("CLASSPATH")
            .current_dir("/work");
        game
    }

    fn start(text: &str) -> (Command, Vec<String>) {
        let cmd = Wrapper::parse(text).unwrap().around(game());
        let all = std::iter::once(cmd.get_program()).chain(cmd.get_args());
        let all = all.map(|a| a.to_str().unwrap().to_owned()).collect();
        (cmd, all)
    }

    #[test]
    fn javas_options_are_only_reserved_where_lodestone_uses_them() {
        let text = "_JAVA_OPTIONS=-Dsun.java2d.uiScale=2 %command%";
        let is_refused = |client| {
            let parsed = Wrapper::parse_for(client, text);
            parsed == Err(WrapperError::Reserved("_JAVA_OPTIONS".into()))
        };
        assert!(is_refused(Client::Hdos));
        // On a Mac it is what keeps other programs out of RuneLite.
        assert_eq!(is_refused(Client::RuneLite), cfg!(target_os = "macos"));
        assert!(!is_refused(Client::RuneScape));
        assert!(Wrapper::parse_for(Client::Hdos, "nice %command%").is_ok());
    }

    #[test]
    fn the_game_goes_where_the_text_says() {
        for (text, wanted) in [
            ("", &["/games/java", "-jar", "a b.jar"][..]),
            (" %command% ", &["/games/java", "-jar", "a b.jar"]),
            (
                "%command% --scale 2",
                &["/games/java", "-jar", "a b.jar", "--scale", "2"],
            ),
            (
                r#""C:\My Tools\run.exe" "" --name="x y" %command% -z"#,
                &[
                    r"C:\My Tools\run.exe",
                    "",
                    "--name=x y",
                    "/games/java",
                    "-jar",
                    "a b.jar",
                    "-z",
                ],
            ),
            // No shell: these are only words.
            (
                "run ; $(id) %command%",
                &["run", ";", "$(id)", "/games/java", "-jar", "a b.jar"],
            ),
        ] {
            let (cmd, words) = start(text);
            assert_eq!(words, wanted, "{text}");
            assert_eq!(env_of(&cmd, "JX_SESSION_ID"), Some(Some("s".into())));
            assert_eq!(env_of(&cmd, "CLASSPATH"), Some(None));
            assert_eq!(cmd.get_current_dir(), Some("/work".as_ref()));
        }
    }

    #[test]
    fn variables_only_count_in_front() {
        let (cmd, words) = start(r#"A=1 _B="x y" run C=3 %command%"#);
        assert_eq!(words[..2], ["run", "C=3"]);
        assert_eq!(env_of(&cmd, "A"), Some(Some("1".into())));
        assert_eq!(env_of(&cmd, "_B"), Some(Some("x y".into())));
        assert_eq!(env_of(&cmd, "C"), None);
        let (cmd, words) = start("A=1 %command%");
        assert_eq!(words[0], "/games/java");
        assert_eq!(env_of(&cmd, "A"), Some(Some("1".into())));
    }

    #[test]
    fn mistakes_are_named() {
        use WrapperError::*;
        for (text, error) in [
            ("mangohud", NoGame),
            ("%COMMAND%", NoGame),
            ("%command% %command%", Twice),
            ("sh -c \"exec %command%\"", NotAWord),
            ("run%command%", NotAWord),
            ("\"run %command%", OpenQuote),
            (
                "JX_SESSION_ID=x %command%",
                Reserved("JX_SESSION_ID".into()),
            ),
            ("jx_a=x %command%", Reserved("jx_a".into())),
            (
                "JAVA_TOOL_OPTIONS=-Xmx1g %command%",
                Reserved("JAVA_TOOL_OPTIONS".into()),
            ),
            ("A=1 TMPDIR=/x run %command%", Reserved("TMPDIR".into())),
        ] {
            assert_eq!(Wrapper::parse(text), Err(error), "{text}");
        }
    }
}
