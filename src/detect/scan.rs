use crate::{Code, Error};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, TryRecvError, channel},
    },
    thread,
};

#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Debug)]
pub enum Event<T> {
    Found(T),
    Progress { directories: usize, path: PathBuf },
    Finished { items: Vec<T>, errors: Vec<Error> },
}

pub struct Reporter<T> {
    events: Option<Sender<Event<T>>>,
    pub cancel: Cancel,
}

impl<T> Reporter<T> {
    pub fn new(events: Sender<Event<T>>, cancel: Cancel) -> Self {
        Self {
            events: Some(events),
            cancel,
        }
    }

    pub fn silent() -> Self {
        Self {
            events: None,
            cancel: Cancel::default(),
        }
    }

    pub fn found(&self, item: T) {
        self.send(Event::Found(item));
    }

    pub fn progress(&self, directories: usize, path: &Path) {
        self.send(Event::Progress {
            directories,
            path: path.to_path_buf(),
        });
    }

    fn send(&self, event: Event<T>) {
        if let Some(events) = &self.events {
            let _ = events.send(event);
        }
    }
}

#[derive(Clone, Debug)]
pub struct Snapshot<T> {
    pub items: Vec<T>,
    pub scanning: bool,
    pub directories: usize,
    pub path: PathBuf,
    pub errors: Vec<Error>,
}

struct Running<T> {
    events: Receiver<Event<T>>,
    cancel: Cancel,
}

pub struct Scanner<T> {
    key: fn(&T) -> String,
    signature: Option<String>,
    snapshot: Snapshot<T>,
    running: Option<Running<T>>,
}

impl<T: Send + 'static> Scanner<T> {
    pub fn new(cached: Vec<T>, key: fn(&T) -> String) -> Self {
        Self {
            key,
            signature: None,
            snapshot: Snapshot {
                items: cached,
                scanning: false,
                directories: 0,
                path: PathBuf::new(),
                errors: Vec::new(),
            },
            running: None,
        }
    }

    pub fn request(
        &mut self,
        signature: &str,
        refresh: bool,
        scan: impl FnOnce(&Reporter<T>) -> (Vec<T>, Vec<Error>) + Send + 'static,
    ) -> bool {
        self.poll();
        let changed = self.signature.as_deref() != Some(signature);
        if !changed && (self.running.is_some() || !refresh) {
            return false;
        }
        self.cancel();
        self.signature = Some(signature.to_string());
        self.snapshot.scanning = true;
        self.snapshot.directories = 0;
        self.snapshot.path = PathBuf::new();
        self.snapshot.errors.clear();
        let (sender, events) = channel();
        let cancel = Cancel::default();
        self.running = Some(Running {
            events,
            cancel: cancel.clone(),
        });
        thread::spawn(move || {
            let reporter = Reporter::new(sender, cancel);
            let (items, errors) = scan(&reporter);
            reporter.send(Event::Finished { items, errors });
        });
        true
    }

    pub fn poll(&mut self) -> &Snapshot<T> {
        while let Some(running) = &self.running {
            match running.events.try_recv() {
                Ok(Event::Found(item)) => {
                    let key = (self.key)(&item);
                    let items = &mut self.snapshot.items;
                    match items.iter().position(|known| (self.key)(known) == key) {
                        Some(index) => items[index] = item,
                        None => items.push(item),
                    }
                }
                Ok(Event::Progress { directories, path }) => {
                    self.snapshot.directories = directories;
                    self.snapshot.path = path;
                }
                Ok(Event::Finished { items, errors }) => {
                    self.snapshot.items = items;
                    self.snapshot.errors = errors;
                    self.finish();
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.snapshot.errors.push(Error::new(
                        Code::ScanFailed,
                        "",
                        "scan thread stopped",
                    ));
                    self.finish();
                }
            }
        }
        &self.snapshot
    }

    pub fn cancel(&mut self) {
        if let Some(running) = &self.running {
            running.cancel.cancel();
        }
        self.finish();
    }

    fn finish(&mut self) {
        self.running = None;
        self.snapshot.scanning = false;
    }
}

impl<T> Drop for Scanner<T> {
    fn drop(&mut self) {
        if let Some(running) = &self.running {
            running.cancel.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread::sleep, time::Duration};

    fn settle(
        scanner: &mut Scanner<(&'static str, u32)>,
        until: impl Fn(&Snapshot<(&'static str, u32)>) -> bool,
    ) {
        for _ in 0..500 {
            if until(scanner.poll()) {
                return;
            }
            sleep(Duration::from_millis(5));
        }
        panic!("scan did not settle: {:?}", scanner.snapshot);
    }

    #[test]
    fn shares_publishes_and_restarts_scans() {
        let mut scanner = Scanner::new(vec![("cached", 0)], |item| item.0.to_string());
        let (release, blocked) = channel::<()>();
        assert!(scanner.request("paths-A", true, move |reporter| {
            reporter.progress(1, Path::new("first"));
            reporter.found(("cached", 1));
            reporter.found(("early", 1));
            let _ = blocked.recv();
            (vec![("final", 2)], Vec::new())
        }));
        settle(&mut scanner, |snapshot| snapshot.items.len() == 2);
        assert!(scanner.snapshot.scanning);
        assert_eq!(scanner.snapshot.directories, 1);
        assert_eq!(scanner.snapshot.items, [("cached", 1), ("early", 1)]);
        assert!(!scanner.request("paths-A", true, |_| unreachable!()));
        release.send(()).unwrap();
        settle(&mut scanner, |snapshot| !snapshot.scanning);
        assert_eq!(scanner.snapshot.items, [("final", 2)]);
        assert!(!scanner.request("paths-A", false, |_| unreachable!()));

        let (done, stopped) = channel();
        assert!(scanner.request("paths-B", false, move |reporter| {
            while !reporter.cancel.is_cancelled() {
                sleep(Duration::from_millis(1));
            }
            reporter.found(("stale", 3));
            done.send(()).unwrap();
            (vec![("stale", 3)], Vec::new())
        }));
        assert!(scanner.request("paths-C", false, |_| (vec![("new", 4)], Vec::new())));
        stopped.recv_timeout(Duration::from_secs(5)).unwrap();
        settle(&mut scanner, |snapshot| !snapshot.scanning);
        assert_eq!(scanner.snapshot.items, [("new", 4)]);
    }

    #[test]
    fn reports_a_crashed_scan() {
        let mut scanner = Scanner::new(vec![("kept", 1)], |item| item.0.to_string());
        scanner.request("x", false, |_| std::panic::resume_unwind(Box::new(())));
        settle(&mut scanner, |snapshot| !snapshot.scanning);
        assert_eq!(scanner.snapshot.errors[0].code, Code::ScanFailed);
        assert_eq!(scanner.snapshot.items, [("kept", 1)]);
    }
}
