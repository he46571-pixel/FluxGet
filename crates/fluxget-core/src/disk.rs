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

/// Per-worker async double-buffered 1 MB coalescing writer so disk I/O runs concurrently
/// with network reads without stalling download throughput.
pub struct BufferedSegmentWriter {
    disk: Arc<RandomAccessFile>,
    buffer: Vec<u8>,
    buffer_start_offset: u64,
    pending_flush: Option<tokio::task::JoinHandle<io::Result<()>>>,
}

impl BufferedSegmentWriter {
    pub fn new(disk: Arc<RandomAccessFile>, initial_offset: u64) -> Self {
        Self {
            disk,
            buffer: take_write_buffer(),
            buffer_start_offset: initial_offset,
            pending_flush: None,
        }
    }

    async fn await_pending_flush(&mut self) -> io::Result<()> {
        if let Some(handle) = self.pending_flush.take() {
            handle
                .await
                .map_err(|e| io::Error::other(format!("磁碟執行緒錯誤: {e}")))??;
        }
        Ok(())
    }

    async fn enqueue_flush(&mut self) -> io::Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        self.await_pending_flush().await?;
        let start = self.buffer_start_offset;
        let payload = std::mem::replace(&mut self.buffer, take_write_buffer());
        let disk = self.disk.clone();
        self.pending_flush = Some(tokio::task::spawn_blocking(move || {
            let res = disk.write_all_at(start, &payload);
            return_write_buffer(payload);
            res
        }));
        self.buffer_start_offset = start;
        Ok(())
    }

    pub async fn write(&mut self, offset: u64, mut chunk: &[u8]) -> io::Result<()> {
        if !self.buffer.is_empty()
            && self.buffer_start_offset + self.buffer.len() as u64 != offset
        {
            self.enqueue_flush().await?;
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
                self.enqueue_flush().await?;
            }
        }
        Ok(())
    }

    pub async fn flush(&mut self) -> io::Result<()> {
        self.enqueue_flush().await?;
        self.await_pending_flush().await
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

/// Computes streaming MD5 hex digest (RFC 1321, pure Rust) on a blocking thread.
pub async fn compute_file_md5(path: PathBuf) -> Result<String> {
    tokio::task::spawn_blocking(move || -> Result<String> {
        let mut f = File::open(&path)
            .with_context(|| format!("無法開啟檔案進行 MD5 校驗: {}", path.display()))?;
        let mut hasher = Md5Hasher::new();
        let mut buf = vec![0u8; 512 * 1024];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(hasher.finalize_hex())
    })
    .await
    .context("MD5 計算任務中斷")?
}

/// Parses `"sha256:<hex>"`, `"md5:<hex>"`, raw 64-char hex (sha256), or raw 32-char hex (md5).
/// Returns `(algorithm, lowercase_hex)`.
pub fn parse_expected_hash(raw: &str) -> Result<(&'static str, String)> {
    let trimmed = raw.trim();
    if let Some((algo, digest)) = trimmed.split_once(':') {
        let algo_lower = algo.trim().to_ascii_lowercase();
        let hex_clean = digest.trim().to_ascii_lowercase();
        match algo_lower.as_str() {
            "sha256" | "sha-256" => {
                if hex_clean.len() != 64 || !hex_clean.bytes().all(|b| b.is_ascii_hexdigit()) {
                    anyhow::bail!("無效的 SHA-256 雜湊格式");
                }
                return Ok(("sha256", hex_clean));
            }
            "md5" => {
                if hex_clean.len() != 32 || !hex_clean.bytes().all(|b| b.is_ascii_hexdigit()) {
                    anyhow::bail!("無效的 MD5 雜湊格式");
                }
                return Ok(("md5", hex_clean));
            }
            other => anyhow::bail!("不支援的雜湊演算法：{other}"),
        }
    }
    let hex_clean = trimmed.to_ascii_lowercase();
    if hex_clean.len() == 64 && hex_clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(("sha256", hex_clean))
    } else if hex_clean.len() == 32 && hex_clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(("md5", hex_clean))
    } else {
        anyhow::bail!("無法辨識的雜湊值格式（需為 64 字元 SHA-256 或 32 字元 MD5）")
    }
}

/// Pure-Rust RFC 1321 streaming MD5 implementation.
pub struct Md5Hasher {
    state: [u32; 4],
    count: u64,
    buffer: [u8; 64],
    buf_len: usize,
}

impl Default for Md5Hasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Md5Hasher {
    pub fn new() -> Self {
        Self {
            state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476],
            count: 0,
            buffer: [0u8; 64],
            buf_len: 0,
        }
    }

    pub fn update(&mut self, input: &[u8]) {
        self.count = self.count.wrapping_add(input.len() as u64);
        let mut offset = 0usize;
        if self.buf_len > 0 {
            let need = 64 - self.buf_len;
            if input.len() >= need {
                self.buffer[self.buf_len..64].copy_from_slice(&input[..need]);
                let block = self.buffer;
                self.compress(&block);
                self.buf_len = 0;
                offset = need;
            } else {
                self.buffer[self.buf_len..self.buf_len + input.len()].copy_from_slice(input);
                self.buf_len += input.len();
                return;
            }
        }
        while offset + 64 <= input.len() {
            let mut block = [0u8; 64];
            block.copy_from_slice(&input[offset..offset + 64]);
            self.compress(&block);
            offset += 64;
        }
        if offset < input.len() {
            let rem = input.len() - offset;
            self.buffer[..rem].copy_from_slice(&input[offset..]);
            self.buf_len = rem;
        }
    }

    pub fn finalize(mut self) -> [u8; 16] {
        let bit_len = self.count.wrapping_mul(8);
        self.update(&[0x80]);
        if self.buf_len > 56 {
            let zeros = [0u8; 64];
            self.update(&zeros[..64 - self.buf_len]);
        }
        let pad_len = 56 - self.buf_len;
        if pad_len > 0 {
            let zeros = [0u8; 56];
            self.update(&zeros[..pad_len]);
        }
        self.update(&bit_len.to_le_bytes());

        let mut out = [0u8; 16];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        out
    }

    pub fn finalize_hex(self) -> String {
        hex::encode(self.finalize())
    }

    fn compress(&mut self, block: &[u8; 64]) {
        const S: [u32; 64] = [
            7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
            5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
            4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
            6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
        ];
        const K: [u32; 64] = [
            0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee,
            0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
            0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be,
            0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
            0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa,
            0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
            0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
            0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
            0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c,
            0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
            0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05,
            0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
            0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039,
            0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
            0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1,
            0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
        ];

        let mut m = [0u32; 16];
        for (i, chunk) in block.chunks_exact(4).enumerate() {
            m[i] = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }

        let [mut a, mut b, mut c, mut d] = self.state;
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = temp;
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_md5_rfc1321_vectors() {
        let cases = [
            ("", "d41d8cd98f00b204e9800998ecf8427e"),
            ("a", "0cc175b9c0f1b6a831c399e269772661"),
            ("abc", "900150983cd24fb0d6963f7d28e17f72"),
            ("message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
            (
                "abcdefghijklmnopqrstuvwxyz",
                "c3fcd3d76192e4007dfb496cca67e13b",
            ),
        ];
        for (input, expected) in cases {
            let mut h = Md5Hasher::new();
            h.update(input.as_bytes());
            assert_eq!(h.finalize_hex(), expected);
        }
    }

    #[test]
    fn test_parse_expected_hash() {
        let (a, d) = parse_expected_hash("MD5:900150983CD24FB0D6963F7D28E17F72").unwrap();
        assert_eq!(a, "md5");
        assert_eq!(d, "900150983cd24fb0d6963f7d28e17f72");
        let sha = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let (a2, d2) = parse_expected_hash(sha).unwrap();
        assert_eq!(a2, "sha256");
        assert_eq!(d2, sha);
        assert!(parse_expected_hash("bad").is_err());
    }
}
