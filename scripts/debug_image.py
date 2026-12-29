"""SpaceTome x64 GNU PE and Windows minidump identifiers. No process access."""
import mmap
from pathlib import Path
from struct import unpack_from
from uuid import UUID


def require(ok, message):
    if not ok:
        raise ValueError(message)


def part(data, offset, size):
    require(0 <= offset <= len(data) and 0 <= size <= len(data)-offset, 'Truncated data')
    return data[offset:offset+size]


def rsds(record):
    require(len(record) >= 24 and record[:4] == b'RSDS', 'Missing CodeView RSDS')
    guid = UUID(bytes_le=record[4:20])
    age, = unpack_from('<I', record, 20)
    require(guid.int and age, 'Empty RSDS identifier')
    return f'{guid}-{age}'


class Image:
    """Read the specific PE32+ and .buildid layout produced by our locked LLD."""

    def __init__(self, data):
        pe, = unpack_from('<I', data, 60)
        require(data[:2] == b'MZ' and data[pe:pe+4] == b'PE\0\0', 'Expected PE')
        machine, count, _, table, self.symbols, size = unpack_from('<HHIIIH', data, pe+4)
        hdr = pe+24
        require(machine == 0x8664 and unpack_from('<H', data, hdr)[0] == 0x20b
                and 1 <= count <= 96 and size >= 168, 'Expected x64 PE32+')
        self.entry, = unpack_from('<I', data, hdr+16)
        self.base, = unpack_from('<Q', data, hdr+24)
        self.size, = unpack_from('<I', data, hdr+56)
        debug_rva, debug_size = unpack_from('<II', data, hdr+112+6*8)
        self.sections = {}
        self.layout = {}
        for index in range(count):
            header = hdr + size + index * 40
            raw, length, addr, stored, start, flags = unpack_from('<8sIIII12xI', data, header)
            name = raw.rstrip(b'\0')
            if name.startswith(b'/'):
                offset = table + self.symbols * 18 + int(name[1:])
                name = data[offset:data.index(b'\0', offset, offset+128)]
            name = name.decode('ascii')
            require(name not in self.sections, 'Duplicate section')
            self.sections[name] = part(data, start, min(length, stored))
            self.layout[name] = (addr, length, stored, flags)
            if name == '.buildid':
                require((debug_rva, debug_size) == (addr, 28), 'Invalid PE debug directory')
                block = self.sections[name]
                kind, n, rva, offset = unpack_from('<IIII', block, 12)
                require(kind == 2 and rva == addr+28 and offset == start+28, 'Invalid CodeView pointer')
                self.id = rsds(part(block, 28, n))
                # The on-disk pointer moves when objcopy rewrites the headers.
                self.sections[name] = block[:24] + block[28:]
        require('.buildid' in self.sections and '.text' in self.sections, 'Missing build ID or code')

    def contains_code(self, rva):
        start, length, _, _ = self.layout['.text']
        return start <= rva < start+length


def verify_split(full, stripped, debug):
    """The stripped program must match the linked image, except for removed debug data."""
    require(full.id == stripped.id == debug.id and full.base == stripped.base == debug.base
            and full.entry == stripped.entry, 'Image identity changed')
    kept = {k:v for k,v in full.layout.items() if not k.startswith('.debug')}
    require(kept == stripped.layout and not stripped.symbols, 'Unexpected stripped image layout')
    for name in kept:
        require(full.sections[name] == stripped.sections[name], f'Changed section {name}')
    require(full.symbols == debug.symbols > 0 and not debug.sections['.text']
            and debug.layout['.text'][:2] == full.layout['.text'][:2], 'Expected separate debug file')
    for name in ('.debug_info', '.debug_abbrev', '.debug_line', '.debug_str'):
        require(full.sections.get(name), f'Missing {name}')
    for name, raw in full.sections.items():
        if name.startswith('.debug'):
            require(debug.sections.get(name) == raw, f'Changed {name}')


def dump_locations(path, returns=()):
    """Read the exception and module list only. Extra PCs come from the same live trace.
    MINIDUMP_* records use 4-byte packing, including on Windows x64.
    """
    with Path(path).open('rb') as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as data:
        require(len(data) >= 32, 'Truncated minidump')
        magic, _, count, directory = unpack_from('<4sIII', data)
        require(magic == b'MDMP' and count <= 4096, 'Invalid minidump header')
        streams = {}
        for index in range(count):
            kind, size, offset = unpack_from('<III', data, directory + 12*index)
            if kind in (4, 6, 7):  # ModuleListStream, ExceptionStream and SystemInfoStream
                require(kind not in streams and size <= 16*1024*1024, 'Invalid minidump stream')
                streams[kind] = part(data, offset, size)
        require(set(streams) == {4, 6, 7}, 'Missing modules, exception or system information')
        require(unpack_from('<H', streams[7])[0] == 9, 'Expected AMD64 minidump')
        code, pc = unpack_from('<I12xQ', streams[6], 8)
        modules = streams[4]
        count, = unpack_from('<I', modules)
        require(count <= 65536 and len(modules) >= 4 + 108*count, 'Invalid module list')
        entries = [unpack_from('<QI64xII', modules, 4 + i*108) for i in range(count)]
        result = []
        for index, address in enumerate((pc, *returns)):
            # Caller PCs are immediately after the call. Never shift the exception PC.
            lookup = address - int(index > 0)
            matches = [(base, size, length, offset) for base, size, length, offset in entries
                       if base <= lookup < base + size]
            require(len(matches) == 1, 'Address outside a unique module')
            base, size, length, offset = matches[0]
            require(24 <= length <= 65536, 'Missing or invalid CodeView record in dump')
            result.append(dict(base=base, rva=lookup-base, image_size=size,
                               rsds=rsds(part(data, offset, length))))
        return code, result
