use anyhow::{Context, Result};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

pub const WRITE_BUFFER_SIZE: usize = 1024 * 1024; // 1 MB per worker buffer to minimize random disk I/O
const MAX_POOLED_BUFFERS: usize = 64;

fn buffer_pool() -> &'static Mutex<Vec<Vec<u8>>> {
    static POOL: OnceLock<Mutex<Vec<Vec<u8>>>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(Vec::with_capacity(16)))
}

fn take_write_buffer() -> Vec<u8> {
    let mut guard = buffer_pool().lock();
    if let Some(mut buf) = guard.pop() {
        buf.clear();
        buf
    } else {
        Vec::with_capacity(WRITE_BUFFER_SIZE)
    }
}

fn return_write_buffer(mut buf: Vec<u8>) {
    if buf.capacity() < WRITE_BUFFER_SIZE {
        return;
    }
    buf.clear();
    let mut guard = buffer_pool().lock();
    if guard.len() < MAX_POOLED_BUFFERS {
        guard.push(buf);
    }
}

#[derive(Debug)]
pub struct RandomAccessFile {
    file: File,
    part_path: PathBuf,
    sparse_enabled: bool,
}

impl RandomAccessFile {
    pub fn open_or_create(
        part_path: &Path,
        total_bytes: Option<u64>,
        truncate_existing: bool,
    ) -> Result<Arc<Self>> {
        if let Some(parent) = part_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("無法建立下載目錄: {}", parent.display()))?;
        }

        let existed_before = part_path.exists() && !truncate_existing;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(truncate_existing)
            .open(part_path)
            .with_context(|| format!("無法開啟暫存檔: {}", part_path.display()))?;

        let mut sparse_enabled = false;
        if let Some(size) = total_bytes {
            if size > 0 {
                let current_len = file.metadata().map(|m| m.len()).unwrap_or(0);
                if !existed_before || current_len == 0 {
                    sparse_enabled = try_enable_sparse(&file);
                    file.set_len(size)
                        .with_context(|| format!("無法預配置檔案大小 ({size} bytes)"))?;
                } else {
                    sparse_enabled = true;
                }
            }
        }

        Ok(Arc::new(Self {
            file,
            part_path: part_path.to_path_buf(),
            sparse_enabled,
        }))
    }

    pub fn is_sparse(&self) -> bool {
        self.sparse_enabled
    }

    pub fn part_path(&self) -> &Path {
        &self.part_path
    }

    /// Lock-free concurrent random-access write at an exact byte offset.
    pub fn write_all_at(&self, mut offset: u64, mut data: &[u8]) -> io::Result<()> {
        while !data.is_empty() {
            let written = write_once_at(&self.file, offset, data)?;
            if written == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "磁碟寫入回傳 0 bytes (磁碟空間可能已滿)",
                ));
            }
            offset += written as u64;
            data = &data[written..];
        }
        Ok(())
    }

    pub fn sync_data(&self) -> io::Result<()> {
        self.file.sync_data()
    }
}

#[cfg(target_os = "windows")]
fn try_enable_sparse(file: &File) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;
    use windows_sys::Win32::System::IO::DeviceIoControl;

    let mut bytes_returned: u32 = 0;
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle() as _,
            FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut bytes_returned,
            std::ptr::null_mut(),
        )
    };
    ok != 0
}

#[cfg(not(target_os = "windows"))]
fn try_enable_sparse(_file: &File) -> bool {
    // Modern POSIX filesystems (ext4, xfs, btrfs, apfs) automatically create sparse holes on set_len
    true
}

#[cfg(target_os = "windows")]
fn write_once_at(file: &File, offset: u64, data: &[u8]) -> io::Result<usize> {
    use std::os::windows::fs::FileExt;
    file.seek_write(data, offset)
}

#[cfg(unix)]
fn write_once_at(file: &File, offset: u64, data: &[u8]) -> io::Result<usize> {
    use std::os::unix::fs::FileExt;
    file.write_at(data, offset)
}

/// Per-worker 512 KB pooled coalescing write buffer to minimize random IOPS and protect HDD/SSD longevity.
pub struct BufferedSegmentWriter {
    disk: Arc<RandomAccessFile>,
    buffer: Vec<u8>,
    buffer_start_offset: u64,
}

impl BufferedSegmentWriter {
    pub fn new(disk: Arc<RandomAccessFile>, initial_offset: u64) -> Self {
        Self {
            disk,
            buffer: take_write_buffer(),
            buffer_start_offset: initial_offset,
        }
    }

    pub async fn write(&mut self, offset: u64, mut chunk: &[u8]) -> io::Result<()> {
        if !self.buffer.is_empty()
            && self.buffer_start_offset + self.buffer.len() as u64 != offset
        {
            self.flush().await?;
        }

        let mut cur_offset = offset;
        while !chunk.is_empty() {
            if self.buffer.is_empty() {
                self.buffer_start_offset = cur_offset;
            }
            let space = WRITE_BUFFER_SIZE - self.buffer.len();
            let take = space.min(chunk.len());
            self.buffer.extend_from_slice(&chunk[..take]);
            chunk = &chunk[take..];
            cur_offset += take as u64;

            if self.buffer.len() >= WRITE_BUFFER_SIZE {
                self.flush().await?;
            }
        }
        Ok(())
    }

    pub async fn flush(&mut self) -> io::Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        let start = self.buffer_start_offset;
        let payload = std::mem::replace(&mut self.buffer, take_write_buffer());
        let disk = self.disk.clone();
        tokio::task::spawn_blocking(move || {
            let res = disk.write_all_at(start, &payload);
            return_write_buffer(payload);
            res
        })
        .await
        .map_err(|e| io::Error::other(format!("磁碟執行緒錯誤: {e}")))??;
        self.buffer_start_offset = start;
        Ok(())
    }
}

impl Drop for BufferedSegmentWriter {
    fn drop(&mut self) {
        if self.buffer.capacity() >= WRITE_BUFFER_SIZE {
            let buf = std::mem::take(&mut self.buffer);
            return_write_buffer(buf);
        }
    }
}

/// Atomically renames `<file>.fluxpart` to final filename, avoiding overwriting existing completed files.
pub fn finalize_part_file(part_path: &Path, save_dir: &Path, desired_filename: &str) -> Result<PathBuf> {
    let final_path = resolve_unique_path(save_dir, desired_filename);
    std::fs::rename(part_path, &final_path).with_context(|| {
        format!(
            "無法將暫存檔 {} 重新命名為 {}",
            part_path.display(),
            final_path.display()
        )
    })?;
    Ok(final_path)
}

fn resolve_unique_path(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match filename.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, Some(e)),
        _ => (filename, None),
    };
    for idx in 1..10_000 {
        let numbered = match ext {
            Some(e) => format!("{stem} ({idx}).{e}"),
            None => format!("{stem} ({idx})"),
        };
        let p = dir.join(numbered);
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{}_{}", uuid::Uuid::new_v4(), filename))
}

/// Computes streaming SHA-256 hex digest on a blocking thread.
pub async fn compute_file_sha256(path: PathBuf) -> Result<String> {
    tokio::task::spawn_blocking(move || -> Result<String> {
        let mut f = File::open(&path)
            .with_context(|| format!("無法開啟檔案進行 SHA-256 校驗: {}", path.display()))?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 512 * 1024];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(hex::encode(hasher.finalize()))
    })
    .await
    .context("SHA-256 計算任務中斷")?
}
