"""Make the Mac installer: a read-only dmg that opens on PhotoSort.app, an Applications
shortcut and a picture showing to drag one onto the other.

The window layout is a .DS_Store file this script writes itself, so the build needs no
Finder or signed-in desktop and gives the same window on every Mac.
"""
from pathlib import Path
import argparse
import ctypes
import os
import plistlib
import struct
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
ART = ROOT/'scripts/dmg'
VOLUME = 'PhotoSort'
BACKGROUND = '.background/background.tiff'
# Window content size, and each icon's center, in points. The picture matches these.
# On a Mac that prefers tabs, the dmg opens with Finder's sidebar, which takes about 160
# points of the width; the empty sides keep both icons in view there too.
WINDOW = (760, 400)
ICONS = {'PhotoSort.app': (255, 205), 'Applications': (505, 205)}
ICON_SIZE = 120
# Finder's saved window size includes the title bar.
TITLE_BAR = 28
# Seconds from the classic Mac epoch (1904) to the Unix one (1970).
MAC_EPOCH = 2082844800


def mac_time(seconds):
    return int(seconds) + MAC_EPOCH


def volume_created(mount):
    """The volume's creation time, as getattrlist reports it for the mounted root."""
    class AttrList(ctypes.Structure):
        _fields_ = [('bitmapcount', ctypes.c_ushort), ('reserved', ctypes.c_ushort),
                    ('commonattr', ctypes.c_uint32), ('volattr', ctypes.c_uint32),
                    ('dirattr', ctypes.c_uint32), ('fileattr', ctypes.c_uint32),
                    ('forkattr', ctypes.c_uint32)]
    ATTR_CMN_CRTIME, ATTR_VOL_INFO = 0x200, 0x80000000
    request = AttrList(bitmapcount=5, commonattr=ATTR_CMN_CRTIME, volattr=ATTR_VOL_INFO)
    buffer = ctypes.create_string_buffer(64)
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.getattrlist(os.fsencode(mount), ctypes.byref(request), buffer, len(buffer), 0) != 0:
        raise OSError(ctypes.get_errno(), f'getattrlist failed on {mount}')
    # A length word, then a timespec: 64-bit seconds and nanoseconds.
    return struct.unpack_from('<q', buffer.raw, 4)[0]


def alias(mount, relative):
    """A classic alias record to a file on the mounted volume; Finder keeps the
    background picture as one. It names the volume, the file's catalog IDs and paths."""
    target = mount/relative
    parent = target.parent
    name = target.name.encode()
    stat = target.stat()

    def tag(number, data):
        return struct.pack('>hH', number, len(data)) + data + (b'\0' if len(data) % 2 else b'')

    def unicode(text):
        return struct.pack('>H', len(text)) + text.encode('utf-16-be')

    tags = b''.join([
        tag(0, parent.name.encode()),
        tag(1, struct.pack('>I', parent.stat().st_ino)),
        tag(2, f'{VOLUME}:{relative.replace("/", ":")}'.encode()),
        tag(14, unicode(target.name)),
        tag(15, unicode(VOLUME)),
        tag(18, ('/'+relative).encode()),
        tag(19, f'/Volumes/{VOLUME}'.encode()),
        struct.pack('>hH', -1, 0),
    ])
    header = struct.pack(
        '>4shhh28sI2shI64sII4s4shhIh10s',
        b'\0'*4, 150+len(tags), 2, 0,
        bytes([len(VOLUME)]) + VOLUME.encode(), mac_time(volume_created(mount)), b'H+', 5,
        parent.stat().st_ino, bytes([len(name)]) + name, stat.st_ino, mac_time(stat.st_birthtime),
        b'\0'*4, b'\0'*4, -1, -1, 0, 0, b'\0'*10)
    return header + tags


def window_records(background_alias):
    """The .DS_Store records: window style, icon view and where each icon sits."""
    width, height = WINDOW
    window = dict(ContainerShowSidebar=False, PreviewPaneVisibility=False, ShowPathbar=False,
                  ShowSidebar=False, ShowStatusBar=False, ShowTabView=False, ShowToolbar=False,
                  SidebarWidth=0, WindowBounds=f'{{{{200, 200}}, {{{width}, {height+TITLE_BAR}}}}}')
    view = dict(viewOptionsVersion=1, arrangeBy='none', backgroundType=2,
                backgroundImageAlias=background_alias, backgroundColorRed=1.0,
                backgroundColorGreen=1.0, backgroundColorBlue=1.0, gridOffsetX=0.0, gridOffsetY=0.0,
                gridSpacing=100.0, iconSize=float(ICON_SIZE), textSize=13.0, labelOnBottom=True,
                showIconPreview=True, showItemInfo=False, scrollPositionX=0.0, scrollPositionY=0.0)
    blob = lambda value: plistlib.dumps(value, fmt=plistlib.FMT_BINARY)
    records = [('.', b'bwsp', b'blob', blob(window)), ('.', b'icvp', b'blob', blob(view)),
               ('.', b'vSrn', b'long', 1)]
    records += [(name, b'Iloc', b'blob', struct.pack('>IIII', x, y, 0xFFFFFFFF, 0xFFFF0000))
                for name, (x, y) in ICONS.items()]
    return records


def ds_store(records):
    """Encode records as a .DS_Store: a buddy-allocated file holding one B-tree leaf."""
    def record(name, code, kind, value):
        data = struct.pack('>I', len(value)) + value if kind == b'blob' else struct.pack('>I', value)
        return struct.pack('>I', len(name)) + name.encode('utf-16-be') + code + kind + data

    # Finder looks records up by name, ignoring case, then by code.
    leaf = b''.join(record(*r) for r in sorted(records, key=lambda r: (r[0].lower(), r[1])))
    leaf = struct.pack('>II', 0, len(records)) + leaf
    # Blocks are powers of two from 32 bytes, each at an offset that is a multiple of its
    # size, split from one 2 GiB space; the 32 bytes at offset 0 are the file header.
    free = {31: [0]}

    def allocate(size):
        width = max(5, (size-1).bit_length())
        have = min(w for w in free if w >= width and free[w])
        offset = free[have].pop(0)
        while have > width:
            have -= 1
            free.setdefault(have, []).append(offset + (1 << have))
        return offset, width

    allocate(32)
    blocks = [allocate(2048), allocate(20), allocate(len(leaf))]
    info_offset, _ = blocks[0]
    tree = struct.pack('>IIIII', 2, 0, len(records), 1, 0x1000)
    addresses = [offset | width for offset, width in blocks]
    info = struct.pack('>II', len(addresses), 0) + struct.pack(f'>{len(addresses)}I', *addresses)
    info += b'\0'*4*(256-len(addresses))
    info += struct.pack('>IB4sI', 1, 4, b'DSDB', 1)
    for width in range(32):
        offsets = sorted(free.get(width, []))
        info += struct.pack(f'>I{len(offsets)}I', len(offsets), *offsets)
    end = max(offset + (1 << width) for offset, width in blocks)
    body = bytearray(end)
    body[0:32] = struct.pack('>4sIII16s', b'Bud1', info_offset, len(info), info_offset,
                             bytes.fromhex('0000100c000000870000200b00000000'))
    for (offset, _), data in zip(blocks, (info, tree, leaf)):
        body[offset:offset+len(data)] = data
    return struct.pack('>I', 1) + bytes(body)


def stage(app, folder):
    """Fill the folder that becomes the volume."""
    subprocess.run(['ditto', str(app), str(folder/'PhotoSort.app')], check=True)
    (folder/'Applications').symlink_to('/Applications')
    (folder/BACKGROUND).parent.mkdir()
    # One TIFF with both sizes, so Retina screens get the sharp picture.
    subprocess.run(['tiffutil', '-cathidpicheck', str(ART/'background.png'), str(ART/'background@2x.png'),
                    '-out', str(folder/BACKGROUND)], check=True, capture_output=True)


def lay_out(image, mount):
    """Mount the image out of sight and write its window layout."""
    mount.mkdir()
    attached = plistlib.loads(hdiutil('attach', '-readwrite', '-noverify', '-noautoopen', '-nobrowse',
                                      '-mountpoint', str(mount), '-plist', str(image)))
    device = next(e['dev-entry'] for e in attached['system-entities'] if e.get('mount-point'))
    try:
        (mount/'.DS_Store').write_bytes(ds_store(window_records(alias(mount, BACKGROUND))))
    finally:
        detach(device)


def hdiutil(*args, output=None):
    """Run hdiutil, trying again when the disk system is briefly busy, as it can be on
    GitHub's Mac runners. A half-written output file is removed before each try."""
    for attempt in range(4):
        if output:
            output.unlink(missing_ok=True)
        run = subprocess.run(['hdiutil', *args], capture_output=True)
        if run.returncode == 0:
            return run.stdout
        if attempt == 3:
            raise RuntimeError(f'hdiutil {args[0]} failed: {run.stderr.decode().strip()}')
        time.sleep(5)


def detach(device):
    """Eject the disk, waiting out Spotlight or anything else still reading it."""
    for _ in range(5):
        if subprocess.run(['diskutil', 'eject', device], stdout=subprocess.DEVNULL).returncode == 0:
            return
        time.sleep(2)
    subprocess.run(['diskutil', 'eject', 'force', device], check=True, stdout=subprocess.DEVNULL)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('app', type=Path, help='The finished, signed PhotoSort.app')
    parser.add_argument('output', type=Path, help='The .dmg to write')
    parser.add_argument('--sign-identity', default='-', help='codesign identity for the dmg; default - leaves it unsigned')
    args = parser.parse_args()
    if not (args.app/'Contents/Info.plist').is_file():
        parser.error(f'{args.app} is not an app bundle')
    if args.output.suffix != '.dmg':
        parser.error('the output must end in .dmg')
    output = args.output.absolute()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent, prefix='photosort-dmg-') as work:
        work = Path(work)
        folder = work/VOLUME
        folder.mkdir()
        stage(args.app, folder)
        image = work/'rw.dmg'
        # Spare room for the file system itself; empty space compresses to almost nothing.
        megabytes = sum(p.lstat().st_size for p in folder.rglob('*'))*105//100//2**20 + 32
        hdiutil('create', '-srcfolder', str(folder), '-volname', VOLUME, '-fs', 'HFS+',
                '-format', 'UDRW', '-size', f'{megabytes}m', str(image), output=image)
        lay_out(image, work/'mount')
        # LZMA: the smallest of hdiutil's formats; macOS 10.15 and later open it.
        finished = work/output.name
        hdiutil('convert', str(image), '-format', 'ULMO', '-o', str(finished), output=finished)
        if args.sign_identity != '-':
            subprocess.run(['codesign', '--force', '--sign', args.sign_identity, '--timestamp', str(finished)], check=True)
            subprocess.run(['codesign', '--verify', '--strict', str(finished)], check=True)
        hdiutil('verify', str(finished))
        # Only a finished, checked dmg replaces an earlier one.
        os.replace(finished, output)
    print(output)


if __name__ == '__main__':
    main()
