//! Native transport: a worker thread owns the device and answers queued jobs in order.

use super::Job;
#[cfg(target_os = "android")]
use super::android::{connect, scan};
use crate::app::State;
use config_client::Client;
#[cfg(desktop)]
use config_client::hid;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

/// Runs a change on the UI thread.
pub type Post = Box<dyn Fn(Box<dyn FnOnce(&mut State) + Send>) + Send>;

pub struct Worker {
    jobs: Sender<Job>,
}

impl Worker {
    pub(crate) fn queued() -> (Self, Receiver<Job>) {
        let (jobs, queue) = channel();
        (Self { jobs }, queue)
    }

    pub fn send(&self, job: Job) -> Result<(), Job> {
        self.jobs.send(job).map_err(|e| e.0)
    }
}

pub use super::Found;

#[cfg(desktop)]
fn identify(endpoint: hid::Endpoint) -> Option<Found> {
    let name = if endpoint.bluetooth {
        endpoint
            .name
            .unwrap_or_else(|| tr!("manager.keyboard").into())
    } else {
        let mut candidates = keyboards::usb_candidates(endpoint.usb?);
        let first = candidates.next()?;
        if candidates.next().is_some() {
            endpoint
                .name
                .unwrap_or_else(|| tr!("manager.keyboard").into())
        } else {
            first.display_name.to_owned()
        }
    };
    Some(Found {
        name,
        id: endpoint.usb,
        path: endpoint.path,
        bluetooth: endpoint.bluetooth,
    })
}

#[cfg(desktop)]
pub fn scan() -> Result<Vec<Found>, String> {
    let endpoints =
        hid::devices().map_err(|e| tr!("native.could_not_list_hid_keyboards_e", e = e))?;
    Ok(endpoints.into_iter().filter_map(identify).collect())
}

pub(crate) async fn choose_installed(usb: (u16, u16)) -> Result<Found, String> {
    wait_for_keyboard(usb, 8)
}

fn installed(found: Vec<Found>, usb: (u16, u16)) -> Result<Option<Found>, String> {
    let mut matches = found
        .into_iter()
        .filter(|d| !d.bluetooth && d.id == Some(usb));
    let first = matches.next();
    if matches.next().is_some() {
        return Err(tr!("native.connect_only_the_keyboard_you_just_installed").into());
    }
    Ok(first)
}

pub(super) fn wait_for_keyboard(usb: (u16, u16), attempts: u8) -> Result<Found, String> {
    for attempt in 0..attempts {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(400));
        }
        if let Some(device) = installed(scan()?, usb)? {
            return Ok(device);
        }
    }
    Err(tr!("native.keyboard_not_found_check_the_usb_connection").into())
}

#[cfg(desktop)]
fn connect(found: &Found) -> Result<hid::Connection, String> {
    let device = hid::Connection::open(&found.path).map_err(|error| {
        #[cfg(target_os = "linux")]
        if error.kind() == std::io::ErrorKind::PermissionDenied {
            return tr!(
                "native.no_permission_to_open_found_path_display",
                path = found.name,
                setup = tr!("linux.setup")
            );
        }
        let advice = if cfg!(target_os = "macos") {
            tr!("native.check_input_monitoring_in_system_settings_under")
        } else {
            tr!("native.close_other_configurators_and_reconnect_the_keyboard")
        };
        tr!(
            "native.cannot_open_found_name_advice_error",
            found_name = found.name,
            advice = advice,
            error = error
        )
    })?;
    if config_client::Transport::bluetooth(&device) != found.bluetooth {
        return Err(tr!("native.the_keyboard_connection_changed_reconnect_it_and").into());
    }
    Ok(device)
}

pub fn open(found: &Found, post: Post) -> Result<(Worker, String), String> {
    #[cfg(desktop)]
    let device = connect(found)?;
    #[cfg(target_os = "android")]
    let found = found.clone();
    let name = found.description();
    let (worker, queue) = Worker::queued();
    std::thread::Builder::new()
        .name("keyboard".into())
        .spawn(move || {
            #[cfg(target_os = "android")]
            let device = match connect(&found) {
                Ok(device) => device,
                Err(why) => {
                    post(Box::new(move |s| s.connect_failed(why)));
                    return;
                }
            };
            run(Client::new(device), queue, post)
        })
        .map_err(|e| e.to_string())?;
    Ok((worker, name))
}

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
                s.disconnected(tr!("session.the_keyboard_was_disconnected"))
            }));
            return;
        }
    }
}

#[cfg(desktop)]
pub fn watch(handle: rune::AppHandle<State>) -> std::io::Result<()> {
    let first = subscribe();
    std::thread::Builder::new()
        .name("HID discovery".into())
        .spawn(move || {
            let mut subscription = first;
            loop {
                if let Ok(listen) = subscription {
                    listen(&handle);
                }
                std::thread::sleep(Duration::from_secs(5));
                subscription = subscribe();
                refresh(&handle);
            }
        })?;
    Ok(())
}

#[cfg(desktop)]
fn refresh(handle: &rune::AppHandle<State>) {
    if let Ok(found) = scan() {
        handle.update(move |s, _| s.discovery_changed(found, true));
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn subscribe() -> std::io::Result<impl FnOnce(&rune::AppHandle<State>) + Send + 'static> {
    use futures_lite::StreamExt;
    let backend = async_hid::HidBackend::default();
    let mut changes = backend
        .watch()
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(move |handle: &rune::AppHandle<State>| {
        while pollster::block_on(changes.next()).is_some() {
            std::thread::sleep(Duration::from_millis(150));
            while let Some(Some(_)) =
                pollster::block_on(futures_lite::future::poll_once(changes.next()))
            {}
            refresh(handle);
        }
    })
}

#[cfg(target_os = "linux")]
fn subscribe() -> std::io::Result<impl FnOnce(&rune::AppHandle<State>) + Send + 'static> {
    let fd = watch_directory(Path::new("/dev"))?;
    Ok(move |handle: &rune::AppHandle<State>| {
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
            refresh(handle);
        }
    })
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
                    s.page = Page::Layout;
                    s.connect_to(&found);
                    s.notify(
                        Tone::Good,
                        tr!("native.settings_restored_saved_and_verified"),
                    );
                }
                Err(why) => s.install.stage = Stage::Reconnect(Some(why)),
            }
        });
    });
}

fn restore_device(
    handle: &rune::AppHandle<State>,
    pending: &firmware_installer::restore::Pending,
    retry: bool,
) -> Result<Found, String> {
    let usb = pending
        .target()
        .ok_or(tr!("native.unknown_keyboard"))?
        .usb();
    let found = wait_for_keyboard(usb, if retry { 1 } else { 30 })?;
    std::thread::sleep(Duration::from_millis(300));
    let device = connect(&found)?;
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

#[test]
fn discovery_filters_unregistered_usb_collections_and_restores_over_usb_only() {
    let usb = (0x3297, 0x1977);
    let endpoint = |id| hid::Endpoint {
        path: "usb".into(),
        usb: Some(id),
        bluetooth: false,
        name: None,
    };
    assert!(identify(endpoint((0xffff, 0xffff))).is_none());
    let wired = identify(endpoint(usb)).unwrap();
    assert_eq!(wired.name, keyboards::ZSA_VOYAGER_CLASSIC.name);
    assert_eq!(wired.description(), "USB");
    let wireless = identify(hid::Endpoint {
        path: "bt".into(),
        usb: None,
        name: Some("Bluetooth keyboard".into()),
        bluetooth: true,
    })
    .unwrap();
    assert_eq!(wireless.connection_label(), "Bluetooth");
    assert_eq!(wireless.description(), "Bluetooth");
    assert_eq!(installed(vec![wireless.clone()], usb), Ok(None));
    assert_eq!(
        installed(vec![wireless, wired.clone()], usb),
        Ok(Some(wired.clone()))
    );
    let mut duplicate = wired.clone();
    duplicate.path = "usb2".into();
    assert!(installed(vec![wired, duplicate], usb).is_err());
}

#[test]
fn failed_save_preserves_live_edits_for_backup_and_retry() {
    use super::Port;
    use config_protocol::{MAX_MESSAGE, Request, Response, SaveState, decode, encode};

    let mut state = State::new();
    state.connect_virtual(&keyboards::ZSA_VOYAGER_CLASSIC);
    let baseline = state.baseline.clone();
    state.set_key(0, 17, 4);
    let edited = state.record().unwrap();
    assert_ne!(baseline.as_ref(), Some(&edited));
    let (worker, queue) = Worker::queued();
    let Port::Sim(mut sim) = std::mem::replace(&mut state.port, Port::Native(worker)) else {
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
            .contains("Settings and choose Backups")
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
    state.connect_virtual(&keyboards::ZSA_VOYAGER_CLASSIC);
    state.open_colors();
    state.choose_color(1);
    let (worker, queue) = Worker::queued();
    let Port::Sim(mut sim) = std::mem::replace(&mut state.port, Port::Native(worker)) else {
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
