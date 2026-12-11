use std::{
    fs,
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail, Result};
use ashpd::desktop::{
    remote_desktop::{DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions},
    PersistMode, Session,
};
use futures_util::StreamExt;
use remotepc_host::linux;
use serde_json::Value;
use tokio::{sync::mpsc as async_channel, time::timeout};

const UNAVAILABLE: &str = "Włącz sterowanie w oknie RemotePC na komputerze.";
const INPUT_TIMEOUT: Duration = Duration::from_secs(5);

enum Request {
    Start,
    Send(Input, Instant, mpsc::SyncSender<Result<()>>),
}

enum Input {
    Motion(f64, f64),
    Click(i32),
    Paste,
}

pub struct Portal {
    requests: async_channel::Sender<Request>,
    state: Arc<Mutex<String>>,
    token: PathBuf,
}

impl Portal {
    pub fn new(token: PathBuf) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (requests, receiver) = async_channel::channel(24);
        let state = Arc::new(Mutex::new("Włącz sterowanie myszą i klawiaturą.".into()));
        let current = Arc::clone(&state);
        let state_file = token.clone();
        std::thread::Builder::new()
            .name("rpc-portal".into())
            .spawn(move || runtime.block_on(run(receiver, current, state_file)))?;
        Ok(Self {
            requests,
            state,
            token,
        })
    }

    pub fn has_restore_token(&self) -> bool {
        self.token.is_file()
    }

    pub fn start(&self) {
        let _ = self.requests.try_send(Request::Start);
    }

    pub fn state(&self) -> String {
        self.state.lock().unwrap().clone()
    }

    pub fn send(&self, op: &str, request: &Value) -> Result<()> {
        let input = match op {
            "move" => Input::Motion(coordinate(request, "dx"), coordinate(request, "dy")),
            "click" => match request["button"].as_str() {
                Some("left") => Input::Click(272),
                Some("right") => Input::Click(273),
                _ => bail!("Nieznany przycisk."),
            },
            "paste" => Input::Paste,
            _ => bail!("Nieznana operacja sterowania."),
        };
        let (answer, replies) = mpsc::sync_channel(1);
        let deadline = Instant::now() + INPUT_TIMEOUT;
        self.requests
            .try_send(Request::Send(input, deadline, answer))
            .map_err(|_| anyhow!(UNAVAILABLE))?;
        replies
            .recv_timeout(INPUT_TIMEOUT)
            .map_err(|_| anyhow!("Przekroczono czas odpowiedzi KDE."))?
    }
}

fn coordinate(request: &Value, axis: &str) -> f64 {
    request[axis]
        .as_f64()
        .unwrap_or_default()
        .clamp(-500.0, 500.0)
}

async fn run(
    mut receiver: async_channel::Receiver<Request>,
    state: Arc<Mutex<String>>,
    token: PathBuf,
) {
    while let Some(request) = receiver.recv().await {
        if let Request::Send(_, _, answer) = request {
            let _ = answer.send(Err(anyhow!(UNAVAILABLE)));
            continue;
        }
        *state.lock().unwrap() = "Oczekiwanie na zgodę KDE…".into();
        let startup = timeout(Duration::from_secs(135), start_session(&token)).await;
        let (portal, session) = match startup {
            Ok(Ok(active)) => active,
            Ok(Err(error)) => {
                *state.lock().unwrap() = error.to_string().chars().take(150).collect();
                continue;
            }
            Err(_) => {
                *state.lock().unwrap() = "Nie przyznano dostępu w oknie KDE.".into();
                continue;
            }
        };
        *state.lock().unwrap() = "Mysz i klawiatura gotowe.".into();
        let watched = session.receive_closed().await;
        if let Ok(closed) = watched {
            tokio::pin!(closed);
            loop {
                tokio::select! {
                    _ = closed.next() => break,
                    request = receiver.recv() => match request {
                        None => break,
                        Some(Request::Start) => {},
                        Some(Request::Send(input, deadline, answer)) => {
                            let available = deadline.saturating_duration_since(Instant::now());
                            let result = if available.is_zero() {
                                Err(anyhow!("Przekroczono czas odpowiedzi KDE."))
                            } else {
                                timeout(available, send_input(&portal, &session, input)).await
                                    .map_err(|_| anyhow!("Przekroczono czas odpowiedzi KDE."))
                                    .and_then(|result| result)
                            };
                            let _ = answer.send(result);
                        }
                    }
                }
            }
        }
        let _ = timeout(INPUT_TIMEOUT, session.close()).await;
        *state.lock().unwrap() = "Sesja sterowania zakończona. Włącz ją ponownie.".into();
    }
}

async fn start_session(token_file: &PathBuf) -> Result<(RemoteDesktop, Session<RemoteDesktop>)> {
    let portal = RemoteDesktop::new().await?;
    let session = portal.create_session(Default::default()).await?;
    let selected = DeviceType::KEYBOARD | DeviceType::POINTER;
    let mut options = SelectDevicesOptions::default().set_devices(selected);
    if portal.version() >= 2 {
        let token = fs::read_to_string(token_file).ok();
        options = options
            .set_persist_mode(PersistMode::ExplicitlyRevoked)
            .set_restore_token(
                token
                    .as_deref()
                    .map(str::trim)
                    .filter(|token| !token.is_empty()),
            );
    }

    let setup = async {
        portal.select_devices(&session, options).await?.response()?;
        let result = portal
            .start(&session, None, Default::default())
            .await?
            .response()?;
        if !result.devices().contains(selected) {
            bail!("Potrzebna jest zgoda na wskaźnik i klawiaturę.");
        }
        if let Some(token) = result.restore_token() {
            linux::atomic_write(token_file, token.as_bytes())?;
        }
        Ok(())
    }
    .await;
    if let Err(error) = setup {
        let _ = session.close().await;
        return Err(error);
    }
    Ok((portal, session))
}

async fn send_input(
    portal: &RemoteDesktop,
    session: &Session<RemoteDesktop>,
    input: Input,
) -> Result<()> {
    match input {
        Input::Motion(dx, dy) => {
            portal
                .notify_pointer_motion(session, dx, dy, Default::default())
                .await?
        }
        Input::Click(button) => {
            for state in [KeyState::Pressed, KeyState::Released] {
                portal
                    .notify_pointer_button(session, button, state, Default::default())
                    .await?;
            }
        }
        Input::Paste => {
            for (key, state) in [
                (29, KeyState::Pressed),
                (47, KeyState::Pressed),
                (47, KeyState::Released),
                (29, KeyState::Released),
            ] {
                portal
                    .notify_keyboard_keycode(session, key, state, Default::default())
                    .await?;
            }
        }
    }
    Ok(())
}
