//! Desktop transport: a worker thread owns the HID device and answers queued jobs in order.

use super::Job;
use crate::app::State;
use std::path::Path;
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

pub use super::Found;

#[cfg(target_os = "linux")]
pub fn scan() -> Result<Vec<Found>, String> {
    use config_client::hidraw;

    let paths = hidraw::devices().map_err(|e| e.to_string())?;
    Ok(paths
        .into_iter()
        .map(|path| {
            let id = hidraw::usb_id(&path);
            let board = id.and_then(keyboards::find_usb);
            Found {
                name: board
                    .map(|b| b.name.to_owned())
                    .or_else(|| hidraw::bluetooth_name(&path))
                    .unwrap_or_else(|| "Keyboard".into()),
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

pub(crate) async fn choose_installed(usb: (u16, u16)) -> Result<Found, String> {
    wait_for_keyboard(usb, 8)
}

fn wait_for_keyboard(usb: (u16, u16), attempts: u8) -> Result<Found, String> {
    for attempt in 0..attempts {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(400));
        }
        let mut matches = scan()?.into_iter().filter(|d| d.id == Some(usb));
        if let Some(device) = matches.next() {
            if matches.next().is_some() {
                return Err("Connect only the keyboard you just installed.".into());
            }
            return Ok(device);
        }
    }
    Err("Keyboard not found. Check the USB connection and try again.".into())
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
                let reply = client.call_with_progress(&job.message, timeout, |done, total| {
                    post(Box::new(move |s| s.record_progress(done, total)));
                });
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

#[cfg(target_os = "linux")]
pub fn watch(handle: rune::AppHandle<State>) -> std::io::Result<()> {
    let fd = watch_directory(Path::new("/dev"))?;
    std::thread::Builder::new()
        .name("hidraw discovery".into())
        .spawn(move || {
            let mut buf = [std::mem::MaybeUninit::uninit(); 4096];
            let mut reader = rustix::fs::inotify::Reader::new(fd, &mut buf);
            let mut changed = false;
            while let Ok(event) = reader.next() {
                changed |= is_hidraw_event(&event);
                if !changed || !reader.is_buffer_empty() {
                    continue;
                }
                changed = false;
                // Let udev apply access permissions before opening a new node.
                std::thread::sleep(Duration::from_millis(150));
                if let Ok(found) = scan() {
                    handle.update(move |s, _| s.discovery_changed(found, true));
                }
            }
        })?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn watch_directory(path: &Path) -> std::io::Result<rustix::fd::OwnedFd> {
    use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
    let fd = inotify::init(CreateFlags::CLOEXEC)?;
    inotify::add_watch(
        &fd,
        path,
        WatchFlags::CREATE | WatchFlags::DELETE | WatchFlags::MOVED_FROM | WatchFlags::MOVED_TO,
    )?;
    Ok(fd)
}

#[cfg(target_os = "linux")]
fn is_hidraw_event(event: &rustix::fs::inotify::Event<'_>) -> bool {
    event
        .events()
        .contains(rustix::fs::inotify::ReadFlags::QUEUE_OVERFLOW)
        || event
            .file_name()
            .is_some_and(|name| name.to_bytes().starts_with(b"hidraw"))
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn hotplug_detects_hidraw_creation_and_removal() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("configurator-hotplug-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let fd = watch_directory(&dir).unwrap();
    let mut buf = [std::mem::MaybeUninit::uninit(); 4096];
    let mut reader = rustix::fs::inotify::Reader::new(fd, &mut buf);
    for name in ["unrelated", "hidraw11"] {
        let path = dir.join(name);
        fs::write(&path, []).unwrap();
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(dir).unwrap();
    for relevant in [false, false, true, true] {
        assert_eq!(is_hidraw_event(&reader.next().unwrap()), relevant);
    }
}

pub(crate) fn restore_settings(
    handle: rune::AppHandle<State>,
    pending: firmware_installer::restore::Pending,
    retry: bool,
) {
    use crate::app::{Flash, Page, Tone, install::Stage};
    std::thread::spawn(move || {
        let result = restore_device(&handle, &pending, retry);
        handle.update(move |s, _| {
            s.flash = Flash::Idle;
            match result {
                Ok(found) => {
                    s.cancel_install();
                    s.go(Page::Devices);
                    s.connect_to(&found);
                    s.notify(Tone::Good, "Settings restored, saved and verified.");
                }
                Err(why) => s.install.stage = Stage::Reconnect(Some(why)),
            }
        });
    });
}

#[cfg(target_os = "linux")]
fn restore_device(
    handle: &rune::AppHandle<State>,
    pending: &firmware_installer::restore::Pending,
    retry: bool,
) -> Result<Found, String> {
    let usb = pending.target().ok_or("Unknown keyboard.")?.usb();
    let found = wait_for_keyboard(usb, if retry { 1 } else { 30 })?;
    std::thread::sleep(Duration::from_millis(300));
    let device = config_client::hidraw::Hidraw::open(&found.path).map_err(|e| e.to_string())?;
    let mut client = config_client::Client::new(device);
    handle.update(|s, _| s.install.stage = crate::app::install::Stage::Restoring);
    pollster::block_on(firmware_installer::restore::restore(
        pending,
        async |bytes, ms| {
            client
                .call_raw(&bytes, Duration::from_millis(ms.into()))
                .map_err(|e| e.to_string())
        },
    ))?;
    Ok(found)
}

#[cfg(not(target_os = "linux"))]
fn restore_device(
    _: &rune::AppHandle<State>,
    _: &firmware_installer::restore::Pending,
    _: bool,
) -> Result<Found, String> {
    Err("Use KeyHoarder in a browser to restore your settings.".into())
}

#[test]
fn failed_save_preserves_live_edits_for_backup_and_retry() {
    use super::Port;
    use config_protocol::{MAX_MESSAGE, Request, Response, SaveState, decode, encode};

    let mut state = State::new();
    state.connect_virtual(&keyboards::ZSA_VOYAGER);
    let baseline = state.baseline.clone();
    state.set_key(0, 17, 4);
    let edited = state.record().unwrap();
    assert_ne!(baseline.as_ref(), Some(&edited));
    let (jobs, queue) = channel();
    let Port::Sim(mut sim) = std::mem::replace(&mut state.port, Port::Native(Worker { jobs }))
    else {
        unreachable!()
    };
    state.save();
    while let Ok(job) = queue.try_recv() {
        let reply = match decode::<Request>(&job.message) {
            Some(Request::Save) => {
                let mut buf = [0; MAX_MESSAGE];
                Ok(encode(&Response::Save(SaveState::Failed), &mut buf)
                    .unwrap()
                    .to_vec())
            }
            _ => sim.exchange(&job.message),
        };
        (job.then)(&mut state, reply);
    }
    assert!(!state.saving && state.ready().unwrap().dirty);
    assert_eq!(state.baseline, baseline);
    assert_eq!(state.record().unwrap(), edited);
    assert!(
        state
            .notice
            .as_ref()
            .unwrap()
            .1
            .contains("Settings → Backups")
    );
    state.port = Port::Sim(sim);
    state.save();
    assert!(!state.ready().unwrap().dirty);
    assert_eq!(state.baseline, Some(edited));
}

#[test]
fn colour_drags_keep_only_the_latest_preview_while_waiting_for_a_reply() {
    use super::Port;
    use config_protocol::{Request, Table, decode};

    let mut state = State::new();
    state.connect_virtual(&keyboards::ZSA_VOYAGER);
    state.open_colors();
    state.choose_color(1);
    let (jobs, queue) = channel();
    let Port::Sim(mut sim) = std::mem::replace(&mut state.port, Port::Native(Worker { jobs }))
    else {
        unreachable!()
    };
    let mut reply = |s: &mut State, red: u8| {
        let job = queue.try_recv().unwrap();
        let Some(Request::WriteTable {
            table: Table::Palette,
            offset: 4,
            data,
        }) = decode(&job.message)
        else {
            panic!("expected a palette write")
        };
        assert_eq!((data[0], data[3]), (red, 0));
        (job.then)(s, sim.exchange(&job.message));
    };
    for red in 1u8..=100 {
        state.drag_colour(|editor| editor.channel(0, red.into()));
        assert_eq!(state.ready().unwrap().shown(1)[0], red);
        assert_eq!(state.pending, 1);
    }
    reply(&mut state, 1);
    assert_eq!(state.pending, 1);
    state.drag_colour(|editor| editor.channel(0, 234));
    state.finish_colour_drag(false);
    reply(&mut state, 100);
    reply(&mut state, 234);
    assert_eq!(state.pending, 0);
    assert!(queue.try_recv().is_err());
    assert_eq!(sim.saves, 0);
}
