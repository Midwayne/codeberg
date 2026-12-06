package update

import "syscall"

// networkFilesystems are Linux file system magic numbers for file systems
// shared between machines, or FUSE, which may be one.
var networkFilesystems = map[int64]bool{
	0x6969:     true, // NFS
	0x517b:     true, // SMB
	0xff534d42: true, // CIFS
	0xfe534d42: true, // SMB2
	0x73757245: true, // Coda
	0x5346414f: true, // AFS
	0x01021997: true, // 9P
	0x65735546: true, // FUSE, such as sshfs
	0x00c36400: true, // Ceph
	0x01161970: true, // GFS2
	0x0bd00bd0: true, // Lustre
}

// networkFilesystem reports whether dir is on a file system other machines
// may share, or cannot be checked.
var networkFilesystem = func(dir string) bool {
	var stat syscall.Statfs_t
	if err := syscall.Statfs(dir, &stat); err != nil {
		return true
	}

	return networkFilesystems[int64(stat.Type)]
}
