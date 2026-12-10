#!/bin/sh
set -eu
FERRIC_NTFS_USB_RO=3 exec sh "$(dirname "$0")/../ferric-ntfs/build.sh"
