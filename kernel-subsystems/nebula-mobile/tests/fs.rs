//! FAT32 and the VFS against images made by the real `mkfs.fat`. Files are cross-checked
//! with mtools and the result with `fsck.fat`, so those tools must be installed
//! (`dosfstools`, `mtools`).

use nebula_core::drivers::storage::{BlockDevice, ramdisk::RamDisk};
use nebula_core::error::KernelError;
use nebula_core::fs::fat32::{Fat32, short_name};
use nebula_core::fs::vfs::*;
use std::path::PathBuf;
use std::process::Command;

struct Image {
    path: PathBuf,
    dir: PathBuf,
}

impl Drop for Image {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn run(cmd: &str, args: &[&str]) -> (bool, Vec<u8>) {
    let out = Command::new(cmd)
        .args(args)
        .env("MTOOLS_SKIP_CHECK", "1")
        .output()
        .unwrap_or_else(|e| panic!("cannot run {cmd} (install dosfstools and mtools): {e}"));
    let mut all = out.stdout;
    all.extend(out.stderr);
    (out.status.success(), all)
}

fn tool(name: &str) -> String {
    for p in ["/usr/sbin/", "/sbin/"] {
        if std::path::Path::new(&format!("{p}{name}")).exists() {
            return format!("{p}{name}");
        }
    }
    name.into()
}

impl Image {
    fn new(label: &str, kib: u32, sectors_per_cluster: u32) -> Self {
        let dir = std::env::temp_dir().join(format!("nebula-fs-{label}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("disk.img");
        let (ok, log) = run(
            &tool("mkfs.fat"),
            &[
                "-C",
                "-F",
                "32",
                "-s",
                &sectors_per_cluster.to_string(),
                path.to_str().unwrap(),
                &kib.to_string(),
            ],
        );
        assert!(ok, "{}", String::from_utf8_lossy(&log));
        Image { path, dir }
    }
    fn img(&self) -> &str {
        self.path.to_str().unwrap()
    }
    fn put(&self, name: &str, data: &[u8]) {
        let host = self.dir.join("in");
        std::fs::write(&host, data).unwrap();
        let (ok, log) = run(
            "mcopy",
            &[
                "-o",
                "-i",
                self.img(),
                host.to_str().unwrap(),
                &format!("::{name}"),
            ],
        );
        assert!(ok, "{}", String::from_utf8_lossy(&log));
    }
    fn get(&self, name: &str) -> Vec<u8> {
        let host = self.dir.join("out");
        let _ = std::fs::remove_file(&host);
        let (ok, log) = run(
            "mcopy",
            &[
                "-i",
                self.img(),
                &format!("::{name}"),
                host.to_str().unwrap(),
            ],
        );
        assert!(ok, "{}", String::from_utf8_lossy(&log));
        std::fs::read(host).unwrap()
    }
    fn mkdir(&self, name: &str) {
        assert!(run("mmd", &["-i", self.img(), &format!("::{name}")]).0);
    }
    fn fsck(&self, bytes: &[u8]) {
        std::fs::write(&self.path, bytes).unwrap();
        let (ok, log) = run(&tool("fsck.fat"), &["-n", "-V", self.img()]);
        assert!(ok, "fsck: {}", String::from_utf8_lossy(&log));
    }
    fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.path).unwrap()
    }
}

fn pattern(n: usize, seed: u8) -> Vec<u8> {
    (0..n)
        .map(|i| (i % 251) as u8 ^ seed ^ (i >> 9) as u8)
        .collect()
}

fn read_all<D: BlockDevice>(v: &mut Vfs<Fat32<D>>, path: &str) -> Vec<u8> {
    let fd = v.open(1, path, O_RDONLY).unwrap();
    let mut out = Vec::new();
    let mut buf = [0; 700]; // deliberately not a multiple of the sector size
    loop {
        let n = v.read(1, fd, &mut buf).unwrap();
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
    }
    v.close(1, fd).unwrap();
    out
}

fn list<D: BlockDevice>(v: &mut Vfs<Fat32<D>>, path: &str) -> Vec<String> {
    let fd = v.open(1, path, O_RDONLY).unwrap();
    let mut names = Vec::new();
    while let Some(e) = v.read_dir(1, fd).unwrap() {
        names.push(String::from_utf8(e.name().to_vec()).unwrap());
    }
    v.close(1, fd).unwrap();
    names.sort();
    names
}

#[test]
fn reads_what_mtools_wrote() {
    let img = Image::new("read", 40_000, 1);
    let big = pattern(20_000, 3);
    img.put("BIG.BIN", &big);
    img.put("empty.txt", b"");
    img.put("A Long File Name.text", b"long");
    img.mkdir("SUB");
    img.put("SUB/inner.txt", b"nested");
    let mut bytes = img.bytes();
    let mut v = Vfs::new(Fat32::mount(RamDisk::new(&mut bytes)).unwrap());
    assert_eq!(read_all(&mut v, "/big.bin"), big);
    assert_eq!(read_all(&mut v, "/EMPTY.TXT"), b"");
    assert_eq!(read_all(&mut v, "/sub/INNER.TXT"), b"nested");
    assert_eq!(list(&mut v, "/SUB"), ["INNER.TXT"]);
    let root = list(&mut v, "/");
    assert_eq!(root.len(), 4, "{root:?}");
    assert!(root.iter().any(|n| n.starts_with("ALONGF~1")));
    assert_eq!(v.open(1, "/missing", O_RDONLY), Err(KernelError::NotFound));
    assert_eq!(
        v.open(1, "/big.bin/x", O_RDONLY),
        Err(KernelError::NotDirectory)
    );
    assert_eq!(v.open(1, "/SUB", O_WRONLY), Err(KernelError::IsDirectory));
    assert_eq!(
        v.open(1, "big.bin", O_RDONLY),
        Err(KernelError::InvalidArgument)
    );
}

#[test]
fn writes_are_readable_by_mtools_and_pass_fsck() {
    let img = Image::new("write", 40_000, 1);
    img.mkdir("LOGS");
    let mut bytes = img.bytes();
    let first = pattern(5000, 1);
    let second = pattern(3000, 2);
    {
        let mut v = Vfs::new(Fat32::mount(RamDisk::new(&mut bytes)).unwrap());
        let fd = v.open(1, "/new.bin", O_WRONLY | O_CREAT).unwrap();
        // Odd chunk sizes cross sector and cluster boundaries.
        for chunk in first.chunks(333) {
            assert_eq!(v.write(1, fd, chunk).unwrap(), chunk.len());
        }
        v.close(1, fd).unwrap();
        let fd = v.open(1, "/new.bin", O_WRONLY | O_APPEND).unwrap();
        v.write(1, fd, &second).unwrap();
        v.close(1, fd).unwrap();

        let fd = v.open(1, "/LOGS/a.log", O_RDWR | O_CREAT).unwrap();
        v.write(1, fd, b"old contents that will be truncated")
            .unwrap();
        v.close(1, fd).unwrap();
        let fd = v.open(1, "/LOGS/a.log", O_WRONLY | O_TRUNC).unwrap();
        v.write(1, fd, b"new").unwrap();
        v.close(1, fd).unwrap();

        // Enough files to grow both directories past one cluster (16 entries).
        for i in 0..40 {
            for dir in ["", "/LOGS"] {
                let fd = v
                    .open(1, &format!("{dir}/F{i}.DAT"), O_WRONLY | O_CREAT)
                    .unwrap();
                v.write(1, fd, &[i as u8; 10]).unwrap();
                v.close(1, fd).unwrap();
            }
        }
        assert_eq!(list(&mut v, "/LOGS").len(), 41);
        assert_eq!(
            read_all(&mut v, "/NEW.BIN"),
            [&first[..], &second[..]].concat()
        );
    }
    img.fsck(&bytes);
    assert_eq!(img.get("NEW.BIN"), [&first[..], &second[..]].concat());
    assert_eq!(img.get("LOGS/A.LOG"), b"new");
    assert_eq!(img.get("LOGS/F39.DAT"), [39; 10]);
}

#[test]
fn multi_sector_clusters_work() {
    let img = Image::new("spc", 300_000, 8);
    let mut bytes = img.bytes();
    let data = pattern(50_000, 9);
    {
        let mut v = Vfs::new(Fat32::mount(RamDisk::new(&mut bytes)).unwrap());
        let fd = v.open(1, "/X.BIN", O_WRONLY | O_CREAT).unwrap();
        v.write(1, fd, &data).unwrap();
        v.close(1, fd).unwrap();
        assert_eq!(read_all(&mut v, "/X.BIN"), data);
    }
    img.fsck(&bytes);
    assert_eq!(img.get("X.BIN"), data);
}

#[test]
fn a_full_disk_reports_no_space_and_stays_consistent() {
    let img = Image::new("full", 1_000, 1);
    let mut bytes = img.bytes();
    {
        let mut v = Vfs::new(Fat32::mount(RamDisk::new(&mut bytes)).unwrap());
        let fd = v.open(1, "/FILL", O_WRONLY | O_CREAT).unwrap();
        let chunk = [0x55; 4096];
        let mut total = 0;
        let end = loop {
            match v.write(1, fd, &chunk) {
                Ok(n) => total += n,
                Err(e) => break e,
            }
            assert!(total < 2_000_000);
        };
        assert_eq!(end, KernelError::NoSpace);
        assert!(total > 500_000);
        v.close(1, fd).unwrap();
    }
    img.fsck(&bytes);
}

#[test]
fn descriptors_are_owned_exclusive_for_writers_and_reclaimed() {
    let img = Image::new("fd", 40_000, 1);
    img.put("A.TXT", b"abc");
    let mut bytes = img.bytes();
    let mut v = Vfs::new(Fat32::mount(RamDisk::new(&mut bytes)).unwrap());
    let fd = v.open(1, "/A.TXT", O_RDONLY).unwrap();
    assert_eq!(fd, FIRST_FD);
    let mut b = [0; 8];
    assert_eq!(v.read(2, fd, &mut b), Err(KernelError::BadDescriptor));
    assert_eq!(v.write(1, fd, b"x"), Err(KernelError::BadDescriptor));
    assert_eq!(v.open(2, "/A.TXT", O_WRONLY), Err(KernelError::Busy));
    let second = v.open(2, "/A.TXT", O_RDONLY).unwrap();
    v.close(2, second).unwrap();
    for bad in [0, 2, 99, usize::MAX] {
        assert_eq!(v.close(1, bad), Err(KernelError::BadDescriptor));
    }
    v.close_all(1).unwrap();
    assert_eq!(v.read(1, fd, &mut b), Err(KernelError::BadDescriptor));
    for _ in 0..MAX_OPEN {
        v.open(1, "/", O_RDONLY).unwrap();
    }
    assert_eq!(v.open(1, "/", O_RDONLY), Err(KernelError::TooManyOpen));
}

#[test]
fn hostile_images_are_rejected_without_panicking() {
    let img = Image::new("bad", 40_000, 1);
    img.put("A.BIN", &pattern(4000, 0));
    let good = img.bytes();
    assert!(Fat32::mount(RamDisk::new(&mut vec![0; 4096])).is_err());
    // Damage each boot-sector byte in turn: mount may fail or succeed, never panic.
    for i in 0..90 {
        for v in [0u8, 1, 0x80, 0xff] {
            let mut head = good[..].to_vec();
            head[i] = v;
            if let Ok(fs) = Fat32::mount(RamDisk::new(&mut head)) {
                let mut vfs = Vfs::new(fs);
                if let Ok(fd) = vfs.open(1, "/A.BIN", O_RDONLY) {
                    let _ = vfs.read(1, fd, &mut [0; 8192]);
                }
            }
        }
    }
    // A self-referencing cluster chain must end in an error, not a loop.
    let mut looped = good.clone();
    let reserved = u16::from_le_bytes([good[14], good[15]]) as usize * 512;
    looped[reserved + 3 * 4..reserved + 4 * 4].copy_from_slice(&3u32.to_le_bytes());
    let mut v = Vfs::new(Fat32::mount(RamDisk::new(&mut looped)).unwrap());
    let fd = v.open(1, "/A.BIN", O_WRONLY | O_TRUNC);
    assert!(fd.is_err(), "freeing a looped chain must fail");
}

#[test]
fn short_names() {
    assert_eq!(short_name("init.elf"), Some(*b"INIT    ELF"));
    assert_eq!(short_name("README"), Some(*b"README     "));
    for bad in [
        "",
        ".",
        "..",
        "toolongname",
        "a.long",
        "a b",
        "a/b",
        ".hidden",
        "x.",
    ] {
        assert_eq!(short_name(bad), None, "{bad:?}");
    }
}
