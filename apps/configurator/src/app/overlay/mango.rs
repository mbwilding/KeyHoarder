use super::{AppHandle, State};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

#[derive(serde::Deserialize)]
struct Cursor {
    monitor: String,
}

fn monitor(socket: &Path) -> Option<String> {
    let mut stream = UnixStream::connect(socket).ok()?;
    let timeout = Some(Duration::from_millis(100));
    stream.set_read_timeout(timeout).ok()?;
    stream.set_write_timeout(timeout).ok()?;
    stream.write_all(b"get cursorpos\n").ok()?;
    let mut line = String::new();
    BufReader::new(stream.take(4096))
        .read_line(&mut line)
        .ok()?;
    Some(serde_json::from_str::<Cursor>(&line).ok()?.monitor)
}

pub(super) fn watch(app: AppHandle<State>) -> Option<mpsc::Sender<()>> {
    let socket = std::env::var_os("MANGO_INSTANCE_SIGNATURE")?;
    let (stop, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("overlay-monitor".into())
        .spawn(move || {
            let mut previous = None;
            loop {
                let current = monitor(Path::new(&socket));
                if previous != current {
                    previous.clone_from(&current);
                    app.update_if(move |s, _| {
                        let desktop = &s.manager.desktop;
                        if desktop.cursor.is_some()
                            && !desktop.options.primary_display
                            && let Some(host) = &desktop.host
                        {
                            host.set_display(crate::ui::overlay::display_target(
                                false,
                                current.as_deref(),
                                &desktop.displays,
                            ));
                        }
                        false
                    });
                }
                if !matches!(
                    rx.recv_timeout(Duration::from_millis(80)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    break;
                }
            }
        })
        .ok()?;
    Some(stop)
}
