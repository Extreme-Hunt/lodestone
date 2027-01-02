//! How a shortcut reaches the Lodestone that is already open: a socket in the
//! settings folder, which only the user can open.

use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::shortcut::Wish;

const NAME: &str = "open.sock";
/// The other side is on this computer.
const AT_MOST: Duration = Duration::from_secs(2);
const LONGEST: u64 = 200;
const HEARD: &[u8] = b"heard";

/// Listens until it is dropped.
pub struct Inbox {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Inbox {
    /// Only for the one Lodestone that is open with this folder.
    pub fn new(dir: &Path, heard: impl Fn(Wish) + Send + 'static) -> io::Result<Self> {
        let path = dir.join(NAME);
        // Of a Lodestone that was ended.
        crate::files::remove(&path)?;
        let listener = UnixListener::bind(&path)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            for caller in listener.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                match caller.and_then(read) {
                    Ok(Some((wish, caller))) => {
                        heard(wish);
                        answer(caller);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        crate::log::note("listening to a shortcut", &e);
                        // Without room for another one this would go on and on.
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        });
        Ok(Self {
            path,
            stop,
            thread: Some(thread),
        })
    }
}

fn read(caller: UnixStream) -> io::Result<Option<(Wish, UnixStream)>> {
    caller.set_read_timeout(Some(AT_MOST))?;
    caller.set_write_timeout(Some(AT_MOST))?;
    let mut text = String::new();
    (&caller).take(LONGEST).read_to_string(&mut text)?;
    Ok(Wish::from_words(&text).map(|wish| (wish, caller)))
}

fn answer(mut caller: UnixStream) {
    // Who asked may be gone. The game starts anyway.
    let _ = caller.write_all(HEARD);
}

/// A shortcut that comes from now on opens its own Lodestone.
impl Drop for Inbox {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wakes it, so that it sees that.
        let woken = UnixStream::connect(&self.path).is_ok();
        let _ = std::fs::remove_file(&self.path);
        if let Some(thread) = self.thread.take().filter(|_| woken) {
            let _ = thread.join();
        }
    }
}

/// Returns whether the open Lodestone heard it.
pub fn send(dir: &Path, wish: &Wish) -> bool {
    let ask = || {
        let mut other = UnixStream::connect(dir.join(NAME))?;
        other.set_read_timeout(Some(AT_MOST))?;
        other.set_write_timeout(Some(AT_MOST))?;
        other.write_all(wish.words().as_bytes())?;
        other.shutdown(std::net::Shutdown::Write)?;
        let mut answer = vec![];
        other.take(LONGEST).read_to_end(&mut answer)?;
        io::Result::Ok(answer == HEARD)
    };
    ask().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;
    use crate::clients::Client;

    #[test]
    fn a_shortcut_reaches_the_open_lodestone() {
        let dir = tempfile::tempdir().unwrap();
        let wish = Wish::new(Client::Hdos, "1").unwrap();
        assert!(!send(dir.path(), &wish), "nobody there");
        // Left behind by one that was ended.
        drop(UnixListener::bind(dir.path().join(NAME)).unwrap());
        assert!(!send(dir.path(), &wish));
        let (tell, heard) = channel();
        let inbox = Inbox::new(dir.path(), move |wish| tell.send(wish).unwrap()).unwrap();
        for _ in 0..2 {
            assert!(send(dir.path(), &wish));
            assert_eq!(heard.recv_timeout(AT_MOST).unwrap(), wish);
        }
        // Nonsense, and one that leaves at once.
        let mut other = UnixStream::connect(dir.path().join(NAME)).unwrap();
        other.write_all(b"rm -rf 1").unwrap();
        drop(other);
        drop(UnixStream::connect(dir.path().join(NAME)).unwrap());
        assert!(send(dir.path(), &wish));
        assert_eq!(heard.recv_timeout(AT_MOST).unwrap(), wish);
        assert!(heard.try_recv().is_err());
        drop(inbox);
        assert!(!send(dir.path(), &wish), "it is closing");
        assert!(!dir.path().join(NAME).exists());
    }
}
