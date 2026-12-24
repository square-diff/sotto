//! The state directory: order files, seen ids, journal and lock.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::errors::{state_error, AppError, EXIT_BUSY};
use crate::model::{self, Order, State};

const SUFFIX: &str = ".json";

pub struct Store {
    orders_dir: PathBuf,
    seen_path: PathBuf,
    journal_path: PathBuf,
    lock_path: PathBuf,
}

/// The lock file, removed when this value is dropped.
pub struct Lock {
    path: PathBuf,
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Store {
    pub fn new(root: &str) -> Self {
        let root = Path::new(root);
        Store {
            orders_dir: root.join("orders"),
            seen_path: root.join("seen.txt"),
            journal_path: root.join("journal.log"),
            lock_path: root.join("lock"),
        }
    }

    pub fn prepare(&self) -> io::Result<()> {
        fs::create_dir_all(&self.orders_dir)
    }

    pub fn acquire_lock(&self) -> Result<Lock, AppError> {
        if self.lock_path.exists() {
            let message = format!("another command holds {}", self.lock_path.display());
            return Err(AppError::new(EXIT_BUSY, message));
        }
        fs::write(&self.lock_path, "locked\n")?;
        Ok(Lock {
            path: self.lock_path.clone(),
        })
    }

    /// All orders, checked, sorted by id.
    pub fn load_orders(&self, config: &Config) -> Result<Vec<Order>, AppError> {
        let mut names = Vec::new();
        if self.orders_dir.is_dir() {
            for entry in fs::read_dir(&self.orders_dir)? {
                names.push(entry?.file_name().to_string_lossy().into_owned());
            }
            names.sort();
        }
        let mut orders = Vec::new();
        for name in &names {
            let order_id = match name.strip_suffix(SUFFIX) {
                Some(order_id) => order_id,
                None => continue,
            };
            let text = fs::read_to_string(self.orders_dir.join(name))?;
            let data = serde_json::from_str(&text)
                .map_err(|_| state_error(format!("{} is not valid JSON", name)))?;
            orders.push(model::from_state(&data, order_id, config)?);
        }
        orders.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(orders)
    }

    pub fn save_order(&self, order: &Order) -> io::Result<()> {
        let path = self.orders_dir.join(format!("{}{}", order.id, SUFFIX));
        write_atomic(&path, &format!("{}\n", model::to_state(order)))
    }

    pub fn remove_order(&self, order_id: &str) -> io::Result<()> {
        fs::remove_file(self.orders_dir.join(format!("{}{}", order_id, SUFFIX)))
    }

    /// Change the state of an order, save it and journal the change.
    pub fn transition(&self, order: &mut Order, new_state: State) -> Result<(), AppError> {
        let old_state = order.state;
        order.state = new_state;
        self.save_order(order)?;
        self.append_journal(&order.id, old_state.as_str(), new_state.as_str())
    }

    pub fn load_seen(&self) -> io::Result<Vec<String>> {
        read_lines(&self.seen_path)
    }

    pub fn save_seen(&self, seen: &[String]) -> io::Result<()> {
        let text: String = seen
            .iter()
            .map(|order_id| format!("{}\n", order_id))
            .collect();
        write_atomic(&self.seen_path, &text)
    }

    pub fn read_journal(&self) -> io::Result<Vec<String>> {
        read_lines(&self.journal_path)
    }

    pub fn append_journal(
        &self,
        order_id: &str,
        old_state: &str,
        new_state: &str,
    ) -> Result<(), AppError> {
        let lines = self.read_journal()?;
        let seq = match lines.last() {
            Some(line) => line.split(' ').next().unwrap_or("").parse::<u64>()? + 1,
            None => 1,
        };
        let mut file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(&self.journal_path)?;
        file.write_all(format!("{} {} {} {}\n", seq, order_id, old_state, new_state).as_bytes())?;
        Ok(())
    }
}

/// The non-empty lines of a text file; no lines if it does not exist.
fn read_lines(path: &Path) -> io::Result<Vec<String>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(path)?;
    Ok(text
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path)
}
