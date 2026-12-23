//! Settings → Git → Git program: which git is run.

use crate::app::{GitApp, Message};
use crate::jobs::{error_message, in_background};
use core_domain::{DomainError, GitProgram, GitPrograms};
use iced::Task;
use std::sync::Arc;

const INTERRUPTED: &str = "looking for git was interrupted";

/// What Settings knows of the gits here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitsHere {
    pub here: Vec<String>,
    pub in_use: Result<GitProgram, String>,
    /// Why the last one chosen is not used.
    pub refused: Option<String>,
}

/// Until the composition root hands over the real one, and in tests: there is no git to choose.
pub(crate) struct NoGits;

impl GitPrograms for NoGits {
    fn here(&self) -> Vec<String> {
        Vec::new()
    }

    fn in_use(&self) -> Result<GitProgram, DomainError> {
        Err(DomainError::Unknown("no git can be started".to_string()))
    }

    fn choose(&self, _path: &str) -> Result<GitProgram, DomainError> {
        self.in_use()
    }
}

impl GitApp {
    /// Look at the gits here when Settings opens.
    pub(crate) fn read_gits(&self) -> Task<Message> {
        let gits = Arc::clone(&self.git_programs);
        let read = in_background(
            move || GitsHere { here: gits.here(), in_use: gits.in_use().map_err(|error| error_message(&error)), refused: None },
            || GitsHere { here: Vec::new(), in_use: Err(INTERRUPTED.to_string()), refused: None },
        );
        Task::perform(read, Message::GitsRead)
    }

    pub(crate) fn choose_git(&mut self, path: String) -> Task<Message> {
        let gits = Arc::clone(&self.git_programs);
        let asked = path.clone();
        let answer = in_background(move || gits.choose(&asked), || Err(DomainError::Unknown(INTERRUPTED.to_string())));
        Task::perform(answer, move |result| Message::GitProgramChosen(path.clone(), result))
    }

    pub(crate) fn git_chosen(&mut self, path: String, result: Result<GitProgram, DomainError>) -> Task<Message> {
        // "" always takes effect: with no git on PATH there is none in use, whatever was before.
        let refused = result.as_ref().err().map(error_message).filter(|_| !path.is_empty());
        let taken = refused.is_none();
        if let Some(gits) = &mut self.gits {
            gits.refused = refused;
            if taken {
                gits.in_use = result.map_err(|error| error_message(&error));
            }
        }
        if !taken {
            return Task::none();
        }
        self.settings.git_program = path;
        self.persist_settings(self.settings.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use test_support::FakeGitRepository;

    struct TwoGits;

    fn git(path: &str) -> GitProgram {
        GitProgram { path: path.to_string(), version: "2.47.1".to_string() }
    }

    impl GitPrograms for TwoGits {
        fn here(&self) -> Vec<String> {
            vec!["one".to_string(), "two".to_string()]
        }

        fn in_use(&self) -> Result<GitProgram, DomainError> {
            Ok(git("one"))
        }

        fn choose(&self, path: &str) -> Result<GitProgram, DomainError> {
            match path {
                "notepad" => Err(DomainError::Unknown("notepad is not git".to_string())),
                "" => self.in_use(),
                path => Ok(git(path)),
            }
        }
    }

    fn finish(app: &mut GitApp, task: Task<Message>) {
        use iced::futures::StreamExt;
        let mut stream = iced_runtime::task::into_stream(task).expect("a task");
        let answer = iced::futures::executor::block_on(stream.next());
        let Some(iced_runtime::Action::Output(message)) = answer else {
            panic!("an answer");
        };
        let _ = app.update(message);
    }

    #[test]
    fn a_git_is_kept_once_it_is_one_and_a_refusal_changes_nothing() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.git_programs = Arc::new(TwoGits);
        let read = app.read_gits();
        finish(&mut app, read);
        let gits = app.gits.clone().expect("read");
        assert_eq!((gits.here.len(), gits.in_use), (2, Ok(git("one"))));

        let choose = app.update(Message::GitProgramPicked(Some("two".to_string())));
        assert_eq!(app.settings.git_program, "", "not before it has answered");
        finish(&mut app, choose);
        assert_eq!(app.settings.git_program, "two");
        assert_eq!(app.gits.as_ref().expect("read").in_use, Ok(git("two")));

        let choose = app.update(Message::GitProgramPicked(Some("notepad".to_string())));
        finish(&mut app, choose);
        let gits = app.gits.clone().expect("read");
        assert_eq!((app.settings.git_program.as_str(), gits.in_use), ("two", Ok(git("two"))));
        assert_eq!(gits.refused.as_deref(), Some("notepad is not git"));

        let choose = app.update(Message::GitProgramPicked(Some(String::new())));
        finish(&mut app, choose);
        assert_eq!((app.settings.git_program.as_str(), app.gits.expect("read").refused), ("", None));
    }
}
