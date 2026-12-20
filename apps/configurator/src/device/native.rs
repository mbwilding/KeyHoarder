//! Desktop transport: a worker thread owns the HID device and answers queued jobs in order.

use super::Job;
use crate::app::State;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

/// Runs a change on the UI thread.
pub type Post = Box<dyn Fn(Box<dyn FnOnce(&mut State) + Send>) + Send>;

pub struct Worker {
    jobs: Sender<Job>,
}

impl Worker {
    pub fn send(&self, job: Job) -> Result<(), Job> {
        self.jobs.send(job).map_err(|e| e.0)
    }
}

/// A connected keyboard with a configuration interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub name: String,
    pub id: Option<(u16, u16)>,
}

#[cfg(target_os = "linux")]
pub fn scan() -> Result<Vec<Found>, String> {
    use config_client::hidraw;

    let paths = hidraw::devices().map_err(|e| e.to_string())?;
    Ok(paths
        .into_iter()
        .map(|path| {
            let id = hidraw::usb_id(&path);
            let board = keyboards::ALL
                .iter()
                .find(|b| id == Some((b.usb_vendor, b.usb_product)));
            Found {
                name: board.map_or("Keyboard", |b| b.name).into(),
                path,
                id,
            }
        })
        .collect())
}

#[cfg(not(target_os = "linux"))]
pub fn scan() -> Result<Vec<Found>, String> {
    Err("Desktop device access is only implemented on Linux so far. Use the browser build.".into())
}

#[cfg(target_os = "linux")]
pub fn open(path: &Path, post: Post) -> Result<(Worker, String), String> {
    use config_client::{Client, hidraw};

    let device = hidraw::Hidraw::open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            format!(
                "No permission to open {}. Add a udev rule for the keyboard or run with access to hidraw.",
                path.display()
            )
        } else {
            format!("{}: {e}", path.display())
        }
    })?;
    let (jobs, queue) = channel();
    let name = path.display().to_string();
    std::thread::Builder::new()
        .name("keyboard".into())
        .spawn(move || run(Client::new(device), queue, post))
        .map_err(|e| e.to_string())?;
    Ok((Worker { jobs }, name))
}

#[cfg(not(target_os = "linux"))]
pub fn open(_path: &Path, _post: Post) -> Result<(Worker, String), String> {
    Err("Desktop device access is only implemented on Linux so far. Use the browser build.".into())
}

#[cfg(target_os = "linux")]
fn run<T: config_client::Transport>(
    mut client: config_client::Client<T>,
    queue: Receiver<Job>,
    post: Post,
) {
    use config_client::Error;
    loop {
        let lost = match queue.recv_timeout(Duration::from_millis(1)) {
            Ok(job) => {
                let timeout = Duration::from_millis(job.timeout_ms.into());
                let reply = client.call_raw(&job.message, timeout);
                let lost = matches!(reply, Err(Error::Io(_)));
                let reply = reply.map_err(|e| e.to_string());
                let then = job.then;
                post(Box::new(move |s| then(s, reply)));
                lost
            }
            Err(RecvTimeoutError::Timeout) => client.listen(Duration::from_millis(20)).is_err(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        for event in client.events.drain(..) {
            post(Box::new(move |s| s.device_event(event)));
        }
        if lost {
            post(Box::new(|s| {
                s.disconnected("The keyboard was disconnected.")
            }));
            return;
        }
    }
}
