use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const LOCK_FILENAME: &str = ".lokus.instance.lock";
const CLEANUP_LOCK_FILENAME: &str = ".lokus.instance.cleanup.lock";
const TMP_LOCK_PREFIX: &str = ".lokus.instance.tmp.";
const WIRE_PING: &str = "PING_FOCUS";
const WIRE_PING_LINE: &[u8] = b"PING_FOCUS\n";
const WIRE_OK_LINE: &[u8] = b"LOKUS_OK\n";
const WIRE_OK: &str = "LOKUS_OK";
const PROBE_TIMEOUT: Duration = Duration::from_millis(250);
const ACCEPT_POLL_INTERVAL: Duration = Duration::from_millis(25);
const RETRY_SLEEP: Duration = Duration::from_millis(10);
const CLEANUP_STALE_AGE: Duration = Duration::from_secs(5);
const MAX_LOCK_ATTEMPTS: usize = 16;
const MAX_WIRE_LINE_BYTES: u64 = 256;
const ALREADY_RUNNING_MSG: &str =
    "Lokus ya está abierto en otra ventana. Se enfocó la instancia existente.";

static LOCK_NONCE_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_nonce() -> u64 {
    let seq = LOCK_NONCE_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let high = (u64::from(std::process::id()) << 16) ^ (nanos & 0xFFFF_FFFF);
    ((high ^ (seq >> 32)) << 32) | (seq & 0xFFFF_FFFF)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstanceLockError {
    AlreadyRunning(String),
    Io(String),
}

impl std::fmt::Display for InstanceLockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyRunning(msg) | Self::Io(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for InstanceLockError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LockPayload {
    pid: u32,
    port: u16,
    #[serde(default)]
    nonce: u64,
}

pub struct InstanceGuard {
    lock_path: PathBuf,
    payload: LockPayload,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

fn remove_lock_if_owned(lock_path: &Path, expected: &LockPayload) {
    if let Ok(raw) = fs::read(lock_path) {
        if let Ok(current) = serde_json::from_slice::<LockPayload>(&raw) {
            if &current == expected {
                let _ = fs::remove_file(lock_path);
            }
        }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        remove_lock_if_owned(&self.lock_path, &self.payload);
    }
}

struct TempFileGuard {
    path: PathBuf,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn probe_existing_instance(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, PROBE_TIMEOUT) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(PROBE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(PROBE_TIMEOUT));
    if stream.write_all(WIRE_PING_LINE).is_err() {
        return false;
    }
    let _ = stream.flush();

    let mut reader = BufReader::new(Read::take(&stream, MAX_WIRE_LINE_BYTES));
    let mut response = String::new();
    match reader.read_line(&mut response) {
        Ok(n) if n > 0 => response.trim() == WIRE_OK,
        _ => false,
    }
}

fn create_temp_payload_file(dir: &Path, payload: &LockPayload) -> std::io::Result<TempFileGuard> {
    let tmp_path = dir.join(format!("{}{}.{}", TMP_LOCK_PREFIX, payload.pid, payload.nonce));
    let serialized = serde_json::to_string(payload)
        .map_err(|e| std::io::Error::new(ErrorKind::Other, e.to_string()))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)?;
    let guard = TempFileGuard { path: tmp_path };
    file.write_all(serialized.as_bytes())?;
    file.flush()?;
    file.sync_all()?;
    Ok(guard)
}

fn publish_lock_atomically(
    tmp_path: &Path,
    lock_path: &Path,
    payload: &LockPayload,
) -> std::io::Result<()> {
    match fs::hard_link(tmp_path, lock_path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::Unsupported => {
            let serialized = serde_json::to_string(payload)
                .map_err(|err| std::io::Error::new(ErrorKind::Other, err.to_string()))?;
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(lock_path)?;
            file.write_all(serialized.as_bytes())?;
            file.flush()?;
            file.sync_all()?;
            Ok(())
        }
        Err(e) => Err(e),
    }
}

fn is_cleanup_lock_stale(path: &Path, max_age: Duration) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let Ok(ts) = meta.modified().or_else(|_| meta.created()) else {
        return false;
    };
    SystemTime::now()
        .duration_since(ts)
        .map(|age| age > max_age)
        .unwrap_or(false)
}

fn try_acquire_cleanup_gate(cleanup_lock_path: &Path) -> std::io::Result<Option<TempFileGuard>> {
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(cleanup_lock_path)
    {
        Ok(mut file) => {
            let guard = TempFileGuard {
                path: cleanup_lock_path.to_path_buf(),
            };
            let _ = write!(file, "{}", std::process::id());
            Ok(Some(guard))
        }
        Err(ref e) if e.kind() == ErrorKind::AlreadyExists => Ok(None),
        Err(e) => Err(e),
    }
}

fn spawn_focus_listener<F>(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    mut on_focus: F,
) -> Result<JoinHandle<()>, InstanceLockError>
where
    F: FnMut() + Send + 'static,
{
    listener
        .set_nonblocking(true)
        .map_err(|e| InstanceLockError::Io(format!("No se pudo configurar socket de instancia: {}", e)))?;

    thread::Builder::new()
        .name("lokus-single-instance".to_string())
        .spawn(move || {
            while !stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(PROBE_TIMEOUT));
                        let _ = stream.set_write_timeout(Some(PROBE_TIMEOUT));

                        let mut reader = BufReader::new(Read::take(&stream, MAX_WIRE_LINE_BYTES));
                        let mut line = String::new();
                        if let Ok(n) = reader.read_line(&mut line) {
                            if n > 0 && line.trim() == WIRE_PING {
                                on_focus();
                                let _ = stream.write_all(WIRE_OK_LINE);
                                let _ = stream.flush();
                            }
                        }
                    }
                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(ACCEPT_POLL_INTERVAL);
                    }
                    Err(_) => break,
                }
            }
        })
        .map_err(|e| InstanceLockError::Io(format!("No se pudo iniciar hilo de instancia: {}", e)))
}

pub fn acquire_lock_in<F>(dir: &Path, on_focus: F) -> Result<InstanceGuard, InstanceLockError>
where
    F: FnMut() + Send + 'static,
{
    fs::create_dir_all(dir)
        .map_err(|e| InstanceLockError::Io(format!("No se pudo crear directorio de bloqueo: {}", e)))?;

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| InstanceLockError::Io(format!("No se pudo enlazar puerto local de instancia: {}", e)))?;
    let port = listener
        .local_addr()
        .map_err(|e| InstanceLockError::Io(format!("No se pudo leer puerto local de instancia: {}", e)))?
        .port();

    let lock_path = dir.join(LOCK_FILENAME);
    let cleanup_lock_path = dir.join(CLEANUP_LOCK_FILENAME);
    let payload = LockPayload {
        pid: std::process::id(),
        port,
        nonce: next_nonce(),
    };

    let tmp_guard = create_temp_payload_file(dir, &payload).map_err(|e| {
        InstanceLockError::Io(format!(
            "No se pudo preparar archivo temporal de bloqueo de instancia única: {}",
            e
        ))
    })?;

    let mut acquired = false;
    for _attempt in 0..MAX_LOCK_ATTEMPTS {
        match publish_lock_atomically(&tmp_guard.path, &lock_path, &payload) {
            Ok(()) => {
                acquired = true;
                break;
            }
            Err(ref e) if e.kind() == ErrorKind::AlreadyExists => {
                let snapshot = match fs::read(&lock_path) {
                    Ok(bytes) => bytes,
                    Err(ref read_err) if read_err.kind() == ErrorKind::NotFound => {
                        thread::sleep(RETRY_SLEEP);
                        continue;
                    }
                    Err(read_err) => {
                        return Err(InstanceLockError::Io(format!(
                            "No se pudo leer archivo de bloqueo de instancia única: {}",
                            read_err
                        )));
                    }
                };

                if let Ok(info) = serde_json::from_slice::<LockPayload>(&snapshot) {
                    if info.port != 0 && probe_existing_instance(info.port) {
                        return Err(InstanceLockError::AlreadyRunning(
                            ALREADY_RUNNING_MSG.to_string(),
                        ));
                    }
                }

                // Bloqueo obsoleto o corrupto: serializar la limpieza mediante puerta exclusiva
                // y solo desenlazar si los bytes siguen coincidiendo con la instantánea sondeada.
                match try_acquire_cleanup_gate(&cleanup_lock_path) {
                    Ok(Some(cleanup_guard)) => {
                        let still_same_stale = matches!(
                            fs::read(&lock_path),
                            Ok(current) if current == snapshot
                        );
                        if still_same_stale {
                            let _ = fs::remove_file(&lock_path);
                            if publish_lock_atomically(&tmp_guard.path, &lock_path, &payload).is_ok()
                            {
                                acquired = true;
                                drop(cleanup_guard);
                                break;
                            }
                        } else {
                            drop(cleanup_guard);
                            thread::sleep(RETRY_SLEEP);
                        }
                    }
                    Ok(None) => {
                        if is_cleanup_lock_stale(&cleanup_lock_path, CLEANUP_STALE_AGE) {
                            let _ = fs::remove_file(&cleanup_lock_path);
                        } else {
                            thread::sleep(RETRY_SLEEP);
                        }
                    }
                    Err(gate_err) => {
                        return Err(InstanceLockError::Io(format!(
                            "No se pudo coordinar limpieza de bloqueo obsoleto: {}",
                            gate_err
                        )));
                    }
                }
            }
            Err(e) => {
                return Err(InstanceLockError::Io(format!(
                    "No se pudo crear archivo de bloqueo de instancia única: {}",
                    e
                )));
            }
        }
    }

    drop(tmp_guard);

    if !acquired {
        if let Ok(bytes) = fs::read(&lock_path) {
            if let Ok(info) = serde_json::from_slice::<LockPayload>(&bytes) {
                if info.port != 0 && probe_existing_instance(info.port) {
                    return Err(InstanceLockError::AlreadyRunning(
                        ALREADY_RUNNING_MSG.to_string(),
                    ));
                }
            }
        }
        return Err(InstanceLockError::Io(
            "No se pudo adquirir bloqueo de instancia única tras múltiples intentos de contención"
                .to_string(),
        ));
    }

    let stop = Arc::new(AtomicBool::new(false));
    let handle = match spawn_focus_listener(listener, Arc::clone(&stop), on_focus) {
        Ok(h) => h,
        Err(err) => {
            remove_lock_if_owned(&lock_path, &payload);
            return Err(err);
        }
    };

    Ok(InstanceGuard {
        lock_path,
        payload,
        stop,
        handle: Some(handle),
    })
}

#[cfg(not(mobile))]
pub fn acquire_lock<F>(on_focus: F) -> Result<InstanceGuard, InstanceLockError>
where
    F: FnMut() + Send + 'static,
{
    let lock_path = crate::config::ruta_en_carpeta_config(LOCK_FILENAME);
    let dir = lock_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    acquire_lock_in(dir, on_focus)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temp_lock_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lokus_instancia_unica_{}_{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_acquire_and_release_on_drop() {
        let dir = temp_lock_dir("acquire_drop");
        let lock_file = dir.join(LOCK_FILENAME);

        {
            let guard = acquire_lock_in(&dir, || {}).expect("debe adquirir el bloqueo inicial");
            assert!(lock_file.exists(), "debe crear el archivo de bloqueo");
            let raw = fs::read_to_string(&lock_file).unwrap();
            let parsed: LockPayload = serde_json::from_str(&raw).unwrap();
            assert_eq!(parsed.pid, std::process::id());
            assert!(parsed.port > 0);
            drop(guard);
        }

        assert!(
            !lock_file.exists(),
            "Drop del guard debe eliminar el archivo de bloqueo"
        );

        let guard2 =
            acquire_lock_in(&dir, || {}).expect("debe permitir re-adquirir tras Drop del guard");
        drop(guard2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_second_instance_blocked_and_triggers_focus_callback() {
        let dir = temp_lock_dir("second_blocked");
        let focus_calls = Arc::new(AtomicUsize::new(0));
        let focus_calls_bg = Arc::clone(&focus_calls);

        let guard = acquire_lock_in(&dir, move || {
            focus_calls_bg.fetch_add(1, Ordering::SeqCst);
        })
        .expect("primera instancia debe adquirir el bloqueo");

        let err = match acquire_lock_in(&dir, || {}) {
            Ok(_) => panic!("segunda instancia debe ser bloqueada"),
            Err(e) => e,
        };
        assert!(
            matches!(err, InstanceLockError::AlreadyRunning(_)),
            "debe devolver AlreadyRunning, obtuvo: {:?}",
            err
        );
        assert_eq!(
            focus_calls.load(Ordering::SeqCst),
            1,
            "la segunda instancia debe disparar el callback de enfoque exactamente una vez"
        );

        drop(guard);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_stale_dead_port_lock_recovery() {
        let dir = temp_lock_dir("stale_port");
        let lock_file = dir.join(LOCK_FILENAME);

        let ephemeral = TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_port = ephemeral.local_addr().unwrap().port();
        drop(ephemeral);

        let stale = LockPayload {
            pid: 999_999,
            port: dead_port,
            nonce: 1,
        };
        fs::write(&lock_file, serde_json::to_string(&stale).unwrap()).unwrap();

        let guard = acquire_lock_in(&dir, || {})
            .expect("debe recuperarse de un bloqueo obsoleto con puerto cerrado");
        let current: LockPayload =
            serde_json::from_str(&fs::read_to_string(&lock_file).unwrap()).unwrap();
        assert_eq!(current.pid, std::process::id());
        assert_ne!(current.port, 0);
        assert_ne!(current.nonce, 0);

        drop(guard);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_drop_does_not_remove_foreign_lock() {
        let dir = temp_lock_dir("drop_owner_check");
        let lock_file = dir.join(LOCK_FILENAME);

        let guard = acquire_lock_in(&dir, || {}).expect("debe adquirir el bloqueo inicial");
        let foreign = LockPayload {
            pid: std::process::id(),
            port: guard.payload.port,
            nonce: guard.payload.nonce.wrapping_add(999),
        };
        let foreign_json = serde_json::to_string(&foreign).unwrap();
        fs::write(&lock_file, &foreign_json).unwrap();

        drop(guard);

        assert!(
            lock_file.exists(),
            "Drop no debe eliminar un bloqueo que ya pertenece a otro nonce"
        );
        assert_eq!(fs::read_to_string(&lock_file).unwrap(), foreign_json);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_corrupt_lock_file_recovery() {
        let dir = temp_lock_dir("corrupt_lock");
        let lock_file = dir.join(LOCK_FILENAME);

        fs::write(&lock_file, "{corrupt-json").unwrap();
        let guard =
            acquire_lock_in(&dir, || {}).expect("debe recuperarse de un bloqueo JSON corrupto");
        drop(guard);

        fs::write(&lock_file, r#"{"pid":123,"port":0}"#).unwrap();
        let guard2 =
            acquire_lock_in(&dir, || {}).expect("debe recuperarse de un bloqueo con puerto 0");
        drop(guard2);

        let _ = fs::remove_dir_all(&dir);
    }
}
