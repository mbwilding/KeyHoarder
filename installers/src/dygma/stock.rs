use super::{
    Backup,
    focus::{self, Bridge, Step},
};
use crate::{
    Package, Target,
    restore::{Pending, Phase},
};

#[cfg(not(target_arch = "wasm32"))]
use super::native::{Link, Port, open, program};
#[cfg(target_arch = "wasm32")]
use super::web::{Link, Port, open, program};
use dygma_neuron_loader::Stage;

struct Focus<'a> {
    link: &'a mut Link,
    progress: &'a mut dyn FnMut(Step),
    writing: Option<&'static str>,
    migration: Option<Migration<'a>>,
}

struct Migration<'a> {
    package: &'a Package,
    checkpoint: &'a mut dyn FnMut(&Pending) -> Result<(), String>,
    pending: Option<Pending>,
}

impl Bridge for Focus<'_> {
    async fn request(&mut self, packet: &[u8], seconds: u8) -> Result<String, String> {
        self.link.request(packet, seconds).await
    }

    async fn restart(&mut self) -> Option<String> {
        self.link.write(b"upgrade.neuron\n").await.err().map(|_| {
            "We couldn’t confirm the restart. Continue only if your Neuron is ready to update."
                .into()
        })
    }

    fn milliseconds(&self) -> f64 {
        self.link.milliseconds()
    }
    async fn pause(&self) {
        self.link.pause().await
    }

    fn remember(&mut self, chip: [u32; 2], backup: &Backup) -> Result<(), String> {
        let migration = self
            .migration
            .as_mut()
            .ok_or("No controller migration requested.")?;
        let mut pending = Pending::new(backup.target, chip, &backup.model)?;
        pending.bind(migration.package);
        (migration.checkpoint)(&pending)?;
        migration.pending = Some(pending);
        Ok(())
    }
    fn progress(&mut self, step: Step) {
        if let Step::Writing(side, ..) = step {
            self.writing = Some(side);
        }
        (self.progress)(step);
    }
}

pub async fn wired(
    target: Target,
    scanner: &[u8],
    mut progress: impl FnMut(Step),
) -> Result<Option<String>, Failure> {
    let board = target.keyboard;
    let mut link = open((board.usb_vendor, board.usb_product), Port::Focus)
        .await
        .map_err(Failure::Stopped)?;
    let mut focus = Focus {
        link: &mut link,
        progress: &mut progress,
        migration: None,
        writing: None,
    };
    let result = focus::wired(target, &mut focus, scanner).await.map_err(|reason| match focus.writing {
        Some(side) => Failure::Recovery(format!(
            "Stopped during the {side} scanner update. {reason} Keep the Neuron on stock firmware and recover the halves with Bazecor."
        )),
        None => Failure::Stopped(reason),
    });
    link.close().await;
    result
}

pub enum Failure {
    Permission,
    Stopped(String),
    RetryChooser(String),
    Recovery(String),
}

pub async fn scanners(
    package: &Package,
    target: Target,
    mut progress: impl FnMut(Step),
    mut checkpoint: impl FnMut(&Pending) -> Result<(), String>,
) -> Result<Option<String>, Failure> {
    let (_, scanner) = super::images(package, target).map_err(Failure::Stopped)?;
    let mut link = open(target.usb(), Port::Focus)
        .await
        .map_err(Failure::Stopped)?;
    let mut focus = Focus {
        link: &mut link,
        progress: &mut progress,
        migration: Some(Migration {
            package,
            checkpoint: &mut checkpoint,
            pending: None,
        }),
        writing: None,
    };
    let result = async {
        if let Err(reason) = focus::prepare(&mut focus, target, scanner).await {
            return Err(match focus.writing {
                Some(side) => Failure::Recovery(format!(
                    "Stopped during the {side} scanner update. {reason} The Neuron is still on \
                    stock firmware."
                )),
                None => Failure::Stopped(reason),
            });
        }
        let Some(Migration {
            pending: Some(mut pending),
            checkpoint,
            ..
        }) = focus.migration.take()
        else {
            return Err(Failure::Recovery(
                "The temporary settings are unavailable.".into(),
            ));
        };
        pending.phase = Phase::Loader;
        checkpoint(&pending).map_err(Failure::Recovery)?;
        Ok(focus.restart().await)
    }
    .await;
    link.close().await;
    result
}

pub async fn controller(
    automatic: bool,
    package: &Package,
    pending: &mut Pending,
    progress: impl FnMut(Stage, usize, usize),
    checkpoint: impl Fn(&Pending) -> Result<(), String>,
) -> Result<(), Failure> {
    let target = pending
        .target()
        .filter(|_| pending.phase == Phase::Loader && pending.matches(package))
        .ok_or_else(|| Failure::Recovery("The original firmware package is unavailable.".into()))?;
    let (image, _) = super::images(package, target).map_err(Failure::Recovery)?;
    let ops = dygma_neuron_loader::stock_script(image);
    #[cfg(target_arch = "wasm32")]
    let mut link = super::web::loader(target.loader(), automatic).await?;
    #[cfg(not(target_arch = "wasm32"))]
    let mut link = open(target.loader(), Port::Loader { automatic })
        .await
        .map_err(Failure::RetryChooser)?;
    let result = async {
        pending.phase = Phase::Programming;
        checkpoint(pending)?;
        program(&mut link, image, ops, progress).await?;
        pending.phase = Phase::Restore;
        checkpoint(pending)
    }
    .await;
    link.close().await;
    result.map_err(Failure::Recovery)
}

#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore = "requires a Defy running stock firmware, DYGMA_BACKUP and KEYHOARDER_WEB_FIRMWARE"]
fn attached_stock_read_only() {
    let target = crate::targets()
        .find(|t| t.keyboard.model == "defy")
        .unwrap();
    let file = std::fs::read(std::env::var_os("DYGMA_BACKUP").unwrap()).unwrap();
    let backup = Backup::parse(target, &file).unwrap();
    let dir = std::env::var_os("KEYHOARDER_WEB_FIRMWARE").unwrap();
    embassy_futures::block_on(async {
        let package = Package::from_directory(target, dir.as_ref()).await.unwrap();
        let mut link = open(target.usb(), Port::Focus).await.unwrap();
        let mut focus = Focus {
            link: &mut link,
            progress: &mut |_| {},
            migration: Some(Migration {
                package: &package,
                checkpoint: &mut |_| panic!("unexpected checkpoint"),
                pending: None,
            }),
            writing: None,
        };
        let (_, _, captured) = focus::inspect(&mut focus, target).await.unwrap();
        let record = config_client::model::record;
        assert!(record(&captured.model).unwrap() == record(&backup.model).unwrap());
        assert!(focus.writing.is_none() && focus.migration.unwrap().pending.is_none());
    })
}
