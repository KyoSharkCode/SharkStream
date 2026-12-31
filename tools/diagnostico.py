import re, subprocess, sys, glob, bisect
report = open(sys.argv[1], encoding='utf-8', errors='replace').read()
mods = {}
for a, b, name in re.findall(r'([0-9A-F]{16})-([0-9A-F]{16}) (\S.*)', report):
    mods[name.strip().split('\\')[-1].lower()] = (int(a, 16), int(b, 16), name.strip())
tables = {}
def table(mod):
    if mod in tables: return tables[mod]
    rows = []
    if mod == 'sharkstream.exe':
        for line in open(sys.argv[2], errors='replace'):
            m = re.match(r'\s*[0-9a-f]{4}:[0-9a-f]{8}\s+(\S+)\s+([0-9a-f]{16})\s', line)
            if m: rows.append((int(m[2], 16) - 0x140000000, m[1]))
    elif mod in mods:
        out = subprocess.run([sys.argv[3], '/exports', mods[mod][2]], capture_output=True, text=True, errors='replace').stdout
        for m in re.finditer(r'^\s+\d+\s+[0-9A-F]+\s+([0-9A-F]{8})\s+(\S+)', out, re.M): rows.append((int(m[1], 16), m[2]))
    rows.sort(); tables[mod] = rows
    return rows
for line in report.splitlines():
    if 'Thread ' in line and ':' in line: print(line)
    m = re.search(r'(\S+)!(\S+?)(?:\+0x[0-9a-f]+)?$', line)
    if not m: continue
    addr = [int(x, 16) for x in re.findall(r'\b[0-9A-F]{16}\b', line)]
    mod = m[1].lower()
    if len(addr) > 1 and mod in mods:
        rva = addr[1] - mods[mod][0]; rows = table(mod); i = bisect.bisect(rows, (rva, '~')) - 1
        print(f'    {mod}+{rva:x}  ' + (f'{rows[i][1]}+{rva-rows[i][0]:x}' if i >= 0 else '?'))
