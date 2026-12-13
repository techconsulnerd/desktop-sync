use std::time::Duration;

use tokio::process::Child;
use tokio::sync::watch;
use tokio::time::timeout;

use crate::error::AppError;

pub async fn cancelled(signal: &mut watch::Receiver<bool>) {
    loop {
        if *signal.borrow_and_update() {
            return;
        }
        if signal.changed().await.is_err() {
            return;
        }
    }
}

pub async fn stop_child(child: &mut Child) -> Result<(), AppError> {
    match child.try_wait() {
        Ok(Some(_)) => return Ok(()),
        Ok(None) => {}
        Err(_) => {
            return Err(AppError::Sidecar(
                "cannot inspect child process".to_string(),
            ))
        }
    }
    if child.start_kill().is_err() {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return Ok(());
        }
        return Err(AppError::Sidecar("cannot stop child process".to_string()));
    }
    timeout(Duration::from_secs(2), child.wait())
        .await
        .map_err(|_| AppError::Sidecar("child cleanup timed out".to_string()))?
        .map_err(|_| AppError::Sidecar("cannot reap child process".to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancellation_is_sticky_and_does_not_miss_early_signals() {
        let (sender, mut receiver) = watch::channel(false);
        sender.send_replace(true);
        timeout(Duration::from_secs(1), cancelled(&mut receiver))
            .await
            .unwrap();
    }
}
