"""Checks of the dmg window layout, without mounting anything."""
import plistlib
import struct
import unittest

import make_dmg


class WindowLayoutTests(unittest.TestCase):
    def test_ds_store_points_finder_at_the_sorted_layout_records(self):
        data = make_dmg.ds_store(make_dmg.window_records(b'alias'))
        self.assertEqual(data[:8], b'\0\0\0\1Bud1')
        info_offset, info_size = struct.unpack_from('>II', data, 8)
        info = data[4+info_offset:4+info_offset+info_size]
        count, = struct.unpack_from('>I', info)
        blocks = [(a & ~31, 1 << (a & 31)) for a in struct.unpack_from(f'>{count}I', info, 8)]
        for offset, size in blocks:
            self.assertEqual(offset % size, 0, 'each block sits at a multiple of its size')
            self.assertLessEqual(4+offset+size, len(data))
        name_length = info[8+4*256+4]
        directory = 8+4*256+5
        self.assertEqual(info[directory:directory+name_length], b'DSDB')
        tree, = struct.unpack_from('>I', info, directory+name_length)
        root, levels, records, nodes, page = struct.unpack_from('>5I', data, 4+blocks[tree][0])
        self.assertEqual((levels, records, nodes, page), (0, 5, 1, 0x1000))
        leaf = data[4+blocks[root][0]:]
        children, stored = struct.unpack_from('>II', leaf)
        self.assertEqual((children, stored), (0, 5))
        position, found = 8, []
        for _ in range(stored):
            length, = struct.unpack_from('>I', leaf, position)
            name = leaf[position+4:position+4+2*length].decode('utf-16-be')
            position += 4+2*length
            code, kind = leaf[position:position+4], leaf[position+4:position+8]
            position += 8
            if kind == b'blob':
                size, = struct.unpack_from('>I', leaf, position)
                value = leaf[position+4:position+4+size]
                position += 4+size
            else:
                value = struct.unpack_from('>I', leaf, position)[0]
                position += 4
            found.append((name, code, value))
        self.assertEqual([(name, code) for name, code, _ in found], [
            ('.', b'bwsp'), ('.', b'icvp'), ('.', b'vSrn'),
            ('Applications', b'Iloc'), ('PhotoSort.app', b'Iloc')])
        view = plistlib.loads(found[1][2])
        self.assertEqual((view['backgroundType'], view['backgroundImageAlias']), (2, b'alias'))
        self.assertFalse(plistlib.loads(found[0][2])['ShowToolbar'])
        self.assertEqual(struct.unpack('>II', found[4][2][:8]), make_dmg.ICONS['PhotoSort.app'])


if __name__ == '__main__':
    unittest.main()
