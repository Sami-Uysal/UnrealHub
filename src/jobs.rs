use crate::{Code, Error, detect::Cancel};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    thread::{self, JoinHandle},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct Control {
    pub cancel: Cancel,
    progress: Arc<Mutex<Progress>>,
}

impl Control {
    pub fn check(&self) -> Result<(), Error> {
        if self.cancel.is_cancelled() {
            Err(Error::new(Code::Cancelled, "", "cancelled"))
        } else {
            Ok(())
        }
    }

    pub fn report(&self, done: u64, total: u64, path: &Path) {
        *self.progress.lock().unwrap_or_else(PoisonError::into_inner) = Progress {
            done,
            total,
            path: path.to_path_buf(),
        };
    }

    pub fn progress(&self) -> Progress {
        self.progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

pub struct Job<T> {
    control: Control,
    thread: Option<JoinHandle<Result<T, Error>>>,
}

impl<T: Send + 'static> Job<T> {
    pub fn start(work: impl FnOnce(&Control) -> Result<T, Error> + Send + 'static) -> Self {
        let control = Control::default();
        let shared = control.clone();
        Self {
            control,
            thread: Some(thread::spawn(move || work(&shared))),
        }
    }

    pub fn progress(&self) -> Progress {
        self.control.progress()
    }

    pub fn cancel(&self) {
        self.control.cancel.cancel();
    }

    pub fn poll(&mut self) -> Option<Result<T, Error>> {
        if self.thread.as_ref()?.is_finished() {
            self.wait()
        } else {
            None
        }
    }

    pub fn wait(&mut self) -> Option<Result<T, Error>> {
        let thread = self.thread.take()?;
        Some(
            thread
                .join()
                .unwrap_or_else(|_| Err(Error::new(Code::JobFailed, "", "job thread stopped"))),
        )
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.control.cancel.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc::channel, time::Duration};

    #[test]
    fn reports_finishes_cancels_and_survives_crashes() {
        let (release, blocked) = channel::<()>();
        let mut job = Job::start(move |control| {
            control.report(1, 2, Path::new("a"));
            let _ = blocked.recv();
            Ok(7)
        });
        while job.progress().done == 0 {
            thread::sleep(Duration::from_millis(1));
        }
        assert!(job.poll().is_none());
        assert_eq!(job.progress().total, 2);
        release.send(()).unwrap();
        assert_eq!(job.wait(), Some(Ok(7)));
        assert!(job.poll().is_none());

        let mut job = Job::<()>::start(|control| {
            loop {
                control.check()?;
                thread::sleep(Duration::from_millis(1));
            }
        });
        job.cancel();
        assert_eq!(job.wait().unwrap().unwrap_err().code, Code::Cancelled);

        let mut job = Job::<()>::start(|_| std::panic::resume_unwind(Box::new(())));
        assert_eq!(job.wait().unwrap().unwrap_err().code, Code::JobFailed);
    }
}
