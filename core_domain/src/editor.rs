//! The user's editor: how the command under Settings → Git becomes a program and its
//! arguments, and the port that starts it.
//!
//! File names come from repositories the user does not control. The command is split once, from
//! the setting; a name is only ever put inside an argument that is already there, or added as
//! one whole argument. No shell reads any of it.

use std::path::Path;

use crate::DomainError;

/// Where the file's full path goes in an editor command.
pub const FILE_PLACEHOLDER: &str = "{file}";
/// Where the 1-based line goes in an editor command.
pub const LINE_PLACEHOLDER: &str = "{line}";

/// Starts the user's editor.
pub trait EditorLauncher: Send + Sync {
    /// Starts the editor detached and returns at once; `Err` says why it could not start.
    /// Blocking all the same (it looks at the disk): call it off the UI thread.
    fn open(&self, command: &str, file: &Path, line: u32) -> Result<(), DomainError>;
}

/// Program and arguments for `command`, with `{file}` and `{line}` substituted into single
/// arguments, and the file added as the last argument when no argument names it. The program is
/// taken as it is written. An empty command gives `None`: use the system's default opener.
pub fn editor_invocation(command: &str, file: &Path, line: u32) -> Option<(String, Vec<String>)> {
    let mut words = split_command(command).into_iter();
    let program = words.next()?;
    let words: Vec<String> = words.collect();
    let file = file.to_string_lossy();
    let names_file = words.iter().any(|word| word.contains(FILE_PLACEHOLDER));
    let line = line.to_string();
    let mut arguments: Vec<String> = words
        .into_iter()
        // The line first: a file may have `{line}` in its name, and a line is only digits.
        .map(|word| word.replace(LINE_PLACEHOLDER, &line).replace(FILE_PLACEHOLDER, &file))
        .collect();
    if !names_file {
        arguments.push(file.into_owned());
    }
    Some((program, arguments))
}

/// The program `command` names and its arguments, split as [`editor_invocation`] splits them.
/// `None` when it is empty.
pub fn program_and_arguments(command: &str) -> Option<(String, Vec<String>)> {
    let mut words = split_command(command).into_iter();
    Some((words.next()?, words.collect()))
}

/// The words of `command`: split at whitespace outside double quotes, the quotes removed.
/// Backslashes mean themselves, as in a Windows path. An unclosed quote runs to the end.
fn split_command(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    for letter in command.chars() {
        if letter == '"' {
            quoted = !quoted;
            // `""` is a word, though an empty one.
            word.get_or_insert_default();
        } else if letter.is_whitespace() && !quoted {
            words.extend(word.take());
        } else {
            word.get_or_insert_default().push(letter);
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIDER: &str = r#"rider --line {line} "{file}""#;
    const VS_CODE: &str = r#"code -g "{file}:{line}""#;

    fn invoke(command: &str, file: &str, line: u32) -> (String, Vec<String>) {
        editor_invocation(command, Path::new(file), line).expect("a command")
    }

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_string()).collect()
    }

    #[test]
    fn a_program_in_quotes_is_one_word_and_nothing_is_no_program() {
        let bash = r"C:\Program Files\Git\bin\bash.exe";
        let command = format!("\"{bash}\" --login  -i");
        assert_eq!(program_and_arguments(&command), Some((bash.into(), strings(&["--login", "-i"]))));
        assert_eq!(program_and_arguments("  "), None);
    }

    #[test]
    fn editor_invocation_substitutes_single_arguments() {
        let file = r"D:\my repo\src\a.cs";
        assert_eq!(invoke(RIDER, file, 12), ("rider".into(), strings(&["--line", "12", file])));
        assert_eq!(invoke(VS_CODE, file, 12), ("code".into(), strings(&["-g", r"D:\my repo\src\a.cs:12"])));
        // Unquoted placeholders are single arguments too, as often as they appear.
        assert_eq!(invoke("ed {file} +{line} {file}", file, 3), ("ed".into(), strings(&[file, "+3", file])));
    }

    #[test]
    fn a_program_with_spaces_is_quoted() {
        assert_eq!(
            invoke(r#"  "C:\Program Files\X\x.exe"   --line {line} "{file}" "#, r"D:\a.cs", 1),
            (r"C:\Program Files\X\x.exe".into(), strings(&["--line", "1", r"D:\a.cs"]))
        );
        // Quotes may open inside a word, and an empty pair is an argument.
        assert_eq!(invoke(r#"C:\"Program Files"\x.exe "" {file}"#, "f", 1), (r"C:\Program Files\x.exe".into(), strings(&["", "f"])));
        assert_eq!(invoke(r#"x "a b"#, "f", 1), ("x".into(), strings(&["a b", "f"])), "an unclosed quote runs to the end");
    }

    #[test]
    fn a_path_cannot_add_arguments() {
        let hostile = [
            "my file.cs",
            "a\".cs",
            "-x.cs",
            "a\" --wait \"b.cs",
            "a & calc.exe.cs",
            "%PATH%.cs",
            "$(calc).cs",
            "a\nb.cs",
            "a{line}.cs",
            "{file}.cs",
        ];
        for file in hostile {
            assert_eq!(invoke(RIDER, file, 7), ("rider".into(), strings(&["--line", "7", file])));
            assert_eq!(invoke(VS_CODE, file, 7), ("code".into(), strings(&["-g", &format!("{file}:7")])));
            assert_eq!(invoke("zed", file, 7), ("zed".into(), strings(&[file])));
        }
    }

    #[test]
    fn a_path_cannot_be_the_program() {
        assert_eq!(invoke("{file} {line}", "evil.exe", 7), ("{file}".into(), strings(&["7", "evil.exe"])));
    }

    #[test]
    fn a_command_without_file_gets_it_appended() {
        assert_eq!(invoke("notepad", r"D:\a b.txt", 4), ("notepad".into(), strings(&[r"D:\a b.txt"])));
        assert_eq!(invoke("vim +{line}", "a.txt", 4), ("vim".into(), strings(&["+4", "a.txt"])));
    }

    #[test]
    fn an_empty_command_means_the_default_opener() {
        assert_eq!(editor_invocation("", Path::new("a.txt"), 1), None);
        assert_eq!(editor_invocation(" \t ", Path::new("a.txt"), 1), None);
    }
}
