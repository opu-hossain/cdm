use std::collections::HashSet;
use std::ffi::{CString, OsString};
use std::fs;
use std::mem::MaybeUninit;
use std::os::unix::{
    ffi::{OsStrExt as _, OsStringExt as _},
    fs::MetadataExt as _,
};
use std::path::{Path, PathBuf};

use crate::model::{StorageUsage, StorageVolume};

#[derive(PartialEq, Eq, Hash)]
enum Filesystem {
    Device(libc::dev_t),
    Btrfs(PathBuf),
}

struct Mount {
    device: libc::dev_t,
    source: PathBuf,
    target: PathBuf,
    btrfs: bool,
}

impl Mount {
    fn filesystem(&self) -> Filesystem {
        if self.btrfs {
            Filesystem::Btrfs(
                fs::canonicalize(&self.source).unwrap_or_else(|_| self.source.clone()),
            )
        } else {
            Filesystem::Device(self.device)
        }
    }
}

pub(crate) fn read_storage() -> Vec<StorageVolume> {
    let Ok(table) = fs::read("/proc/self/mountinfo") else {
        return Vec::new();
    };
    let mut mounts: Vec<_> = table
        .split(|&byte| byte == b'\n')
        .filter_map(parse_mount)
        .collect();
    // Prefer the top-level mount to a bind mount or a Btrfs subvolume.
    mounts.sort_by(|a, b| {
        a.target
            .components()
            .count()
            .cmp(&b.target.components().count())
            .then_with(|| a.target.cmp(&b.target))
    });
    let mut seen = HashSet::new();
    let mut volumes = Vec::new();
    for mount in mounts {
        let filesystem = mount.filesystem();
        if seen.contains(&filesystem) {
            continue;
        }
        // Another mount can cover a path that is still listed in mountinfo.
        if !fs::metadata(&mount.target).is_ok_and(|metadata| metadata.dev() == mount.device) {
            continue;
        }
        if let Some(usage) = read_usage(&mount.target) {
            seen.insert(filesystem);
            volumes.push(StorageVolume::new(
                mount.target.to_string_lossy().into_owned(),
                mount.source.to_string_lossy().into_owned(),
                usage,
            ));
        }
    }
    volumes
}

fn parse_mount(line: &[u8]) -> Option<Mount> {
    let mut fields = line.split(|&byte| byte == b' ');
    let device = std::str::from_utf8(fields.nth(2)?).ok()?;
    let (major, minor) = device.split_once(':')?;
    let major = major.parse().ok()?;
    let minor = minor.parse().ok()?;
    let target = mount_path(fields.nth(1)?);
    fields.find(|&field| field == b"-")?;
    let btrfs = fields.next()? == b"btrfs";
    let source = mount_path(fields.next()?);
    // Device paths include Btrfs subvolumes and FUSE-backed block volumes.
    // Exclude loop images, RAM disks, virtual filesystems, and network mounts.
    if !source.starts_with("/dev")
        || source == Path::new("/dev/fuse")
        || major == 7
        || major == 1
        || source.as_os_str().as_bytes().starts_with(b"/dev/loop")
        || source.as_os_str().as_bytes().starts_with(b"/dev/zram")
    {
        return None;
    }
    Some(Mount {
        device: libc::makedev(major, minor),
        source,
        target,
        btrfs,
    })
}

fn mount_path(mut field: &[u8]) -> PathBuf {
    let mut path = Vec::with_capacity(field.len());
    while let Some((&byte, rest)) = field.split_first() {
        let escaped = match field.get(..4) {
            Some(b"\\040") => Some(b' '),
            Some(b"\\011") => Some(b'\t'),
            Some(b"\\012") => Some(b'\n'),
            Some(b"\\134") => Some(b'\\'),
            _ => None,
        };
        path.push(escaped.unwrap_or(byte));
        field = if escaped.is_some() { &field[4..] } else { rest };
    }
    PathBuf::from(OsString::from_vec(path))
}

fn read_usage(path: &Path) -> Option<StorageUsage> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut info = MaybeUninit::<libc::statvfs>::uninit();
    if unsafe { libc::statvfs(path.as_ptr(), info.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: statvfs initialized the result on success.
    let info = unsafe { info.assume_init() };
    fn bytes(blocks: impl Into<u64>, block_size: impl Into<u64>) -> u64 {
        blocks.into().saturating_mul(block_size.into())
    }
    let total = bytes(info.f_blocks, info.f_frsize);
    (total > 0).then(|| {
        StorageUsage::new(
            total,
            bytes(info.f_blocks.saturating_sub(info.f_bfree), info.f_frsize),
            bytes(info.f_bavail.min(info.f_bfree), info.f_frsize),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mountinfo_decodes_device_mounts_and_ignores_pseudo_filesystems() {
        let mount = parse_mount(br"20 1 8:3 / /media/My\040Disk rw - ext4 /dev/sda3 rw").unwrap();
        assert_eq!(mount.target, Path::new("/media/My Disk"));
        assert_eq!(mount.source, Path::new("/dev/sda3"));
        for line in [
            &b"21 1 0:1 / /run rw - tmpfs tmpfs rw"[..],
            &b"22 1 7:1 / /snap/app ro - squashfs /dev/loop1 ro"[..],
            &b"23 1 0:2 / /net rw - nfs host:/share rw"[..],
        ] {
            assert!(parse_mount(line).is_none());
        }
    }

    #[test]
    fn bind_mounts_and_btrfs_subvolumes_share_capacity() {
        let mounts = [
            &b"20 1 8:3 / / rw - ext4 /dev/sda3 rw"[..],
            &b"21 1 8:3 /data /mnt/data rw - ext4 /dev/sda3 rw"[..],
            &b"22 1 0:24 /@ / rw - btrfs /dev/sdb3 rw"[..],
            &b"23 1 0:25 /@home /home rw - btrfs /dev/sdb3 rw"[..],
        ];
        let [root, bind, system, home] = mounts.map(|line| parse_mount(line).unwrap());
        assert!(root.filesystem() == bind.filesystem());
        assert!(system.filesystem() == home.filesystem());
        assert!(root.filesystem() != system.filesystem());
    }
}
